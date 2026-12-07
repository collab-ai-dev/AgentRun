#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::Write as _;
use std::sync::atomic::AtomicU64;
use std::time::Instant;

use agentrun_agent_core::sentries::{self, Cursors};
use agentrun_guest_wire::operations::{
    GetDiagnosticsRequest, GetSentryDumpsRequest, RunAs, RunAsRoot, RunAsUser, SentryLauncher,
};
use agentrun_sentry_control::{Event, ExitStatus, HealthReport};
use tokio::io::AsyncReadExt as _;

use super::*;
use crate::diagnostics::{DiagnosticsPaths, Recorder};
use crate::guard::GuardShared;

use super::fake;

use fake::{FakeSentry, connected};

/// What a fake sentry does with the connection, its log's write end and its start's number.
type Serve = Arc<dyn Fn(FakeSentry, std::io::PipeWriter, u64) + Send + Sync>;

/// The system under the sentry, for tests: each start runs a fake sentry on a thread; its
/// mount table, the paths whose bind fails and the binds a strict unmount finds busy are the
/// test's.
struct FakeHost {
    dir: PathBuf,
    plans: Arc<Mutex<Vec<StartPlan>>>,
    events: Arc<Mutex<Vec<String>>>,
    failures: Mutex<u32>,
    starts: AtomicU64,
    serve: Serve,
    table: Arc<Mutex<String>>,
    refused: Arc<Mutex<Vec<String>>>,
    busy: Arc<Mutex<Vec<String>>>,
}

impl SentryHost for FakeHost {
    fn start(&self, plan: &StartPlan) -> Result<Booted, String> {
        self.plans.lock().push(plan.clone());
        {
            let mut failures = self.failures.lock();
            if *failures > 0 {
                *failures -= 1;
                self.events.lock().push("refused".to_string());
                return Err("cannot open /dev/aspace".to_string());
            }
        }
        let n = self.starts.fetch_add(1, Ordering::AcqRel) + 1;
        let (agent, sentry) = connected();
        let (log, write) = std::io::pipe().map_err(|error| error.to_string())?;
        let serve = Arc::clone(&self.serve);
        std::thread::spawn(move || serve(sentry, write, n));
        self.events.lock().push(format!("start {n}"));
        Ok(Booted {
            control: agent,
            log: Box::new(log),
            pid: 100 + i32::try_from(n).unwrap(),
            dir: self.dir.join(n.to_string()),
        })
    }

    fn stop(&self, pid: i32) {
        self.events.lock().push(format!("stop {pid}"));
    }

    fn clear(&self, dir: &Path) {
        let name = dir.file_name().unwrap().to_string_lossy().into_owned();
        self.events.lock().push(format!("clear {name}"));
    }

    fn mountinfo(&self) -> Result<String, String> {
        Ok(self.table.lock().clone())
    }

    fn bind(&self, dir: &Path, name: &str, path: &str, flags: BindFlags) -> Result<(), String> {
        let sentry = dir.file_name().unwrap().to_string_lossy().into_owned();
        if self.refused.lock().iter().any(|refused| refused == path) {
            self.events.lock().push(format!("refused bind {path}"));
            return Err(format!("cannot bind {path} in the stage"));
        }
        self.events.lock().push(format!(
            "bind {sentry}/{name} {path} ro={} noexec={} strictatime={}",
            flags.read_only,
            flags.noexec,
            flags.strictatime()
        ));
        Ok(())
    }

    fn unbind(&self, dir: &Path, name: &str, strict: bool) -> Result<(), Unbound> {
        let sentry = dir.file_name().unwrap().to_string_lossy().into_owned();
        if strict && self.busy.lock().iter().any(|busy| busy == name) {
            self.events.lock().push(format!("busy {sentry}/{name}"));
            return Err(Unbound::Busy);
        }
        self.events
            .lock()
            .push(format!("unbind {sentry}/{name} strict={strict}"));
        Ok(())
    }
}

/// A sentry that logs its start, answers `Hello`, the checks and the posted requests, and
/// starts these programs: `…/tool` writes `out` and exits 3, `…/crash` ends the sentry, any
/// other runs until the sentry ends.
fn standard(requests: Arc<Mutex<Vec<String>>>) -> Serve {
    Arc::new(
        move |mut sentry: FakeSentry, mut log: std::io::PipeWriter, n: u64| {
            let _ = writeln!(log, "{{\"start\":{n}}}");
            sentry.hello();
            let note = |line: String| requests.lock().push(format!("{n} {line}"));
            note("hello".to_string());
            let mut next_pid = 1;
            while let Some((id, request)) = sentry.request() {
                match request {
                    Request::Spawn(spawn) => {
                        let fds: Vec<OwnedFd> = sentry.fds.drain(..).collect();
                        let program = String::from_utf8_lossy(&spawn.argv[0]).into_owned();
                        note(format!(
                            "spawn {program} {}:{} fds={} terminal={}",
                            spawn.uid,
                            spawn.gid,
                            fds.len(),
                            spawn.terminal.is_some()
                        ));
                        next_pid += 1;
                        let pid = next_pid;
                        sentry.reply(id, &Reply::Spawned { pid });
                        if program.ends_with("/tool") {
                            let mut out = std::fs::File::from(fds[1].try_clone().unwrap());
                            let _ = out.write_all(b"out\n");
                            drop(out);
                            drop(fds);
                            sentry.event(&Event::Exited {
                                pid,
                                status: ExitStatus::Exited(3),
                                core: false,
                            });
                        } else if program.ends_with("/crash") {
                            let _ = writeln!(log, "{{\"event\":\"crash\"}}");
                            return;
                        }
                    }
                    Request::MemoryGuard { early_kill } => {
                        note(format!("memory_guard {early_kill}"));
                        sentry.reply(id, &Reply::Done);
                    }
                    Request::Health => {
                        note("health".to_string());
                        sentry.reply(
                            id,
                            &Reply::Health(HealthReport {
                                bound_ms: 180_000,
                                ..HealthReport::default()
                            }),
                        );
                    }
                    Request::Metrics => {
                        note("metrics".to_string());
                        sentry.reply(id, &Reply::Metrics(Vec::new()));
                    }
                    Request::Signal { signal, group, .. } => {
                        note(format!("signal {signal} group={group}"));
                        sentry.reply(id, &Reply::Done);
                    }
                    Request::Resize { rows, columns, .. } => {
                        note(format!("resize {rows}x{columns}"));
                        sentry.reply(id, &Reply::Done);
                    }
                    Request::KillSession { .. } => {
                        note("kill_session".to_string());
                        sentry.reply(id, &Reply::Done);
                    }
                    Request::AddBind { path, below } => {
                        note(format!("add_bind {path} {below}"));
                        sentry.reply(id, &Reply::Done);
                    }
                    Request::RemoveBind { path } => {
                        note(format!("remove_bind {path}"));
                        sentry.reply(id, &Reply::Done);
                    }
                    Request::Holders { path, limit } => {
                        note(format!("holders {path} {limit}"));
                        sentry.reply(
                            id,
                            &Reply::List(vec![agentrun_sentry_control::ProcessEntry {
                                pid: 7,
                                comm: "sqlite3".to_string(),
                                ..agentrun_sentry_control::ProcessEntry::default()
                            }]),
                        );
                    }
                    other => {
                        note(format!("kind {}", other.kind()));
                        sentry.reply(id, &Reply::Done);
                    }
                }
            }
        },
    )
}

struct Fixture {
    sentry: AgentSentry,
    plans: Arc<Mutex<Vec<StartPlan>>>,
    events: Arc<Mutex<Vec<String>>>,
    requests: Arc<Mutex<Vec<String>>>,
    oom: Arc<OomRecord>,
    tree: tempfile::TempDir,
    table: Arc<Mutex<String>>,
    refused: Arc<Mutex<Vec<String>>>,
    busy: Arc<Mutex<Vec<String>>>,
}

impl Fixture {
    /// Sets the agent's mount table: the guest's root, the tree, and `mounts` below the tree as
    /// `(id, parent, tenant path, options, filesystem)`.
    fn mount(&self, mounts: &[(u64, u64, &str, &str, &str)]) {
        let tree = self.tree.path().to_string_lossy().into_owned();
        let mut table = format!(
            "1 0 0:1 / / ro - tmpfs none ro\n2 1 0:2 / {tree} rw,relatime - overlay overlay rw\n"
        );
        for (id, parent, path, options, filesystem) in mounts {
            table.push_str(&format!(
                "{id} {parent} 0:{id} / {tree}{path} {options} - {filesystem} src rw\n"
            ));
        }
        *self.table.lock() = table;
    }

    fn events(&self) -> Vec<String> {
        std::mem::take(&mut *self.events.lock())
    }

    fn requests(&self) -> Vec<String> {
        std::mem::take(&mut *self.requests.lock())
    }
}

fn fixture(tenant_root: bool, failures: u32) -> Fixture {
    let tree = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(tree.path().join("etc")).unwrap();
    std::fs::create_dir_all(tree.path().join("usr/bin")).unwrap();
    std::fs::write(
        tree.path().join("etc/passwd"),
        "root:x:0:0:root:/root:/bin/sh\n\
         alice:x:1000:1000::/home/alice:/bin/sh\n\
         bob:x:1001:1001::/home/bob:/bin/sh\n",
    )
    .unwrap();
    std::fs::write(
        tree.path().join("etc/group"),
        "root:x:0:\nwheel:x:10:alice\nalice:x:1000:\nbob:x:1001:\n",
    )
    .unwrap();
    std::fs::write(tree.path().join("usr/bin/tool"), "").unwrap();
    let plans = Arc::new(Mutex::new(Vec::new()));
    let events = Arc::new(Mutex::new(Vec::new()));
    let requests = Arc::new(Mutex::new(Vec::new()));
    let table = Arc::new(Mutex::new(String::new()));
    let refused = Arc::new(Mutex::new(Vec::new()));
    let busy = Arc::new(Mutex::new(Vec::new()));
    let host = FakeHost {
        dir: tree.path().join("run"),
        plans: Arc::clone(&plans),
        events: Arc::clone(&events),
        failures: Mutex::new(failures),
        starts: AtomicU64::new(0),
        serve: standard(Arc::clone(&requests)),
        table: Arc::clone(&table),
        refused: Arc::clone(&refused),
        busy: Arc::clone(&busy),
    };
    let oom = Arc::new(OomRecord::default());
    let recorded = Arc::clone(&oom);
    let sentry = AgentSentry::new(
        Box::new(host),
        SentrySettings {
            barrier: false,
            userns: false,
            file_rules: true,
            tenant_root,
        },
        tree.path().to_path_buf(),
        Arc::new(move |end: &MemoryEnd| record_memory_end(&recorded, end)),
    );
    Fixture {
        sentry,
        plans,
        events,
        requests,
        oom,
        tree,
        table,
        refused,
        busy,
    }
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

fn spec(kind: LaunchKind, argv: &[&str], run_as: Option<RunAs>) -> LaunchSpec {
    LaunchSpec {
        kind,
        argv: argv.iter().map(ToString::to_string).collect(),
        env: Vec::new(),
        cwd: None,
        run_as,
        confinement: None,
        oom_score_adj: None,
    }
}

fn user(name: &str) -> Option<RunAs> {
    Some(RunAs::User(RunAsUser {
        name: name.to_string(),
    }))
}

/// Waits at most 10 s until `done` holds of the lines.
fn wait_for(lines: &Mutex<Vec<String>>, done: impl Fn(&[String]) -> bool) {
    let until = Instant::now() + Duration::from_secs(10);
    while !done(&lines.lock()) {
        assert!(
            Instant::now() < until,
            "still waiting; the lines are {:?}",
            lines.lock()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn has(line: &str) -> impl Fn(&[String]) -> bool + '_ {
    move |lines: &[String]| lines.iter().any(|held| held == line)
}

/// Starts `spec` in the sentry and drives it.
fn run(fixture: &Fixture, runtime: &tokio::runtime::Runtime, spec: &LaunchSpec) -> SpawnedProcess {
    let asked = fixture.sentry.ask_start(spec).unwrap();
    runtime.block_on(asked.started()).unwrap()
}

fn recorder(dir: &Path) -> Recorder {
    Recorder::new(
        DiagnosticsPaths {
            proc: dir.join("proc"),
            cpu_online: dir.join("proc/online"),
            workload: None,
            root: dir.to_path_buf(),
            sentry_index: dir.join("index"),
        },
        Arc::new(GuardShared::default()),
        Arc::new(OomRecord::default()),
    )
}

fn diagnostics_request(sentry: bool, period_ms: u32) -> GetDiagnosticsRequest {
    GetDiagnosticsRequest {
        lease_ms: 60_000,
        period_ms,
        top_n: 1,
        include_cmdline: None,
        watermark_percent: 100,
        ack_offer: None,
        sentry: Some(sentry),
    }
}

#[test]
fn an_execution_runs_under_the_sentry_that_diagnostics_list() {
    let fixture = fixture(true, 0);
    fixture.sentry.boot_start();
    assert_eq!(*fixture.events.lock(), ["start 1"]);
    let runtime = runtime();
    let mut spawned = run(
        &fixture,
        &runtime,
        &spec(LaunchKind::Pipes, &["tool", "-x"], None),
    );
    // A process in the sentry has no guest PID.
    assert_eq!(spawned.pid, 0);
    let (stream, mut stdout) = spawned.outputs.remove(0);
    assert_eq!(stream, OutputStream::Stdout);
    let mut out = Vec::new();
    runtime.block_on(stdout.read_to_end(&mut out)).unwrap();
    assert_eq!(out, b"out\n");
    let info = runtime.block_on(spawned.control.exited());
    assert_eq!(info.code, 3);
    assert_eq!(
        *fixture.requests.lock(),
        ["1 hello", "1 spawn /usr/bin/tool 0:0 fds=3 terminal=false"]
    );

    // The drain's agent part is that sentry, with its check, its metrics and its log.
    wait_for(&Mutex::new(Vec::new()), |_| {
        fixture
            .sentry
            .log()
            .is_some_and(|log| !log.bytes.is_empty())
    });
    let dir = tempfile::tempdir().unwrap();
    let recorder = recorder(dir.path());
    recorder.attach_sentry(Arc::new(fixture.sentry.clone()));
    let answer = recorder.answer(&diagnostics_request(true, 60_000));
    let listed = answer.sentries.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].launcher, SentryLauncher::Agent);
    assert_eq!(listed[0].error, None);
    assert_eq!(listed[0].health.timeout_ms, 180_000);
    assert_eq!(listed[0].log, "{\"start\":1}\n");
    let dumps = recorder.dumps(&GetSentryDumpsRequest { containers: None });
    assert_eq!(dumps.sentries[0].launcher, SentryLauncher::Agent);
    recorder.forget();
    wait_for(&fixture.requests, has("1 metrics"));
    wait_for(&fixture.requests, has("1 health"));
}

#[test]
fn a_lease_paces_the_sentrys_watchdog() {
    let fixture = fixture(true, 0);
    fixture.sentry.boot_start();
    let dir = tempfile::tempdir().unwrap();
    let recorder = recorder(dir.path());
    recorder.attach_sentry(Arc::new(fixture.sentry.clone()));
    // No lease: nothing asks the check.
    std::thread::sleep(Duration::from_millis(50));
    assert!(!has("1 health")(&fixture.requests.lock()));
    // A lease of 1 s looks: each look asks it, below the watermark too.
    recorder.request(&diagnostics_request(false, 1000), 64 << 10);
    wait_for(&fixture.requests, |lines| {
        lines.iter().filter(|line| *line == "1 health").count() >= 2
    });
    recorder.forget();
}

#[test]
fn the_start_says_hello_then_posts_the_guard_before_any_process() {
    let fixture = fixture(true, 0);
    // Set before any sentry: posted to the next one before its first process.
    fixture.sentry.set_memory_guard(true);
    fixture.sentry.boot_start();
    let runtime = runtime();
    let spawned = run(
        &fixture,
        &runtime,
        &spec(LaunchKind::Pipes, &["tool"], None),
    );
    runtime.block_on(spawned.control.exited());
    // Set while one runs: posted at once.
    fixture.sentry.set_memory_guard(false);
    wait_for(&fixture.requests, has("1 memory_guard false"));
    assert_eq!(
        *fixture.requests.lock(),
        [
            "1 hello",
            "1 memory_guard true",
            "1 spawn /usr/bin/tool 0:0 fds=3 terminal=false",
            "1 memory_guard false"
        ]
    );
}

#[test]
fn an_ended_sentry_ends_its_processes_with_137_and_the_next_execution_starts_another() {
    let fixture = fixture(true, 0);
    fixture.sentry.boot_start();
    let runtime = runtime();
    let hung = run(
        &fixture,
        &runtime,
        &spec(LaunchKind::Pipes, &["/bin/hang"], None),
    );
    let crashed = run(
        &fixture,
        &runtime,
        &spec(LaunchKind::Pipes, &["/bin/crash"], None),
    );
    assert_eq!(runtime.block_on(crashed.control.exited()).code, ENDED_CODE);
    assert_eq!(runtime.block_on(hung.control.exited()).code, ENDED_CODE);
    wait_for(&fixture.events, has("clear 1"));
    // The group goes before the processes are reported ended and the directory is cleared.
    assert_eq!(*fixture.events.lock(), ["start 1", "stop 101", "clear 1"]);
    // The ring outlives its sentry.
    let log = fixture.sentry.log().unwrap();
    assert_eq!((log.serial, log.running), (1, false));
    assert!(String::from_utf8_lossy(&log.bytes).contains("{\"start\":1}"));
    assert_eq!(
        fixture.sentry.ask(&Request::Health, Duration::from_secs(1)),
        Err(SENTRY_ENDED.to_string())
    );
    assert!(fixture.sentry.dump_target().is_none());
    let mut cursors = Cursors::default();
    let index = fixture.tree.path().join("index");
    let drained = sentries::drain(
        &index,
        &index,
        Some(&fixture.sentry as &dyn OwnSentry),
        &mut cursors,
        1,
    );
    assert_eq!(drained[0].error.as_deref(), Some(sentries::ENDED));
    // The next execution starts the next sentry, whose log is a new source.
    let spawned = run(
        &fixture,
        &runtime,
        &spec(LaunchKind::Pipes, &["tool"], None),
    );
    assert_eq!(runtime.block_on(spawned.control.exited()).code, 3);
    assert_eq!(fixture.events.lock().last().unwrap(), "start 2");
    let log = fixture.sentry.log().unwrap();
    assert_eq!((log.serial, log.running), (2, true));
    assert_eq!(
        fixture.sentry.dump_target().unwrap(),
        (102, fixture.tree.path().join("run/2/control.sock"))
    );
}

#[test]
fn a_tenant_with_no_root_starts_its_sentry_with_the_first_execution_as_its_one_user() {
    let fixture = fixture(false, 0);
    // No sentry at boot.
    fixture.sentry.boot_start();
    assert!(fixture.events.lock().is_empty());
    let root = fixture
        .sentry
        .ask_start(&spec(
            LaunchKind::Pipes,
            &["tool"],
            Some(RunAs::Root(RunAsRoot {})),
        ))
        .unwrap_err();
    assert!(root.error.message.contains("no root"));
    assert!(fixture.events.lock().is_empty());
    let runtime = runtime();
    let spawned = run(
        &fixture,
        &runtime,
        &spec(LaunchKind::Pipes, &["tool"], user("alice")),
    );
    runtime.block_on(spawned.control.exited());
    let alice = TenantUser::new(1000, 1000, &[10, 1000]);
    assert_eq!(fixture.plans.lock()[0].tenant_user, Some(alice.clone()));
    assert_eq!(
        *fixture.requests.lock(),
        [
            "1 hello",
            "1 spawn /usr/bin/tool 1000:1000 fds=3 terminal=false"
        ]
    );
    let bob = fixture
        .sentry
        .ask_start(&spec(LaunchKind::Pipes, &["tool"], user("bob")))
        .unwrap_err();
    assert_eq!(
        bob.error.message,
        "the template's start gives the tenant one user, 1000:1000, and the process is of 1001:1001"
    );
    // The user stays the user of the next sentry.
    let crashed = run(
        &fixture,
        &runtime,
        &spec(LaunchKind::Pipes, &["/bin/crash"], user("alice")),
    );
    runtime.block_on(crashed.control.exited());
    wait_for(&fixture.events, has("clear 1"));
    let spawned = run(
        &fixture,
        &runtime,
        &spec(LaunchKind::Pipes, &["tool"], user("alice")),
    );
    runtime.block_on(spawned.control.exited());
    assert_eq!(fixture.plans.lock()[1].tenant_user, Some(alice));
    assert!(
        fixture
            .sentry
            .ask_start(&spec(LaunchKind::Pipes, &["tool"], user("bob")))
            .is_err()
    );
}

#[test]
fn a_start_that_failed_at_boot_is_tried_again_by_the_first_execution() {
    let fixture = fixture(true, 1);
    fixture.sentry.boot_start();
    assert_eq!(*fixture.events.lock(), ["refused"]);
    assert!(fixture.sentry.log().is_none());
    let runtime = runtime();
    let spawned = run(
        &fixture,
        &runtime,
        &spec(LaunchKind::Pipes, &["tool"], None),
    );
    assert_eq!(runtime.block_on(spawned.control.exited()).code, 3);
    assert_eq!(*fixture.events.lock(), ["refused", "start 1"]);
}

#[test]
fn a_session_gets_the_sentrys_terminal_and_its_signals_are_posted() {
    let fixture = fixture(true, 0);
    let runtime = runtime();
    let session = run(
        &fixture,
        &runtime,
        &spec(
            LaunchKind::Pty {
                rows: 24,
                columns: 80,
            },
            &["/bin/sh"],
            None,
        ),
    );
    assert_eq!(session.outputs.len(), 1);
    assert_eq!(session.outputs[0].0, OutputStream::Pty);
    session.control.resize(30, 100).unwrap();
    session.control.signal(Signal::Kill).unwrap();
    let execution = run(
        &fixture,
        &runtime,
        &spec(LaunchKind::Pipes, &["/bin/hang"], None),
    );
    assert!(execution.control.resize(1, 1).is_err());
    execution.control.signal(Signal::Terminate).unwrap();
    wait_for(&fixture.requests, has("1 signal 15 group=true"));
    assert_eq!(
        *fixture.requests.lock(),
        [
            "1 hello",
            "1 spawn /bin/sh 0:0 fds=2 terminal=true",
            "1 resize 30x100",
            "1 kill_session",
            "1 spawn /bin/hang 0:0 fds=3 terminal=false",
            "1 signal 15 group=true"
        ]
    );
}

#[test]
fn a_refused_confinement_and_a_missing_program_ask_no_sentry() {
    let fixture = fixture(true, 0);
    let mut hardened = spec(LaunchKind::Pipes, &["tool"], None);
    hardened.confinement = Some(agentrun_guest_wire::operations::Confinement::Hardened(
        agentrun_guest_wire::operations::HardenedConfinement {},
    ));
    assert!(fixture.sentry.ask_start(&hardened).is_err());
    assert!(fixture.events.lock().is_empty());
    let missing = fixture
        .sentry
        .ask_start(&spec(LaunchKind::Pipes, &["absent"], None))
        .unwrap_err();
    assert!(missing.error.message.contains("`absent` is missing"));
}

#[test]
fn an_end_for_memory_counts_an_oom_kill_of_the_cgroup() {
    let fixture = fixture(true, 0);
    let name = "n".repeat(100);
    record_memory_end(
        &fixture.oom,
        &MemoryEnd {
            pid: 9,
            cause: agentrun_sentry_control::MemoryCause::Wall,
            comm: name,
            resident_pages: 3,
        },
    );
    let (count, kills) = fixture.oom.snapshot();
    assert_eq!(count, 1);
    assert_eq!(kills[0].pid, 9);
    assert_eq!(kills[0].process.chars().count(), COMMAND_MAX);
    assert_eq!(kills[0].scope, OomScope::Cgroup);
    assert_eq!(kills[0].rss_bytes, Some(3 * PAGE));
}

#[test]
fn the_settings_follow_the_command_line() {
    let arguments = SentryArguments {
        indirect_branch_barrier: true,
        user_namespace: false,
        landlock_file_rules: true,
        tenant_root: false,
        ..SentryArguments::default()
    };
    assert_eq!(
        SentrySettings::of(&arguments),
        SentrySettings {
            barrier: true,
            userns: false,
            file_rules: true,
            tenant_root: false,
        }
    );
}

#[test]
fn every_mount_of_the_tree_enters_at_the_start_and_a_synchronization_follows_the_table() {
    let fixture = fixture(true, 0);
    fixture.mount(&[
        (10, 2, "/run", "rw,nosuid,nodev,relatime", "tmpfs"),
        (
            11,
            10,
            "/run/agentrun-tools",
            "ro,nosuid,nodev,noatime",
            "ext4",
        ),
        (12, 2, "/proc", "rw", "proc"),
        (13, 2, "/data", "rw,noexec", "ext4"),
    ]);
    fixture.sentry.boot_start();
    assert_eq!(
        fixture.events(),
        [
            "start 1",
            "bind 1/m1 /data ro=false noexec=true strictatime=true",
            "bind 1/m2 /run ro=false noexec=false strictatime=false",
            "bind 1/m3 /run/agentrun-tools ro=true noexec=false strictatime=false",
        ]
    );
    assert_eq!(
        fixture.requests(),
        [
            "1 hello",
            "1 add_bind /data m1",
            "1 add_bind /run m2",
            "1 add_bind /run/agentrun-tools m3",
        ]
    );

    // A synchronization with nothing new changes nothing.
    fixture.sentry.sync_view().unwrap();
    assert!(fixture.events().is_empty());
    assert!(fixture.requests().is_empty());

    // /data goes and /cache comes: the one leaves detached, then the other enters.
    fixture.mount(&[
        (10, 2, "/run", "rw,nosuid,nodev,relatime", "tmpfs"),
        (
            11,
            10,
            "/run/agentrun-tools",
            "ro,nosuid,nodev,noatime",
            "ext4",
        ),
        (14, 2, "/cache", "ro,relatime", "nfs"),
    ]);
    fixture.sentry.sync_view().unwrap();
    assert_eq!(
        fixture.events(),
        [
            "unbind 1/m1 strict=false",
            "bind 1/m4 /cache ro=true noexec=false strictatime=false",
        ]
    );
    assert_eq!(
        fixture.requests(),
        ["1 remove_bind /data", "1 add_bind /cache m4"]
    );
}

#[test]
fn a_mount_over_a_mount_enters_on_top_and_the_covered_bind_is_detached() {
    let fixture = fixture(true, 0);
    fixture.mount(&[(20, 2, "/data", "ro", "tmpfs")]);
    fixture.sentry.boot_start();
    fixture.events();
    fixture.requests();
    // An export over the placeholder.
    fixture.mount(&[
        (20, 2, "/data", "ro", "tmpfs"),
        (21, 20, "/data", "rw", "nfs"),
    ]);
    fixture.sentry.sync_view().unwrap();
    assert_eq!(
        fixture.events(),
        [
            "bind 1/m2 /data ro=false noexec=false strictatime=true",
            "unbind 1/m1 strict=false",
        ]
    );
    assert_eq!(fixture.requests(), ["1 add_bind /data m2"]);
    // The export goes strictly: its copy is released, and the placeholder's shows again.
    fixture.sentry.release("/data", true).unwrap();
    fixture.mount(&[(20, 2, "/data", "ro", "tmpfs")]);
    fixture.sentry.sync_view().unwrap();
    assert_eq!(fixture.events(), ["unbind 1/m2 strict=true"]);
    assert_eq!(fixture.requests(), ["1 remove_bind /data"]);
}

#[test]
fn a_strict_release_a_tenant_holds_puts_the_copy_back_and_names_the_holders() {
    let fixture = fixture(true, 0);
    fixture.mount(&[(30, 2, "/scratch", "rw", "ext4")]);
    fixture.sentry.boot_start();
    fixture.events();
    fixture.requests();
    fixture.busy.lock().push("m1".to_string());
    assert_eq!(
        fixture.sentry.release("/scratch", true),
        Err(Released::Busy(vec!["7 (sqlite3)".to_string()]))
    );
    assert_eq!(fixture.events(), ["busy 1/m1"]);
    assert_eq!(
        fixture.requests(),
        [
            "1 remove_bind /scratch",
            "1 add_bind /scratch m1",
            "1 holders /scratch 8",
        ]
    );
    // The holder ended: the release goes through, and a path with no bind releases nothing.
    fixture.busy.lock().clear();
    fixture.sentry.release("/scratch", true).unwrap();
    fixture.sentry.release("/elsewhere", true).unwrap();
    assert_eq!(fixture.events(), ["unbind 1/m1 strict=true"]);
    assert_eq!(fixture.requests(), ["1 remove_bind /scratch"]);
}

#[test]
fn a_start_whose_view_does_not_follow_the_tree_ends_and_the_next_enters_everything_again() {
    let fixture = fixture(true, 0);
    fixture.mount(&[(40, 2, "/a", "rw", "ext4"), (41, 2, "/b", "rw", "ext4")]);
    fixture.refused.lock().push("/b".to_string());
    fixture.sentry.boot_start();
    let events = fixture.events();
    assert_eq!(
        &events[..3],
        [
            "start 1",
            "bind 1/m1 /a ro=false noexec=false strictatime=true",
            "refused bind /b"
        ]
    );
    assert!(events.contains(&"stop 101".to_string()), "{events:?}");
    assert!(events.contains(&"clear 1".to_string()), "{events:?}");
    // No sentry lives: the release and the synchronization have nothing to change.
    fixture.sentry.release("/a", true).unwrap();
    fixture.sentry.sync_view().unwrap();
    fixture.events();
    fixture.requests();

    fixture.refused.lock().clear();
    let runtime = runtime();
    let process = run(
        &fixture,
        &runtime,
        &spec(LaunchKind::Pipes, &["/usr/bin/tool"], None),
    );
    let events = fixture.events();
    assert_eq!(
        &events[..3],
        [
            "start 2",
            "bind 2/m1 /a ro=false noexec=false strictatime=true",
            "bind 2/m2 /b ro=false noexec=false strictatime=true",
        ]
    );
    assert_eq!(runtime.block_on(process.control.exited()).code, 3);
}
