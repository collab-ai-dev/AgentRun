//! `create`: checks the spec, makes the state directory and its record, the cgroup, the user
//! namespace and the view, enters the namespaces, starts the sentry (or a pod's keeper) and has it
//! spawn the held first process. An error inside unwinds what the record and the progress name.

use std::fs::{self, OpenOptions};
use std::io::{BufRead as _, BufReader, Write as _};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use agentrun_sentry_control::{Reply, Request, Spawn};
use snafu::IntoError as _;

use crate::cgroup::{self, Cgroup};
use crate::channel::{self, Channel, unexpected};
use crate::cli::CreateArgs;
use crate::error::{Error, IoContext, JsonSnafu, refused};
use crate::host::{EnterRequest, HelperStart, SentryStart, UserNs, ViewRequest};
use crate::index::{GuestIndex, IndexEntry};
use crate::launch::{self, Launch};
use crate::names::SIGKILL;
use crate::runtime::{Runtime, UNWIND_WAIT, write_pid_file};
use crate::spec::{self, CheckContext, ProcessView, Spec, SpecView};
use crate::state::{
    self, AREA, ContainerState, SECCOMP, SENTRY_LOG, SENTRY_ROOT, SOCKET, StateDir,
};

/// What a `create` acts on.
#[derive(Clone, Copy, Debug)]
struct Making<'v> {
    args: &'v CreateArgs,
    view: &'v SpecView,
    dir: &'v StateDir,
}

/// What a `create` made, for its unwinding.
#[derive(Debug, Default)]
struct Progress {
    cgroup: bool,
    area: bool,
    joined: bool,
    started: Option<i32>,
}

impl Runtime<'_> {
    pub(crate) fn create(&mut self, args: &CreateArgs) -> Result<(), Error> {
        // 1. The ID, the bundle, config.json and its checks.
        let dir = self.dir(&args.id)?;
        let bundle = fs::canonicalize(&args.bundle)
            .io_context(|| format!("canonicalize the bundle {}", args.bundle.display()))?;
        let config = bundle.join("config.json");
        let bytes = fs::read(&config).io_context(|| format!("read {}", config.display()))?;
        let spec: Spec = serde_json::from_slice(&bytes).map_err(|e| {
            JsonSnafu {
                what: format!("parse {}", config.display()),
            }
            .into_error(e)
        })?;
        let view = spec::check(
            &spec,
            CheckContext {
                id: &args.id,
                bundle: &bundle,
                systemd_cgroup: self.global.systemd_cgroup,
            },
        )?;

        // 2. The requests the sentry cannot honor.
        if args.preserve_fds != 0 {
            return Err(refused(format!(
                "--preserve-fds {} is not supported by the sentry: the container takes descriptors 0 to 2 alone",
                args.preserve_fds
            )));
        }
        if view.process.terminal && args.console_socket.is_none() {
            return Err(refused("process.terminal needs --console-socket"));
        }
        let sentry = if view.sandbox {
            None
        } else {
            Some(self.paths.sentry()?)
        };

        // 3. The directory and its lock; the runtime's own cgroup for the unwinding.
        state::make_root(&self.global.root)?;
        dir.make()?;
        let mut lock = dir.open_lock()?;
        lock.take()?;
        let own_cgroup = self.host.own_cgroup().ok();

        // 4. The record first.
        let cgroup_dir = cgroup::directory(&self.paths.cgroup_root, &view.cgroups_path);
        let mut record = ContainerState {
            id: args.id.clone(),
            bundle: bundle.to_string_lossy().into_owned(),
            rootfs: view.root.to_string_lossy().into_owned(),
            pid: 0,
            pid_start: 0,
            init: 0,
            started: false,
            created: state::now_rfc3339(),
            cgroup: cgroup_dir.to_string_lossy().into_owned(),
            annotations: view.annotations.clone(),
            keeper: view.sandbox,
            own_cgroup: !cgroup_dir.is_dir(),
        };
        let mut progress = Progress::default();
        let making = Making {
            args,
            view: &view,
            dir: &dir,
        };
        let made = dir.write(&record).and_then(|()| {
            self.create_inside(making, &mut record, &mut progress, sentry.as_deref())
        });
        if let Err(e) = made {
            self.unwind(&dir, &record, &progress, own_cgroup.as_deref());
            return Err(e);
        }
        Ok(())
    }

    fn create_inside(
        &mut self,
        making: Making<'_>,
        record: &mut ContainerState,
        progress: &mut Progress,
        sentry: Option<&Path>,
    ) -> Result<(), Error> {
        let Making { args, view, dir } = making;
        // 5. The cgroup and its resources.
        progress.cgroup = true;
        let cg = Cgroup::make(self.host, &self.paths.cgroup_root, &view.cgroups_path)?;
        cg.write(&view.resources)?;

        // 6. The user namespace.
        let userns = self.host.user_namespace(&view.namespaces.user)?;

        let Some(sentry) = sentry else {
            return self.create_keeper(making, record, progress, (&cg, userns.as_ref()));
        };

        // 7. The mount area, the points and the working directory; the compiled filter.
        progress.area = true;
        let prepared = self.host.prepare_view(&ViewRequest {
            view,
            dir: &dir.dir,
            userns: userns.as_ref(),
        })?;
        if let Some(filter) = &view.seccomp {
            let path = dir.path(SECCOMP);
            let mut bytes = filter.program.clone();
            bytes.push(u8::from(filter.log));
            write_private(&path, &bytes)?;
        }

        // 8. The namespaces, the sysctls, the ping range and oom_score_adj.
        self.host.enter(&EnterRequest {
            namespaces: &view.namespaces,
            keeper: false,
            userns: userns.as_ref(),
            hostname: view.hostname.as_deref(),
            domainname: view.domainname.as_deref(),
            sysctls: &view.sysctls,
            oom_score_adj: view.process.oom_score_adj,
        })?;

        // 9. The sentry's code into the page cache, then the cgroup.
        self.host.read_ahead(sentry);
        progress.joined = true;
        cg.join(self.host.own_pid())?;

        // 10. The device, the empty root, the control socket and the log.
        let aspace = self.host.open_aspace()?;
        let root = dir.path(SENTRY_ROOT);
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&root)
            .io_context(|| format!("mkdir {}", root.display()))?;
        let listener = channel::bind(&dir.path(SOCKET))?;
        let log = OpenOptions::new()
            .append(true)
            .create(true)
            .mode(0o600)
            .open(dir.path(SENTRY_LOG))
            .io_context(|| format!("open {}", dir.path(SENTRY_LOG).display()))?;

        // 11. The console's master to the console socket before the sentry starts.
        let console = if view.process.terminal {
            let console = self.host.open_console(view.process.console_size)?;
            if let Some(socket) = &args.console_socket {
                crate::console::send_master(socket, console.master.as_fd())?;
            }
            Some(console)
        } else {
            None
        };

        // 12. The sentry, and the record with its PID.
        let kernel = self.host.command_line();
        let launch = Launch {
            aspace: aspace.as_raw_fd(),
            control: listener.as_raw_fd(),
            confine: &root,
            kernel: &kernel,
            view: &prepared,
            console: console.as_ref().map(|c| c.slave.as_raw_fd()),
            hostname: view.hostname.as_deref(),
            domainname: view.domainname.as_deref(),
            userns: userns.as_ref().map(|u| u.fd.as_raw_fd()),
        };
        let mut fds: Vec<BorrowedFd<'_>> = vec![aspace.as_fd(), listener.as_fd()];
        fds.extend(prepared.binds.iter().map(|b| b.fd.as_fd()));
        fds.extend(prepared.files.iter().map(|f| f.dir.as_fd()));
        fds.extend(console.as_ref().map(|c| c.slave.as_fd()));
        fds.extend(userns.as_ref().map(|u| u.fd.as_fd()));
        let pid = self.host.start_sentry(&SentryStart {
            program: sentry,
            args: launch::sentry_args(&launch),
            fds,
            control: listener.as_fd(),
            log: &log,
        })?;
        progress.started = Some(pid);
        record.pid = pid;
        record.pid_start = self.host.start_time(pid).unwrap_or(0);
        dir.write(record)?;

        // 13. Connect before dropping the listener, then say hello.
        let stream = channel::connect(&dir.path(SOCKET))?;
        let cwd = prepared.cwd.clone();
        drop(listener);
        drop(aspace);
        drop(prepared);
        drop(userns);
        let mut ch = Channel::hello(stream)?;

        // 14. The held first process, and the record with its ID.
        let process = &view.process;
        let slave = console.as_ref().map(|c| c.slave.as_fd());
        let spawn = first_process(view, &cwd, slave.is_some());
        let (stdin, stdout, stderr) = (std::io::stdin(), std::io::stdout(), std::io::stderr());
        let stdio = [stdin.as_fd(), stdout.as_fd(), stderr.as_fd()];
        let sent: Vec<BorrowedFd<'_>> = match slave {
            Some(s) => vec![s, s],
            None => stdio.to_vec(),
        };
        let init = match ch.call(&Request::Spawn(Box::new(spawn)), &sent) {
            Ok(Reply::Spawned { pid }) => pid,
            Ok(other) => return Err(start_failed(process, &unexpected(&other))),
            Err(e) => return Err(start_failed(process, &e)),
        };
        record.init = init;
        dir.write(record)?;
        drop(console);

        // 15. The guest index; a failure is logged only.
        let entry = IndexEntry {
            pid,
            container: args.id.clone(),
            socket: dir.path(SOCKET),
            log: dir.path(SENTRY_LOG),
        };
        if let Err(e) = GuestIndex::at(&self.paths.index_dir).write(&entry) {
            self.note(&format!("write the guest index entry of {}: {e}", args.id));
        }

        // 16. The PID file.
        if let Some(path) = &args.pid_file {
            write_pid_file(path, pid, self.host.own_pid())?;
        }
        Ok(())
    }

    /// A pod's sandbox container: no sentry and no program of its image, a keeper that holds the
    /// pod's namespaces.
    fn create_keeper(
        &mut self,
        making: Making<'_>,
        record: &mut ContainerState,
        progress: &mut Progress,
        (cg, userns): (&Cgroup<'_>, Option<&UserNs>),
    ) -> Result<(), Error> {
        let Making { args, view, dir } = making;
        self.host.enter(&EnterRequest {
            namespaces: &view.namespaces,
            keeper: true,
            userns,
            hostname: view.hostname.as_deref(),
            domainname: view.domainname.as_deref(),
            sysctls: &view.sysctls,
            oom_score_adj: view.process.oom_score_adj,
        })?;
        progress.joined = true;
        cg.join(self.host.own_pid())?;
        let (pid, ready) = self.host.start_helper(&HelperStart {
            program: &self.paths.executable,
            before: vec!["__keeper".to_owned()],
            after: Vec::new(),
            userns: userns.map(|u| u.fd.as_fd()),
            null_stdio: true,
        })?;
        progress.started = Some(pid);
        record.pid = pid;
        record.pid_start = self.host.start_time(pid).unwrap_or(0);
        dir.write(record)?;
        let mut line = String::new();
        let _ = BufReader::new(ready).read_line(&mut line);
        if line.trim_end() != "ok" {
            return Err(refused(
                "the keeper of the pod's namespaces ended before it was ready",
            ));
        }
        if let Some(path) = &args.pid_file {
            write_pid_file(path, pid, self.host.own_pid())?;
        }
        Ok(())
    }

    /// Unwinds a failed `create` under its lock: kills the sentry and waits up to 5 s, detaches the
    /// mount area, moves the runtime back to the cgroup it came from, removes the container's
    /// cgroup and the directory.
    fn unwind(
        &self,
        dir: &StateDir,
        record: &ContainerState,
        progress: &Progress,
        own_cgroup: Option<&str>,
    ) {
        if let Some(pid) = progress.started {
            let _ = self.host.signal(pid, SIGKILL);
            let started = ContainerState {
                pid,
                pid_start: record.pid_start,
                ..ContainerState::default()
            };
            if record.pid_start != 0 {
                self.wait_end(&started, cgroup::POLL, UNWIND_WAIT);
            }
        }
        if progress.area {
            let _ = self.host.detach_area(&dir.path(AREA));
        }
        if progress.joined
            && let Some(own) = own_cgroup
        {
            let back = Cgroup::at(self.host, cgroup::directory(&self.paths.cgroup_root, own));
            let _ = back.join(self.host.own_pid());
        }
        if progress.cgroup && record.own_cgroup {
            let _ = Cgroup::at(self.host, PathBuf::from(&record.cgroup)).remove();
        }
        let _ = dir.remove();
    }
}

/// The `Spawn` of the first process: held, the init of a new PID namespace, in a session of its
/// own, with the spec's identity and limits, the compiled filter and the read-only and masked
/// paths.
fn first_process(view: &SpecView, cwd: &str, terminal: bool) -> Spawn {
    let p = &view.process;
    let mut spawn = process_spawn(p, cwd, terminal);
    spawn.held = true;
    spawn.init = true;
    spawn.new_pid_ns = true;
    spawn.seccomp = view.seccomp.clone();
    spawn.read_only_paths = view
        .readonly_paths
        .iter()
        .map(|s| s.as_bytes().to_vec())
        .collect();
    spawn.masked_paths = view
        .masked_paths
        .iter()
        .map(|s| s.as_bytes().to_vec())
        .collect();
    spawn
}

/// The fields of a `Spawn` a process gives.
pub(crate) fn process_spawn(p: &ProcessView, cwd: &str, terminal: bool) -> Spawn {
    Spawn {
        argv: p.args.iter().map(|a| a.as_bytes().to_vec()).collect(),
        envp: p.env.iter().map(|e| e.as_bytes().to_vec()).collect(),
        cwd: cwd.to_owned(),
        uid: p.uid,
        gid: p.gid,
        groups: p.groups.clone(),
        targets: if terminal { Vec::new() } else { vec![0, 1, 2] },
        terminal: terminal.then(|| p.console_size.unwrap_or_default()),
        new_session: true,
        capabilities: p.capabilities,
        no_new_privs: p.no_new_privs,
        umask: p.umask,
        rlimits: p.rlimits.clone(),
        oom_score_adj: p.oom_score_adj,
        ..Spawn::default()
    }
}

fn start_failed(p: &ProcessView, e: &Error) -> Error {
    refused(format!(
        "start the container's process \"{}\": {e}",
        p.args.first().map_or("", String::as_str)
    ))
}

/// Writes a file of mode 0600.
fn write_private(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    let mut f = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .io_context(|| format!("open {}", path.display()))?;
    f.write_all(bytes)
        .io_context(|| format!("write {}", path.display()))
}
