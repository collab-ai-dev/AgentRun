//! `exec` and its proxy: the proxy has the sentry spawn a process tied to its connection, forwards
//! the signals it gets, and ends with the process's status.

use std::fs;
use std::io::{BufRead as _, BufReader, Write as _};
use std::os::fd::{AsFd, BorrowedFd, FromRawFd as _, OwnedFd};
use std::os::unix::net::UnixStream;
use std::path::Path;

use agentrun_sentry_control::{Event, ExitStatus, Reply, Request, SeccompFilter};
use snafu::IntoError as _;

use crate::cgroup::Cgroup;
use crate::channel::{self, Channel, unexpected};
use crate::cli::{ExecArgs, ProxyArgs};
use crate::create::process_spawn;
use crate::error::{Error, IoContext, JsonSnafu, refused, state};
use crate::host::HelperStart;
use crate::runtime::{Runtime, write_pid_file};
use crate::spec::{self, Process, ProcessView};
use crate::state::{ContainerState, SECCOMP, SOCKET, StateDir, Status};

/// The status of a proxy whose connection closed before its process's end.
pub const CLOSED_STATUS: i32 = 137;
/// The first request ID of the proxy's signal thread.
pub const SIGNAL_IDS: u32 = 1 << 30;

/// A process's end as an exit status: its code, or `min(128 + N, 255)` for signal N.
pub fn exit_code(status: ExitStatus) -> i32 {
    match status {
        ExitStatus::Exited(code) => code & 0xff,
        ExitStatus::Signaled(signo) => (128 + signo).min(255),
    }
}

impl Runtime<'_> {
    pub(crate) fn exec(&mut self, args: &ExecArgs) -> Result<i32, Error> {
        let (dir, record) = self.exec_record(&args.id)?;
        let status = self.status(&record);
        if !matches!(status, Status::Running | Status::Created) {
            return Err(state(format!("cannot exec in a {status} container")));
        }
        let process = read_process(&args.process)?;
        if process.terminal && args.console_socket.is_none() {
            return Err(refused("process.terminal needs --console-socket"));
        }
        if !args.detach {
            // The exec process is the proxy itself (and ignores --pid-file).
            return self.proxy(
                &dir,
                &record,
                &process,
                args.console_socket.as_deref(),
                None,
            );
        }
        let before = vec![
            "--root".to_owned(),
            self.global.root.to_string_lossy().into_owned(),
            "__exec-proxy".to_owned(),
            "--process".to_owned(),
            args.process.to_string_lossy().into_owned(),
        ];
        let mut after = Vec::new();
        if let Some(socket) = &args.console_socket {
            after.push("--console-socket".to_owned());
            after.push(socket.to_string_lossy().into_owned());
        }
        after.push(args.id.clone());
        let (pid, ready) = self.host.start_helper(&HelperStart {
            program: &self.paths.executable,
            before,
            after,
            userns: None,
            null_stdio: false,
        })?;
        let mut line = String::new();
        let _ = BufReader::new(ready).read_line(&mut line);
        let line = line.trim_end();
        if line == "ok" {
            if let Some(path) = &args.pid_file {
                write_pid_file(path, pid, self.host.own_pid())?;
            }
            return Ok(0);
        }
        if let Some(message) = line.strip_prefix("err ") {
            return Err(refused(message));
        }
        Err(refused("the exec proxy ended before its process started"))
    }

    /// The record of an exec's container, read under the lock, which is released at once.
    fn exec_record(&self, id: &str) -> Result<(StateDir, ContainerState), Error> {
        let (dir, mut lock) = self.existing(id)?;
        lock.take()?;
        let record = dir.load()?;
        drop(lock);
        if record.keeper {
            return Err(refused("the sandbox container runs no process to exec in"));
        }
        Ok((dir, record))
    }

    /// `__exec-proxy`: reports `ok` or `err <message>` on its ready descriptor.
    pub(crate) fn exec_proxy_command(&mut self, args: &ProxyArgs) -> Result<i32, Error> {
        let ready = args.ready_fd.map(|fd| {
            #[allow(unsafe_code)]
            // SAFETY: the runtime that started this proxy passed this descriptor open and gave
            // it to this process alone; nothing else here owns it.
            unsafe {
                OwnedFd::from_raw_fd(fd)
            }
        });
        let found = self
            .exec_record(&args.id)
            .and_then(|(dir, record)| Ok((dir, record, read_process(&args.process)?)));
        let (dir, record, process) = match found {
            Ok(v) => v,
            Err(e) => {
                report(ready.as_ref(), &format!("err {e}"));
                return Err(e);
            }
        };
        self.proxy(
            &dir,
            &record,
            &process,
            args.console_socket.as_deref(),
            ready,
        )
    }

    /// The proxy: blocks every signal but `SIGKILL` and `SIGSTOP`, has the sentry spawn the
    /// process, reports ready, puts `/dev/null` on 0 to 2, forwards each signal, and ends with
    /// the process's status, or 137 when the connection closes.
    fn proxy(
        &mut self,
        dir: &StateDir,
        record: &ContainerState,
        process: &ProcessView,
        console_socket: Option<&Path>,
        ready: Option<OwnedFd>,
    ) -> Result<i32, Error> {
        if self.whole_process {
            crate::sys::block(&crate::sys::all_blockable())
                .io_context(|| "block the signals".to_owned())?;
        }
        let started = self.proxy_start(dir, record, process, console_socket);
        let (mut ch, stream, pid, slave) = match started {
            Ok(v) => v,
            Err(e) => {
                report(ready.as_ref(), &format!("err {e}"));
                return Err(e);
            }
        };
        report(ready.as_ref(), "ok");
        drop(ready);
        if self.whole_process {
            null_stdio();
            spawn_signal_thread(stream, pid, slave);
        }
        loop {
            match ch.next_event() {
                Ok(Event::Exited { pid: p, status, .. }) if p == pid => {
                    return Ok(exit_code(status));
                }
                Ok(_) => {}
                Err(_) => return Ok(CLOSED_STATUS),
            }
        }
    }

    fn proxy_start(
        &mut self,
        dir: &StateDir,
        record: &ContainerState,
        process: &ProcessView,
        console_socket: Option<&Path>,
    ) -> Result<(Channel, UnixStream, i32, Option<OwnedFd>), Error> {
        Cgroup::at(self.host, &record.cgroup).join(self.host.own_pid())?;
        let seccomp = read_filter(&dir.path(SECCOMP))?;
        let console = if process.terminal {
            let console = self.host.open_console(process.console_size)?;
            if let Some(socket) = console_socket {
                crate::console::send_master(socket, console.master.as_fd())?;
            }
            self.host.take_terminal(console.slave.as_fd())?;
            Some(console)
        } else {
            None
        };
        let stream = channel::connect(&dir.path(SOCKET))?;
        let writer = stream
            .try_clone()
            .io_context(|| "clone the control connection".to_owned())?;
        let mut ch = Channel::hello(stream)?;
        let mut spawn = process_spawn(process, &process.cwd, console.is_some());
        spawn.tied = true;
        spawn.pid_ns_of = Some(record.init);
        spawn.seccomp = seccomp;
        let (stdin, stdout, stderr) = (std::io::stdin(), std::io::stdout(), std::io::stderr());
        let stdio = [stdin.as_fd(), stdout.as_fd(), stderr.as_fd()];
        let slave = console.as_ref().map(|c| c.slave.as_fd());
        let sent: Vec<BorrowedFd<'_>> = match slave {
            Some(s) => vec![s, s],
            None => stdio.to_vec(),
        };
        let argv0 = process.args.first().cloned().unwrap_or_default();
        let pid = match ch.call(&Request::Spawn(Box::new(spawn)), &sent) {
            Ok(Reply::Spawned { pid }) => pid,
            Ok(other) => {
                return Err(refused(format!(
                    "start \"{argv0}\": {}",
                    unexpected(&other)
                )));
            }
            Err(e) => return Err(refused(format!("start \"{argv0}\": {e}"))),
        };
        Ok((ch, writer, pid, console.map(|c| c.slave)))
    }
}

/// Reads and checks a `process.json`.
fn read_process(path: &Path) -> Result<ProcessView, Error> {
    let bytes = fs::read(path).io_context(|| format!("read {}", path.display()))?;
    let process: Process = serde_json::from_slice(&bytes).map_err(|e| {
        JsonSnafu {
            what: format!("parse {}", path.display()),
        }
        .into_error(e)
    })?;
    spec::check_process(&process, "process")
}

/// The container's compiled filter: the file's last byte is the log flag.
fn read_filter(path: &Path) -> Result<Option<SeccompFilter>, Error> {
    match fs::read(path) {
        Ok(mut bytes) => {
            let log = bytes.pop().is_some_and(|b| b != 0);
            Ok(Some(SeccompFilter {
                program: bytes,
                log,
            }))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(crate::error::io(format!("read {}", path.display()), e)),
    }
}

/// Writes one line on the ready descriptor, if there is one.
fn report(ready: Option<&OwnedFd>, line: &str) {
    if let Some(fd) = ready {
        let _ = rustix::io::write(fd, format!("{line}\n").as_bytes());
    }
}

/// Puts `/dev/null` on 0, 1 and 2, so the shim sees its pipes end when the process ends.
fn null_stdio() {
    let Ok(null) = rustix::fs::open(
        "/dev/null",
        rustix::fs::OFlags::RDWR | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    ) else {
        return;
    };
    let _ = rustix::stdio::dup2_stdin(&null);
    let _ = rustix::stdio::dup2_stdout(&null);
    let _ = rustix::stdio::dup2_stderr(&null);
}

/// The proxy's signal thread (64 KiB): numbers its requests from 2^30 and posts each signal:
/// `SIGWINCH` becomes `Resize` with a terminal and is dropped otherwise, `SIGCHLD` is never
/// forwarded, any other is `Signal` to the process.
fn spawn_signal_thread(stream: UnixStream, pid: i32, slave: Option<OwnedFd>) {
    let _ = std::thread::Builder::new()
        .stack_size(64 * 1024)
        .spawn(move || {
            let mut stream = stream;
            let signals = crate::sys::all_blockable();
            let mut id = SIGNAL_IDS;
            loop {
                let Ok(signal) = crate::sys::wait(&signals) else {
                    return;
                };
                let request = match signal {
                    libc::SIGCHLD => continue,
                    libc::SIGWINCH => {
                        let Some(size) = slave
                            .as_ref()
                            .and_then(|s| rustix::termios::tcgetwinsize(s).ok())
                        else {
                            continue;
                        };
                        Request::Resize {
                            pid,
                            rows: size.ws_row,
                            columns: size.ws_col,
                        }
                    }
                    s => Request::Signal {
                        pid,
                        signal: s.unsigned_abs(),
                        group: false,
                    },
                };
                if stream.write_all(&request.encode(id)).is_err() {
                    return;
                }
                id = id.wrapping_add(1).max(SIGNAL_IDS);
            }
        });
}

#[cfg(test)]
#[path = "exec.test.rs"]
mod tests;
