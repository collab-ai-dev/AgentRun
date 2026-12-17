//! The commands: each checks its container ID, takes the container's lock as its rule says, and
//! derives the status at each read.

use std::ffi::OsString;
use std::fs;
use std::io::{Read, Write};
use std::path::Path;
use std::time::{Duration, Instant};

use agentrun_sentry_control::{Reply, Request};

use crate::cgroup::Cgroup;
use crate::channel::{Channel, unexpected};
use crate::cli::{self, Command, DebugMode, Format, Global, Invocation, PROGRAM};
use crate::error::{Error, IoContext, JsonSnafu, missing, refused, state};
use crate::host::{Host, Paths};
use crate::id::{check_id, is_valid_id};
use crate::index::GuestIndex;
use crate::names::{self, SIGKILL, SIGTERM};
use crate::resources::{self, Resources};
use crate::state::{
    AREA, ContainerState, Lock, OciState, Phase, SENTRY_LOG, SOCKET, StateDir, Status,
};
use snafu::IntoError as _;

/// How often a `delete` polls for the end of the container's process, and how long.
const DELETE_POLL: Duration = Duration::from_millis(2);
const DELETE_WAIT: Duration = Duration::from_secs(10);
/// How long a failed `create` waits for its sentry's end.
pub(crate) const UNWIND_WAIT: Duration = Duration::from_secs(5);

/// One invocation of the runtime.
pub struct Runtime<'a> {
    pub host: &'a dyn Host,
    pub global: Global,
    pub paths: Paths,
    pub out: &'a mut dyn Write,
    pub input: &'a mut dyn Read,
    /// The runtime runs as its own process: the exec proxy may change the whole process's
    /// signal mask and standard descriptors. False where the commands run inside a test.
    pub whole_process: bool,
}

impl std::fmt::Debug for Runtime<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Runtime")
            .field("global", &self.global)
            .field("paths", &self.paths)
            .finish()
    }
}

/// Where the command's output and errors go.
pub struct Io<'a> {
    pub out: &'a mut dyn Write,
    pub err: &'a mut dyn Write,
    pub input: &'a mut dyn Read,
}

impl std::fmt::Debug for Io<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Io")
    }
}

/// Runs a command line (the program's name excluded) and answers the exit status. A failed
/// command writes `agentrun-sentry-oci: <message>` to `err` and, once the command line parsed,
/// appends a line to `--log`.
pub fn run(
    args: &[OsString],
    host: &dyn Host,
    paths: Paths,
    io: Io<'_>,
    whole_process: bool,
) -> i32 {
    let invocation = match cli::parse(args) {
        Ok(i) => i,
        Err(e) => {
            let _ = writeln!(io.err, "{PROGRAM}: {e}");
            return 1;
        }
    };
    let (global, command) = match invocation {
        Invocation::Print(text) => {
            let _ = io.out.write_all(text.as_bytes());
            return 0;
        }
        Invocation::Run(g, c) => (g, c),
    };
    let log = global.log.clone();
    let format = global.log_format;
    let mut rt = Runtime {
        host,
        global,
        paths,
        out: io.out,
        input: io.input,
        whole_process,
    };
    match rt.dispatch(command) {
        Ok(code) => code,
        Err(e) => {
            let _ = writeln!(io.err, "{PROGRAM}: {e}");
            if e.reaches_log()
                && let Some(path) = &log
            {
                crate::log::append(path, format, &e.to_string());
            }
            1
        }
    }
}

impl Runtime<'_> {
    fn dispatch(&mut self, command: Command) -> Result<i32, Error> {
        match command {
            Command::Create(args) => self.create(&args).map(|()| 0),
            Command::Start { id } => self.start(&id).map(|()| 0),
            Command::State { id } => self.state(&id).map(|()| 0),
            Command::Kill { id, signal, all } => self.kill(&id, signal.as_deref(), all).map(|()| 0),
            Command::Delete { id, force } => self.delete(&id, force).map(|()| 0),
            Command::Exec(args) => self.exec(&args),
            Command::Ps { id, format } => self.ps(&id, format).map(|()| 0),
            Command::Pause { id } => self.freeze(&id, true).map(|()| 0),
            Command::Resume { id } => self.freeze(&id, false).map(|()| 0),
            Command::Update { id, resources } => self.update(&id, &resources).map(|()| 0),
            Command::List { format } => self.list(format).map(|()| 0),
            Command::Metrics { id } => self.metrics(&id).map(|()| 0),
            Command::Debug { id, mode } => self.debug(&id, mode),
            Command::ExecProxy(args) => self.exec_proxy_command(&args),
            Command::Keeper { ready_fd } => crate::keeper::run(ready_fd),
        }
    }

    /// The state directory of a checked ID.
    pub(crate) fn dir(&self, id: &str) -> Result<StateDir, Error> {
        check_id(id)?;
        Ok(StateDir::new(&self.global.root, id))
    }

    /// The directory of an existing container and its lock, not yet taken.
    pub(crate) fn existing(&self, id: &str) -> Result<(StateDir, Lock), Error> {
        let dir = self.dir(id)?;
        if !dir.exists() {
            return Err(missing(id));
        }
        let lock = dir
            .open_lock()
            .map_err(|e| if dir.exists() { e } else { missing(id) })?;
        Ok((dir, lock))
    }

    /// The status of a record, derived now: stopped when the recorded PID has no stat, is a
    /// zombie, or has another start time; else paused when `cgroup.freeze` reads 1; else running
    /// when started, else created.
    pub fn status(&self, record: &ContainerState) -> Status {
        if !self.alive(record) {
            return Status::Stopped;
        }
        if Cgroup::at(self.host, &record.cgroup).frozen() {
            return Status::Paused;
        }
        if record.started {
            Status::Running
        } else {
            Status::Created
        }
    }

    /// Whether the record's PID is the process it names.
    pub(crate) fn alive(&self, record: &ContainerState) -> bool {
        record.pid != 0 && self.host.start_time(record.pid) == Some(record.pid_start)
    }

    /// `SIGKILL` to the record's process, if it is still the process the record names.
    pub(crate) fn kill_recorded(&self, record: &ContainerState) {
        if self.alive(record) {
            let _ = self.host.signal(record.pid, SIGKILL);
        }
    }

    /// Waits for the record's process to end, polling every `poll` up to `wait`.
    pub(crate) fn wait_end(&self, record: &ContainerState, poll: Duration, wait: Duration) -> bool {
        let start = Instant::now();
        loop {
            if !self.alive(record) {
                return true;
            }
            if start.elapsed() >= wait {
                return false;
            }
            std::thread::sleep(poll);
        }
    }

    /// Appends a line to `--log` for a failure the command goes on past.
    pub(crate) fn note(&self, message: &str) {
        if let Some(path) = &self.global.log {
            crate::log::append(path, self.global.log_format, message);
        }
    }

    fn print(&mut self, text: &str) -> Result<(), Error> {
        self.out
            .write_all(text.as_bytes())
            .io_context(|| "write the output".to_owned())
    }

    fn connect(&self, dir: &StateDir) -> Result<Channel, Error> {
        Channel::connect(&dir.path(SOCKET))
    }

    // ---- start, state

    fn start(&mut self, id: &str) -> Result<(), Error> {
        let (dir, mut lock) = self.existing(id)?;
        lock.take()?;
        let mut record = dir.load()?;
        let status = self.status(&record);
        if status != Status::Created {
            return Err(state(format!("cannot start a container that is {status}")));
        }
        if !record.keeper {
            let mut ch = self.connect(&dir)?;
            ch.done(&Request::Release { pid: record.init })?;
        }
        record.started = true;
        dir.write(&record)
    }

    fn state(&mut self, id: &str) -> Result<(), Error> {
        let dir = self.dir(id)?;
        let record = dir.load()?;
        let oci = OciState::of(&record, self.status(&record));
        let text = serde_json::to_string_pretty(&oci).map_err(|e| {
            JsonSnafu {
                what: "encode the state".to_owned(),
            }
            .into_error(e)
        })?;
        self.print(&format!("{text}\n"))
    }

    // ---- kill

    fn kill(&mut self, id: &str, signal: Option<&str>, all: bool) -> Result<(), Error> {
        let signal = match signal {
            None => SIGTERM,
            Some(text) => {
                names::signal(text).ok_or_else(|| refused(format!("invalid signal \"{text}\"")))?
            }
        };
        let (dir, mut lock) = self.existing(id)?;
        if !lock.try_take()? {
            if let Some(record) = dir.read()?
                && record.phase() == Phase::Creating
            {
                // A create waits for its sentry: act on its PID without the lock.
                if names::ends_by_default(signal) {
                    self.kill_recorded(&record);
                }
                return Ok(());
            }
            lock.take()?;
        }
        let record = dir.load()?;
        let status = self.status(&record);
        if record.keeper {
            if status == Status::Stopped {
                return Err(state("container not running"));
            }
            return self
                .host
                .signal(record.pid, signal)
                .io_context(|| format!("signal the keeper {}", record.pid));
        }
        match status {
            Status::Stopped => Err(state("container not running")),
            Status::Created => {
                if names::ends_by_default(signal) {
                    self.kill_recorded(&record);
                }
                Ok(())
            }
            Status::Running | Status::Paused if signal == SIGKILL => {
                self.kill_recorded(&record);
                Ok(())
            }
            Status::Paused => Err(state(format!(
                "cannot signal container {id} that is paused: resume it first, or send SIGKILL"
            ))),
            Status::Running => {
                let mut ch = self.connect(&dir)?;
                let sig = signal.unsigned_abs();
                if all && let Reply::List(processes) = ch.call(&Request::List, &[])? {
                    for p in processes.iter().filter(|p| p.pid > 1) {
                        let _ = ch.call(
                            &Request::Signal {
                                pid: p.pid,
                                signal: sig,
                                group: false,
                            },
                            &[],
                        );
                    }
                }
                ch.done(&Request::Signal {
                    pid: record.init,
                    signal: sig,
                    group: false,
                })
            }
        }
    }

    // ---- delete

    fn delete(&mut self, id: &str, force: bool) -> Result<(), Error> {
        let dir = self.dir(id)?;
        let gone = |force: bool| if force { Ok(()) } else { Err(missing(id)) };
        if !dir.exists() {
            return gone(force);
        }
        let mut lock = match dir.open_lock() {
            Ok(l) => l,
            Err(_) if !dir.exists() => return gone(force),
            Err(e) => return Err(e),
        };
        if !lock.try_take()? {
            let creating = dir.read()?.filter(|r| r.phase() == Phase::Creating);
            if let Some(record) = &creating {
                // The create fails at its connection, unwinds under the lock and releases it.
                self.kill_recorded(record);
            }
            lock.take()?;
            if creating.is_some() && (!dir.exists() || dir.read()?.is_none()) {
                return Ok(());
            }
        }
        let Some(record) = dir.read()? else {
            // A directory with no record: remove it under its lock.
            dir.remove()?;
            return gone(force);
        };
        let status = self.status(&record);
        if matches!(status, Status::Running | Status::Paused) && !force {
            return Err(state(format!(
                "cannot delete container {id} that is not stopped: {status}"
            )));
        }
        let cgroup = Cgroup::at(self.host, &record.cgroup);
        if cgroup.frozen() {
            let _ = self
                .host
                .cgroup_write(&cgroup.dir.join("cgroup.freeze"), "0");
        }
        if self.alive(&record) {
            let _ = self.host.signal(record.pid, SIGKILL);
            if !self.wait_end(&record, DELETE_POLL, DELETE_WAIT) {
                return Err(refused(format!(
                    "the container's process {} did not end within {} s",
                    record.pid,
                    DELETE_WAIT.as_secs()
                )));
            }
        }
        if record.pid == 0 && record.own_cgroup {
            for pid in cgroup.procs().unwrap_or_default() {
                let _ = self.host.signal(pid, SIGKILL);
            }
        }
        self.host.detach_area(&dir.path(AREA))?;
        let removed = cgroup.remove();
        if record.own_cgroup {
            removed?;
        }
        lock.release();
        dir.remove()?;
        if !record.keeper && record.pid != 0 {
            let _ = GuestIndex::at(&self.paths.index_dir).remove(record.pid);
        }
        Ok(())
    }

    // ---- ps, pause, resume, update, list

    fn ps(&mut self, id: &str, format: Format) -> Result<(), Error> {
        let dir = self.dir(id)?;
        let record = dir.load()?;
        let pids = if self.status(&record) == Status::Stopped {
            Vec::new()
        } else {
            Cgroup::at(self.host, &record.cgroup).procs()?
        };
        let text = match format {
            Format::Json => format!(
                "[{}]\n",
                pids.iter()
                    .map(i32::to_string)
                    .collect::<Vec<_>>()
                    .join(",")
            ),
            Format::Table => {
                let mut t = String::from("PID\n");
                for p in &pids {
                    t.push_str(&format!("{p}\n"));
                }
                t
            }
        };
        self.print(&text)
    }

    fn freeze(&mut self, id: &str, freeze: bool) -> Result<(), Error> {
        let (dir, mut lock) = self.existing(id)?;
        lock.take()?;
        let record = dir.load()?;
        let status = self.status(&record);
        let allowed = if freeze {
            matches!(status, Status::Running | Status::Created)
        } else {
            status == Status::Paused
        };
        if !allowed {
            let verb = if freeze { "pause" } else { "resume" };
            return Err(state(format!("cannot {verb} a container that is {status}")));
        }
        Cgroup::at(self.host, &record.cgroup).set_frozen(freeze)
    }

    fn update(&mut self, id: &str, source: &str) -> Result<(), Error> {
        let (dir, mut lock) = self.existing(id)?;
        lock.take()?;
        let record = dir.load()?;
        if self.status(&record) == Status::Stopped {
            return Err(state("cannot update a container that is stopped"));
        }
        let mut bytes = Vec::new();
        if source == "-" {
            self.input
                .read_to_end(&mut bytes)
                .io_context(|| "read the resources from standard input".to_owned())?;
        } else {
            bytes = fs::read(source).io_context(|| format!("read {source}"))?;
        }
        let parsed: Resources = serde_json::from_slice(&bytes).map_err(|e| {
            JsonSnafu {
                what: format!("parse the resources {source}"),
            }
            .into_error(e)
        })?;
        let writes = resources::plan(&parsed)?;
        Cgroup::at(self.host, &record.cgroup).write(&writes)
    }

    fn list(&mut self, format: Format) -> Result<(), Error> {
        let mut states = Vec::new();
        if let Ok(entries) = fs::read_dir(&self.global.root) {
            let mut names: Vec<String> = entries
                .flatten()
                .filter_map(|e| e.file_name().to_str().map(str::to_owned))
                .filter(|n| is_valid_id(n))
                .collect();
            names.sort();
            for name in names {
                let dir = StateDir::new(&self.global.root, &name);
                if let Ok(Some(record)) = dir.read() {
                    let status = self.status(&record);
                    states.push(OciState::of(&record, status));
                }
            }
        }
        let text = match format {
            Format::Json => {
                let mut t = serde_json::to_string(&states).map_err(|e| {
                    JsonSnafu {
                        what: "encode the list".to_owned(),
                    }
                    .into_error(e)
                })?;
                t.push('\n');
                t
            }
            Format::Table => table(&states),
        };
        self.print(&text)
    }

    // ---- metrics, debug

    /// The record of a container whose sentry can answer; `allow_paused` and `allow_stopped`
    /// say which statuses the mode still takes.
    fn sentry_record(
        &self,
        id: &str,
        allow_paused: bool,
        allow_stopped: bool,
    ) -> Result<(StateDir, ContainerState, Status), Error> {
        let dir = self.dir(id)?;
        let record = dir.load()?;
        if record.keeper {
            return Err(refused("the sandbox container runs no sentry"));
        }
        let status = self.status(&record);
        if status == Status::Stopped && !allow_stopped {
            return Err(state(format!(
                "container {id} is stopped: its sentry answers nothing"
            )));
        }
        if status == Status::Paused && !allow_paused {
            return Err(state(format!(
                "container {id} is paused: its sentry answers nothing"
            )));
        }
        Ok((dir, record, status))
    }

    fn metrics(&mut self, id: &str) -> Result<(), Error> {
        let (dir, _, _) = self.sentry_record(id, false, false)?;
        let mut ch = self.connect(&dir)?;
        let samples = match ch.call(&Request::Metrics, &[])? {
            Reply::Metrics(s) => s,
            other => return Err(unexpected(&other)),
        };
        let text = crate::metrics_text::render(id, &samples);
        self.print(&text)
    }

    fn debug(&mut self, id: &str, mode: DebugMode) -> Result<i32, Error> {
        match mode {
            DebugMode::Log { lines } => {
                let (dir, _, _) = self.sentry_record(id, true, true)?;
                let path = dir.path(SENTRY_LOG);
                let text =
                    fs::read_to_string(&path).io_context(|| format!("read {}", path.display()))?;
                let all: Vec<&str> = text.lines().collect();
                let from = all.len().saturating_sub(lines);
                let mut out = String::new();
                for l in &all[from..] {
                    out.push_str(l);
                    out.push('\n');
                }
                self.print(&out)?;
                Ok(0)
            }
            DebugMode::Stacks { symbols } => {
                let (dir, record, _) = self.sentry_record(id, true, false)?;
                let sentry = self.paths.sentry()?;
                let mut args = vec![
                    "--dump".to_owned(),
                    record.pid.to_string(),
                    "--dump-control".to_owned(),
                    dir.path(SOCKET).to_string_lossy().into_owned(),
                ];
                if let Some(s) = symbols {
                    args.push("--dump-symbols".to_owned());
                    args.push(s.to_string_lossy().into_owned());
                }
                self.host.run_dump(&sentry, &args)
            }
            DebugMode::Threads => {
                let (dir, _, _) = self.sentry_record(id, false, false)?;
                let mut ch = self.connect(&dir)?;
                let report = match ch.call(&Request::Threads, &[])? {
                    Reply::Threads(r) => r,
                    other => return Err(unexpected(&other)),
                };
                let mut out = String::from("PID TID HOST STATE CALL COMM\n");
                for t in &report.threads {
                    let state = if t.in_application {
                        "application"
                    } else if t.waiting {
                        "waiting"
                    } else {
                        "sentry"
                    };
                    let call = t.call.map_or_else(|| "-".to_owned(), |c| c.to_string());
                    out.push_str(&format!(
                        "{} {} {} {state} {call} {}\n",
                        t.pid, t.tid, t.host_tid, t.comm
                    ));
                }
                if report.table_busy {
                    out.push_str("table busy\n");
                }
                self.print(&out)?;
                Ok(0)
            }
            DebugMode::Health => {
                let (dir, _, _) = self.sentry_record(id, false, false)?;
                let mut ch = self.connect(&dir)?;
                let report = match ch.call(&Request::Health, &[])? {
                    Reply::Health(r) => r,
                    other => return Err(unexpected(&other)),
                };
                let mut out = format!("bound {} ms\n", report.bound_ms);
                let mut findings = 0;
                if report.table_busy {
                    out.push_str("thread table busy\n");
                    findings += 1;
                }
                if report.async_stuck_ms > 0 {
                    out.push_str(&format!(
                        "async dispatch stuck {} ms\n",
                        report.async_stuck_ms
                    ));
                    findings += 1;
                }
                for item in &report.items {
                    findings += 1;
                    match &item.thread {
                        Some(t) => out.push_str(&format!(
                            "thread pid {} tid {} host {} {} call {} stuck {} ms\n",
                            t.pid,
                            t.tid,
                            t.host_tid,
                            t.comm,
                            t.call.map_or_else(|| "-".to_owned(), |c| c.to_string()),
                            item.stuck_ms
                        )),
                        None => out.push_str(&format!(
                            "request {} stuck {} ms\n",
                            if item.request.is_empty() {
                                "-"
                            } else {
                                &item.request
                            },
                            item.stuck_ms
                        )),
                    }
                }
                if findings == 0 {
                    out.push_str("nothing stuck\n");
                }
                self.print(&out)?;
                Ok(if findings == 0 { 0 } else { 1 })
            }
            DebugMode::CallMetrics { switches } => {
                let (dir, _, _) = self.sentry_record(id, false, false)?;
                let mut ch = self.connect(&dir)?;
                ch.done(&Request::MetricsSet { switches })?;
                Ok(0)
            }
        }
    }
}

/// The table of `list`: `ID PID STATUS BUNDLE CREATED`, each column as wide as its widest cell.
fn table(states: &[OciState]) -> String {
    let header = ["ID", "PID", "STATUS", "BUNDLE", "CREATED"];
    let rows: Vec<[String; 5]> = states
        .iter()
        .map(|s| {
            [
                s.id.clone(),
                s.pid.to_string(),
                s.status.clone(),
                s.bundle.clone(),
                s.created.clone(),
            ]
        })
        .collect();
    let mut widths = header.map(str::len);
    for r in &rows {
        for (w, c) in widths.iter_mut().zip(r) {
            *w = (*w).max(c.len());
        }
    }
    let mut out = String::new();
    let mut line = |cells: [&str; 5]| {
        let mut l = String::new();
        for (i, c) in cells.iter().enumerate() {
            if i + 1 == cells.len() {
                l.push_str(c);
            } else {
                l.push_str(&format!("{c:<w$}  ", w = widths[i]));
            }
        }
        out.push_str(l.trim_end());
        out.push('\n');
    };
    line(header);
    for r in &rows {
        line([&r[0], &r[1], &r[2], &r[3], &r[4]]);
    }
    out
}

/// Writes a PID file through `<file>.tmp-<runtime PID>` and a rename.
pub(crate) fn write_pid_file(path: &Path, pid: i32, own: i32) -> Result<(), Error> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".tmp-{own}"));
    let tmp = std::path::PathBuf::from(tmp);
    fs::write(&tmp, pid.to_string()).io_context(|| format!("write {}", tmp.display()))?;
    fs::rename(&tmp, path).io_context(|| format!("rename {}", path.display()))
}

#[cfg(test)]
#[path = "runtime.test.rs"]
mod tests;
