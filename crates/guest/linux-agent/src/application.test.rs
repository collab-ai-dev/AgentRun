use std::collections::BTreeMap;

use agentrun_guest_wire::operations::{EnvironmentApplyMode, SetEnvironmentRequest};

use super::*;

const EPOCH: &str = "0123456789abcdef0123456789abcdef";

fn set(
    mode: EnvironmentApplyMode,
    env: &[(&str, &str)],
    revision: Option<u64>,
) -> SetEnvironmentRequest {
    SetEnvironmentRequest {
        env: env
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect(),
        mode,
        epoch: Some(EPOCH.to_owned()),
        revision,
        reader_gid: None,
    }
}

#[test]
fn a_set_merges_replaces_or_keeps_and_moves_the_revision() {
    let held = Environment::new(EPOCH.to_owned());
    let first = held
        .apply(&set(
            EnvironmentApplyMode::Replace,
            &[("A", "1"), ("B", "2")],
            None,
        ))
        .unwrap();
    assert_eq!(first.revision, 1);
    let merged = first
        .apply(&set(EnvironmentApplyMode::Merge, &[("B", "3")], None))
        .unwrap();
    assert_eq!(merged.revision, 2);
    assert_eq!(
        merged.entries,
        BTreeMap::from([
            ("A".to_owned(), "1".to_owned()),
            ("B".to_owned(), "3".to_owned())
        ])
    );
    let kept = merged
        .apply(&set(EnvironmentApplyMode::Inherit, &[], None))
        .unwrap();
    assert_eq!(kept, merged);
    // A replay of the same revision with the same values is taken; other values are not.
    assert!(
        merged
            .apply(&set(EnvironmentApplyMode::Merge, &[("B", "3")], Some(2)))
            .is_ok()
    );
    assert!(
        merged
            .apply(&set(EnvironmentApplyMode::Merge, &[("B", "4")], Some(2)))
            .is_err()
    );
    assert!(
        merged
            .apply(&set(EnvironmentApplyMode::Replace, &[], Some(1)))
            .is_err(),
        "a lower revision"
    );
}

#[test]
fn a_set_refuses_another_run_a_bad_name_and_a_reserved_one() {
    let held = Environment::new(EPOCH.to_owned());
    let mut other = set(EnvironmentApplyMode::Replace, &[], None);
    other.epoch = Some("ffffffffffffffffffffffffffffffff".to_owned());
    assert!(held.apply(&other).is_err());
    assert!(
        held.apply(&set(EnvironmentApplyMode::Merge, &[("1BAD", "x")], None))
            .is_err()
    );
    assert!(
        held.apply(&set(
            EnvironmentApplyMode::Merge,
            &[("AGENTRUN_INTERNAL_TOKEN", "x")],
            None
        ))
        .is_err()
    );
    let big = "x".repeat(40_000);
    assert!(
        held.apply(&set(EnvironmentApplyMode::Merge, &[("BIG", &big)], None))
            .is_err(),
        "a value above its bound"
    );
}

#[test]
fn an_http_status_line_passes_only_for_2xx() {
    assert!(status_is_success(b"HTTP/1.1 200"));
    assert!(status_is_success(b"HTTP/1.0 204 No"));
    assert!(!status_is_success(b"HTTP/1.1 302"));
    assert!(!status_is_success(b"HTTP/1.1 500"));
    assert!(!status_is_success(b"SSH-2.0-x"));
    assert!(!status_is_success(b""));
}

/// A host whose launches end only when signalled, and whose checks answer `alive`.
#[derive(Default)]
struct Fake {
    alive: std::sync::atomic::AtomicBool,
    checks: std::sync::atomic::AtomicU32,
    /// Each launch's signals: `true` for SIGKILL.
    signals: Arc<Mutex<Vec<bool>>>,
    launches: Arc<std::sync::atomic::AtomicU64>,
    /// The code each launch ends with at once, and what it wrote; none runs on.
    ends: Mutex<Option<(i64, String)>>,
    /// The code the stop command ends with.
    stop: std::sync::atomic::AtomicI64,
    /// Whether the application outlives every signal.
    immortal: std::sync::atomic::AtomicBool,
    /// Whether the application's launches are refused.
    refuses: std::sync::atomic::AtomicBool,
    /// A hold that comes and goes within each check.
    cut: Mutex<Option<Arc<Held>>>,
    /// Whether a launch that ends at once ends for the guest's memory.
    for_memory: std::sync::atomic::AtomicBool,
    /// The checks that hang to their bound before one answers.
    hangs: std::sync::atomic::AtomicU32,
    /// The token in the environment of each launch of the application.
    took: Mutex<Vec<Option<String>>>,
    /// Every launch of the application: its ID and its exit.
    runs: Mutex<Vec<(u64, watch::Receiver<Option<i64>>)>>,
    /// The launches whose leavings were ended, each with the launches there were at that moment.
    left: Arc<Mutex<Vec<(u64, u64)>>>,
}

impl Fake {
    /// The IDs of the application's processes that run.
    fn alive(&self) -> Vec<u64> {
        let runs = self.runs.lock();
        let running = runs.iter().filter(|(_, exit)| exit.borrow().is_none());
        running.map(|(id, _)| *id).collect()
    }
}

impl AppHost for Fake {
    fn launch(
        &self,
        command: ExecRequest,
        env: BTreeMap<String, String>,
        what: LaunchFor,
    ) -> BoxFuture<Result<Launched, AgentError>> {
        use std::sync::atomic::Ordering;
        let stops = command.argv[0] == "/stop";
        assert_eq!(what == LaunchFor::Aside, stops);
        if !stops {
            self.took.lock().push(env.get("TOKEN").cloned());
        }
        if !stops && self.refuses.load(Ordering::SeqCst) {
            return Box::pin(async { Err(agentrun_agent_core::internal("no such file")) });
        }
        let immortal = !stops && self.immortal.load(Ordering::SeqCst);
        let id = self
            .launches
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            + 1;
        let (ended, exit) = watch::channel(None);
        let signals = Arc::clone(&self.signals);
        let said = Arc::new(LastOutput::default());
        let written = Arc::clone(&said);
        if let Some((code, wrote)) = self.ends.lock().clone() {
            said.push(wrote.as_bytes());
            said.end();
            ended.send_replace(Some(code));
        }
        if stops {
            ended.send_replace(Some(self.stop.load(Ordering::SeqCst)));
        } else {
            self.runs.lock().push((id, exit.clone()));
        }
        let for_memory = Arc::new(AtomicBool::new(self.for_memory.load(Ordering::SeqCst)));
        let left = Arc::clone(&self.left);
        let launches = Arc::clone(&self.launches);
        Box::pin(async move {
            Ok(Launched {
                id,
                end_left: Arc::new(move || {
                    left.lock().push((id, launches.load(Ordering::SeqCst)));
                    Box::pin(std::future::ready(()))
                }),
                said,
                for_memory,
                signal: Arc::new(move |kill| {
                    signals.lock().push(kill);
                    if immortal {
                        return;
                    }
                    written.end();
                    let _ = ended.send(Some(if kill { 137 } else { 143 }));
                }),
                exit,
            })
        })
    }

    fn check(
        &self,
        probe: ApplicationProbe,
        _place: ExecRequest,
        _env: BTreeMap<String, String>,
        timeout: Duration,
    ) -> BoxFuture<bool> {
        assert!(matches!(probe, ApplicationProbe::Tcp(_)));
        self.checks
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let alive = self.alive.load(std::sync::atomic::Ordering::SeqCst);
        if let Some(gate) = &*self.cut.lock() {
            gate.holds.begin();
            gate.holds.end();
        }
        let left = |left: u32| left.checked_sub(1);
        let order = std::sync::atomic::Ordering::SeqCst;
        let hangs = self.hangs.fetch_update(order, order, left).is_ok();
        Box::pin(async move {
            if hangs {
                tokio::time::sleep(timeout).await;
            }
            alive && !hangs
        })
    }
}

/// A gate held or not, and a restore count.
struct Held {
    holds: agentrun_agent_core::HoldCount,
    restores: watch::Sender<u64>,
}

impl CheckGate for Held {
    fn holds(&self) -> agentrun_agent_core::CheckHolds {
        self.holds.now()
    }

    fn restores(&self) -> watch::Receiver<u64> {
        self.restores.subscribe()
    }
}

/// An agent that holds `environment` all the time.
fn held(environment: &Environment) -> Now {
    of(&Arc::new(Mutex::new(environment.clone())))
}

/// What `agent` holds at each moment.
fn of(agent: &Arc<Mutex<Environment>>) -> Now {
    let agent = Arc::clone(agent);
    Arc::new(move || agent.lock().clone())
}

fn declared(restart: Option<RestartPolicy>) -> StartApplicationRequest {
    use agentrun_guest_wire::operations::{
        ApplicationReadiness, Liveness, Supervision, TcpLivenessProbe,
    };
    StartApplicationRequest {
        command: ExecRequest {
            argv: vec!["/app".to_owned()],
            cwd: None,
            env: None,
            run_as: None,
            confinement: None,
            name: None,
            supervision: Some(Supervision {
                liveness: Some(Liveness {
                    probe: LivenessProbe::Tcp(TcpLivenessProbe { port: 8080 }),
                    period_ms: 10,
                    timeout_ms: 10,
                    failure_threshold: 3,
                    initial_delay_ms: None,
                }),
                restart,
            }),
            whole_tree: None,
            oom_score_adj: None,
            output_window: None,
        },
        readiness: ApplicationReadiness {
            probe: ApplicationProbe::Tcp(TcpLivenessProbe { port: 8080 }),
            period_ms: 10,
            timeout_ms: 10,
        },
        stop: None,
    }
}

#[tokio::test]
async fn an_ended_application_is_failed_with_its_code_and_what_it_wrote_last() {
    let host = Arc::new(Fake::default());
    *host.ends.lock() = Some((3, "no such table\n".to_owned()));
    let environment = Environment::new(EPOCH.to_owned());
    let application = Application::new(Arc::clone(&host), held(&environment));
    let mut request = declared(None);
    request.command.supervision = None;
    application.start(request.clone()).await.unwrap();
    settle().await;
    let status = application.status();
    assert_eq!(status.phase, ApplicationPhase::Failed);
    assert_eq!(status.exit_code, Some(3));
    assert_eq!(status.last_output.as_deref(), Some("no such table"));

    // One that ended with 0 and says how it is stopped only launched what runs.
    for (code, launcher) in [(0, true), (1, false)] {
        *host.ends.lock() = Some((code, String::new()));
        let application = Application::new(Arc::clone(&host), held(&environment));
        request.stop = Some(agentrun_guest_wire::operations::ApplicationStop {
            argv: vec!["/stop".to_owned()],
            timeout_ms: 100,
        });
        application.start(request.clone()).await.unwrap();
        settle().await;
        let status = application.status();
        assert_eq!(status.phase == ApplicationPhase::Running, launcher);
        assert_eq!(status.exit_code, (!launcher).then_some(code));
        assert_eq!(status.last_output, None);
        // Its replacement waits for the readiness check past the end of the launcher.
        if launcher {
            host.alive.store(true, std::sync::atomic::Ordering::SeqCst);
            let restart = RestartApplicationRequest {
                expected_epoch: environment.epoch.clone(),
                expected_revision: environment.revision,
                expected_generation: Some(1),
                wait_ms: 1_000,
            };
            let replaced = application.restart("again", &restart).await.unwrap();
            assert_eq!(replaced.phase, ApplicationPhase::Ready, "{replaced:?}");
            settle().await;
            assert_eq!(application.status().phase, ApplicationPhase::Ready);
            assert!(
                host.left.lock().is_empty(),
                "its stop ends what it launched"
            );
        }
    }
}

#[tokio::test]
async fn the_last_output_is_bounded_and_starts_with_a_whole_character() {
    let said = LastOutput::default();
    said.push(&[b'a'; 3 * LAST_OUTPUT_MAX]);
    said.push("é".repeat(LAST_OUTPUT_MAX / 2 - 1).as_bytes());
    said.push(b"!");
    said.end();
    let text = said.of_ended().await.unwrap();
    assert!(text.len() <= LAST_OUTPUT_MAX);
    assert!(text.starts_with('a') && text.ends_with("é!"));
    said.push(b"!!");
    let text = said.of_ended().await.unwrap();
    assert!(!text.contains('\u{fffd}'), "a character without its start");
    // One whose pipe stays open is read as it stands after the grace.
    let open = LastOutput::default();
    open.push(b"half");
    assert_eq!(open.of_ended().await.as_deref(), Some("half"));
}

async fn settle() {
    tokio::time::sleep(Duration::from_millis(150)).await;
}

#[tokio::test]
async fn a_live_application_keeps_running_and_a_dead_one_ends_after_its_failures() {
    let host = Arc::new(Fake::default());
    host.alive.store(true, std::sync::atomic::Ordering::SeqCst);
    let environment = Environment::new(EPOCH.to_owned());
    let application = Application::new(Arc::clone(&host), held(&environment));
    let started = application.start(declared(None)).await.unwrap();
    assert_eq!(started.phase, ApplicationPhase::Running);
    settle().await;
    assert!(host.checks.load(std::sync::atomic::Ordering::SeqCst) >= 3);
    assert!(host.signals.lock().is_empty());
    assert_eq!(application.status().phase, ApplicationPhase::Running);
    // Dead: three failures in a row end it with SIGTERM; no restart is declared.
    host.alive.store(false, std::sync::atomic::Ordering::SeqCst);
    settle().await;
    assert_eq!(*host.signals.lock(), vec![false]);
    let status = application.status();
    assert_eq!(status.phase, ApplicationPhase::Failed);
    assert!(status.failure.unwrap().contains("liveness"));
    assert_eq!(status.execution_id, None);
}

#[tokio::test]
async fn no_check_runs_while_the_checks_are_held() {
    let host = Arc::new(Fake::default());
    let environment = Environment::new(EPOCH.to_owned());
    let application = Application::new(Arc::clone(&host), held(&environment));
    let gate = Arc::new(Held {
        holds: agentrun_agent_core::HoldCount::default(),
        restores: watch::channel(0).0,
    });
    gate.holds.begin();
    application.attach_checks(Arc::clone(&gate) as Arc<dyn CheckGate>);
    application
        .start(declared(Some(RestartPolicy::OnFailure)))
        .await
        .unwrap();
    settle().await;
    assert_eq!(host.checks.load(std::sync::atomic::Ordering::SeqCst), 0);
    assert_eq!(application.status().phase, ApplicationPhase::Running);
    // Released: the dead application ends, and its restart policy counts the end a failure.
    gate.holds.end();
    settle().await;
    assert_eq!(*host.signals.lock(), vec![false]);
    assert_eq!(application.status().phase, ApplicationPhase::Running);
}

#[tokio::test]
async fn a_check_that_a_hold_cut_through_counts_no_failure() {
    let host = Arc::new(Fake::default());
    let environment = Environment::new(EPOCH.to_owned());
    let application = Application::new(Arc::clone(&host), held(&environment));
    let gate = Arc::new(Held {
        holds: agentrun_agent_core::HoldCount::default(),
        restores: watch::channel(0).0,
    });
    *host.cut.lock() = Some(Arc::clone(&gate));
    application.attach_checks(Arc::clone(&gate) as Arc<dyn CheckGate>);
    application.start(declared(None)).await.unwrap();
    // It answers no check, and a hold came and went within each one.
    settle().await;
    assert!(host.checks.load(std::sync::atomic::Ordering::SeqCst) >= 3);
    assert!(host.signals.lock().is_empty());
    // Without one its failures count.
    *host.cut.lock() = None;
    settle().await;
    assert_eq!(*host.signals.lock(), vec![false]);
}

fn replacing(
    environment: &Environment,
    generation: u64,
    wait_ms: u32,
) -> RestartApplicationRequest {
    RestartApplicationRequest {
        expected_epoch: environment.epoch.clone(),
        expected_revision: environment.revision,
        expected_generation: Some(generation),
        wait_ms,
    }
}

/// An application that runs on `host`, ready, with a declared stop and no liveness.
async fn running(
    host: &Arc<Fake>,
    restart: Option<RestartPolicy>,
    environment: Now,
) -> Application<Fake> {
    running_within(host, restart, environment, 10).await
}

/// One that is ready within `timeout_ms` of its start.
async fn running_within(
    host: &Arc<Fake>,
    restart: Option<RestartPolicy>,
    environment: Now,
    timeout_ms: u32,
) -> Application<Fake> {
    host.alive.store(true, std::sync::atomic::Ordering::SeqCst);
    let mut request = declared(restart);
    request.readiness.timeout_ms = timeout_ms;
    if let Some(supervision) = &mut request.command.supervision {
        supervision.liveness = None;
    }
    request.stop = Some(agentrun_guest_wire::operations::ApplicationStop {
        argv: vec!["/stop".to_owned()],
        timeout_ms: 100,
    });
    let application = Application::new(Arc::clone(host), environment);
    application.start(request).await.unwrap();
    application
}

#[tokio::test(start_paused = true)]
async fn a_failed_stop_replaces_nothing_and_the_next_restart_ends_the_run() {
    use std::sync::atomic::Ordering;
    let host = Arc::new(Fake::default());
    let old = Environment::new(EPOCH.to_owned());
    let agent = Arc::new(Mutex::new(old.clone()));
    let application = running(&host, None, of(&agent)).await;
    assert_eq!(host.alive(), [1]);
    host.stop.store(1, Ordering::SeqCst);
    let new = Environment { revision: 7, ..old };
    *agent.lock() = new.clone();
    let asked = replacing(&new, 1, 1_000);
    let failed = application.restart("first", &asked).await.unwrap();
    assert_eq!(failed.phase, ApplicationPhase::Failed);
    assert!(failed.failure.as_ref().unwrap().contains("exited 1"));
    assert_eq!(failed.generation, 1);
    assert_eq!(host.alive(), [1], "the run before, and nothing beside it");
    assert!(host.signals.lock().is_empty());
    let status = application.status();
    assert_eq!(status.phase, ApplicationPhase::Running);
    assert_eq!(status.execution_id, Some(1));
    assert_eq!(status.environment_revision, 0, "it runs under its own");
    // The same request again answers what it was told, and runs no stop.
    let launches = host.launches.load(Ordering::SeqCst);
    let again = application.restart("first", &asked).await.unwrap();
    assert_eq!(again, failed);
    assert_eq!(host.launches.load(Ordering::SeqCst), launches);
    // The next one whose stop works ends the run, and leaves exactly one.
    host.stop.store(0, Ordering::SeqCst);
    let replaced = application.restart("second", &asked).await.unwrap();
    assert_eq!(replaced.phase, ApplicationPhase::Ready, "{replaced:?}");
    assert_eq!(replaced.generation, 2);
    assert_eq!(replaced.environment_revision, 7);
    assert_eq!(host.alive(), [replaced.execution_id.unwrap()]);
    assert_eq!(*host.signals.lock(), [false]);
}

#[tokio::test(start_paused = true)]
async fn a_run_that_outlives_every_signal_is_replaced_by_nothing() {
    use std::sync::atomic::Ordering;
    let host = Arc::new(Fake::default());
    host.immortal.store(true, Ordering::SeqCst);
    let environment = Environment::new(EPOCH.to_owned());
    let application = running(&host, None, held(&environment)).await;
    let asked = replacing(&environment, 1, 60_000);
    let failed = application.restart("a", &asked).await;
    let failed = failed.unwrap();
    assert_eq!(failed.phase, ApplicationPhase::Failed);
    assert!(failed.failure.unwrap().contains("did not end"));
    assert_eq!(*host.signals.lock(), [false, true]);
    assert_eq!(host.alive(), [1]);
    // No time at all touches nothing, not even by its stop command.
    let launches = host.launches.load(Ordering::SeqCst);
    let asked = replacing(&environment, 1, 0);
    let failed = application.restart("b", &asked).await;
    assert_eq!(failed.unwrap().phase, ApplicationPhase::Failed);
    assert_eq!(host.launches.load(Ordering::SeqCst), launches);
}

#[tokio::test(start_paused = true)]
async fn a_restart_in_a_supervisions_pause_leaves_one_process() {
    use std::sync::atomic::Ordering;
    let host = Arc::new(Fake::default());
    let environment = Environment::new(EPOCH.to_owned());
    *host.ends.lock() = Some((9, String::new()));
    let application = running(&host, Some(RestartPolicy::Always), held(&environment)).await;
    // It ended at once, and the supervision waits its first pause.
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(host.alive().is_empty());
    assert_eq!(*host.left.lock(), [(1, 1)], "its next run needs its ports");
    *host.ends.lock() = None;
    let asked = replacing(&environment, 1, 5_000);
    let replaced = application.restart("a", &asked).await;
    assert_eq!(replaced.unwrap().phase, ApplicationPhase::Ready);
    assert!(
        host.signals.lock().is_empty(),
        "an ended group is no longer its own"
    );
    let one = host.alive();
    assert_eq!(one.len(), 1);
    tokio::time::sleep(RESTART_MOST * 2).await;
    assert_eq!(host.alive(), one, "the supervision before starts nothing");
    assert_eq!(
        host.launches.load(Ordering::SeqCst),
        3,
        "a start, a stop, a start"
    );
}

#[tokio::test(start_paused = true)]
async fn what_an_ended_run_left_is_ended_before_the_next_one_starts() {
    let host = Arc::new(Fake::default());
    let environment = Environment::new(EPOCH.to_owned());
    *host.ends.lock() = Some((9, String::new()));
    let application = running(&host, None, held(&environment)).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(application.status().phase, ApplicationPhase::Failed);
    assert!(
        host.left.lock().is_empty(),
        "nothing ends because its parent ended"
    );
    // The stop is the second launch and the new run the third, which ends at once as well.
    let asked = replacing(&environment, 1, 5_000);
    let failed = application.restart("a", &asked).await.unwrap();
    assert_eq!(failed.phase, ApplicationPhase::Failed);
    assert_eq!(*host.left.lock(), [(1, 2), (3, 3)]);
    *host.ends.lock() = None;
    let asked = replacing(&environment, 2, 5_000);
    let replaced = application.restart("b", &asked).await.unwrap();
    assert_eq!(replaced.phase, ApplicationPhase::Ready, "{replaced:?}");
    assert_eq!(host.left.lock().len(), 2, "each is ended once");
}

#[tokio::test(start_paused = true)]
async fn a_supervised_start_that_fails_is_tried_again() {
    use std::sync::atomic::Ordering;
    let host = Arc::new(Fake::default());
    let environment = Environment::new(EPOCH.to_owned());
    *host.ends.lock() = Some((9, String::new()));
    let application = running(&host, Some(RestartPolicy::OnFailure), held(&environment)).await;
    host.refuses.store(true, Ordering::SeqCst);
    *host.ends.lock() = None;
    tokio::time::sleep(RESTART_FIRST + Duration::from_secs(1)).await;
    let status = application.status();
    assert_eq!(status.phase, ApplicationPhase::Failed);
    assert!(status.failure.unwrap().contains("did not start again"));
    host.refuses.store(false, Ordering::SeqCst);
    tokio::time::sleep(RESTART_FIRST * 2).await;
    let status = application.status();
    assert_eq!(status.phase, ApplicationPhase::Running);
    assert_eq!(status.failure, None);
    assert_eq!(host.alive().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_readiness_that_never_passes_runs_the_stop_and_ends_the_new_run() {
    use std::sync::atomic::Ordering;
    let host = Arc::new(Fake::default());
    let environment = Environment::new(EPOCH.to_owned());
    let application = running(&host, None, held(&environment)).await;
    host.alive.store(false, Ordering::SeqCst);
    let asked = replacing(&environment, 1, 1_000);
    let failed = application.restart("a", &asked).await;
    let failed = failed.unwrap();
    assert_eq!(failed.phase, ApplicationPhase::Failed);
    assert_eq!(failed.generation, 2);
    assert!(failed.failure.unwrap().contains("readiness"));
    assert!(host.alive().is_empty());
    assert_eq!(
        host.launches.load(Ordering::SeqCst),
        4,
        "two starts, two stops"
    );
}

#[tokio::test(start_paused = true)]
async fn a_check_that_hangs_leaves_time_for_the_next_and_hides_no_exit() {
    use std::sync::atomic::Ordering;
    let host = Arc::new(Fake::default());
    let environment = Environment::new(EPOCH.to_owned());
    let application = running_within(&host, None, held(&environment), 60_000).await;
    host.hangs.store(1, Ordering::SeqCst);
    let began = tokio::time::Instant::now();
    let asked = replacing(&environment, 1, 60_000);
    let ready = application.restart("a", &asked).await.unwrap();
    assert_eq!(ready.phase, ApplicationPhase::Ready, "{ready:?}");
    let took = began.elapsed();
    assert!((5_000..6_000).contains(&took.as_millis()), "{took:?}");

    // One that exits while its check hangs fails at once.
    host.hangs.store(1, Ordering::SeqCst);
    *host.ends.lock() = Some((3, "no config".to_owned()));
    let began = tokio::time::Instant::now();
    let asked = replacing(&environment, 2, 60_000);
    let failed = application.restart("b", &asked).await.unwrap();
    assert_eq!(failed.phase, ApplicationPhase::Failed);
    assert!(failed.failure.unwrap().contains("exited 3"));
    assert!(began.elapsed() < Duration::from_millis(200));
}

#[test]
fn an_acknowledged_update_outlives_every_read_beside_it_and_a_read_writes_no_file() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("agentrun/environment.env");
    let held = HeldEnvironment::new(Environment::new(EPOCH.to_owned()), file.clone());
    let read = set(EnvironmentApplyMode::Inherit, &[], None);
    held.set(&read).unwrap();
    assert!(!file.exists(), "a read publishes nothing");

    let done = AtomicBool::new(false);
    std::thread::scope(|threads| {
        for _ in 0..2 {
            threads.spawn(|| {
                while !done.load(Ordering::Acquire) {
                    held.set(&read).unwrap();
                }
            });
        }
        let updates: Vec<_> = ["A", "B"]
            .into_iter()
            .map(|name| {
                let held = &held;
                threads.spawn(move || {
                    for value in 0..200 {
                        let value = value.to_string();
                        held.set(&set(EnvironmentApplyMode::Merge, &[(name, &value)], None))
                            .unwrap();
                        assert_eq!(held.get().entries.get(name), Some(&value));
                    }
                })
            })
            .collect();
        let ended: Vec<_> = updates.into_iter().map(|update| update.join()).collect();
        done.store(true, Ordering::Release);
        assert!(ended.iter().all(Result::is_ok));
    });
    let last = held.get();
    assert_eq!(last.revision, 400, "each update took a revision of its own");
    let published = std::fs::read_to_string(&file).unwrap();
    assert_eq!(EnvFile::parse(&published).unwrap(), last.file());
}

/// A token that was taken back while the application waited to come up again is not what it comes
/// up with, and neither is what the build of its checkpoint held.
#[tokio::test(start_paused = true)]
async fn a_supervised_start_takes_the_environment_of_then() {
    let host = Arc::new(Fake::default());
    let with = |revision: u64, token: &str| Environment {
        revision,
        entries: BTreeMap::from([("TOKEN".to_owned(), token.to_owned())]),
        ..Environment::new(EPOCH.to_owned())
    };
    let agent = Arc::new(Mutex::new(with(1, "old")));
    *host.ends.lock() = Some((9, String::new()));
    let application = running(&host, Some(RestartPolicy::Always), of(&agent)).await;
    *host.ends.lock() = None;
    // It ended at once, and waits out its first pause.
    tokio::time::sleep(RESTART_FIRST / 2).await;
    assert_eq!(application.status().environment_revision, 1);
    *agent.lock() = with(2, "new");
    tokio::time::sleep(RESTART_FIRST).await;
    assert_eq!(host.alive().len(), 1);
    let took = [Some("old".to_owned()), Some("new".to_owned())];
    assert_eq!(*host.took.lock(), took);
    assert_eq!(application.status().environment_revision, 2);
}

/// A restart that waits for its turn is checked against what the agent holds once it has it.
#[tokio::test(start_paused = true)]
async fn a_restart_is_checked_against_the_environment_of_its_turn() {
    let host = Arc::new(Fake::default());
    let old = Environment::new(EPOCH.to_owned());
    let agent = Arc::new(Mutex::new(old.clone()));
    let application = running(&host, None, of(&agent)).await;
    let turn = application.turn.lock().await;
    let asked = replacing(&old, 1, 1_000);
    let waiting = application.restart("a", &asked);
    tokio::pin!(waiting);
    assert!(futures_now(waiting.as_mut()).await.is_none());
    agent.lock().revision = 5;
    drop(turn);
    let refused = waiting.await.unwrap_err();
    assert_eq!(refused.code, AgentErrorCode::Conflict);
    assert_eq!(host.alive(), [1], "it runs on");
}

/// What `future` answers now, if it does.
async fn futures_now<F: Future + Unpin>(mut future: F) -> Option<F::Output> {
    std::future::poll_fn(|context| {
        std::task::Poll::Ready(match std::pin::Pin::new(&mut future).poll(context) {
            std::task::Poll::Ready(answer) => Some(answer),
            std::task::Poll::Pending => None,
        })
    })
    .await
}

#[tokio::test(start_paused = true)]
async fn a_readiness_is_given_its_own_time_and_not_the_whole_wait() {
    let host = Arc::new(Fake::default());
    let environment = Environment::new(EPOCH.to_owned());
    let application = running_within(&host, None, held(&environment), 2_000).await;
    host.alive.store(false, Ordering::SeqCst);
    let began = tokio::time::Instant::now();
    let asked = replacing(&environment, 1, 600_000);
    let failed = application.restart("a", &asked).await.unwrap();
    assert_eq!(failed.phase, ApplicationPhase::Failed);
    assert!(failed.failure.unwrap().contains("within 2000 ms"));
    assert!(began.elapsed() < Duration::from_secs(4));
}

#[tokio::test(start_paused = true)]
async fn a_replacement_that_runs_is_named_by_the_status() {
    let host = Arc::new(Fake::default());
    let environment = Environment::new(EPOCH.to_owned());
    let application = Arc::new(running_within(&host, None, held(&environment), 60_000).await);
    host.alive.store(false, Ordering::SeqCst);
    let asked = replacing(&environment, 1, 30_000);
    let runs = {
        let application = Arc::clone(&application);
        tokio::spawn(async move { application.restart("a", &asked).await })
    };
    tokio::time::sleep(Duration::from_secs(1)).await;
    let status = application.status();
    assert_eq!(status.operation_id.as_deref(), Some("a"));
    assert_eq!(status.phase, ApplicationPhase::Starting);
    host.alive.store(true, Ordering::SeqCst);
    assert_eq!(runs.await.unwrap().unwrap().phase, ApplicationPhase::Ready);
    let launches = host.launches.load(Ordering::SeqCst);
    // The same one asked again, with another wait: its outcome, and nothing is started.
    let again = replacing(&environment, 1, 5_000);
    let again = application.restart("a", &again).await.unwrap();
    assert_eq!(again.phase, ApplicationPhase::Ready);
    assert_eq!(host.launches.load(Ordering::SeqCst), launches);
}

#[tokio::test(start_paused = true)]
async fn what_a_hook_closed_starts_again_only_when_the_hold_is_over() {
    let host = Arc::new(Fake::default());
    let environment = Environment::new(EPOCH.to_owned());
    let application = running(&host, Some(RestartPolicy::Always), held(&environment)).await;
    let gate = Arc::new(Held {
        holds: agentrun_agent_core::HoldCount::default(),
        restores: watch::channel(0).0,
    });
    application.attach_checks(Arc::clone(&gate) as Arc<dyn CheckGate>);
    gate.holds.begin();
    // The hook closes it.
    let signal = Arc::clone(&application.state.lock().running.as_ref().unwrap().signal);
    signal(false);
    tokio::time::sleep(RESTART_FIRST * 6).await;
    assert!(host.alive().is_empty());
    let report = application.supervised().unwrap();
    assert!(!report.running);
    assert_eq!(report.restarts, 0);
    gate.holds.end();
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(host.alive().len(), 1);
    assert_eq!(application.supervised().unwrap().restarts, 1);
}

#[tokio::test(start_paused = true)]
async fn the_metrics_tell_what_the_supervision_did() {
    let host = Arc::new(Fake::default());
    let environment = Environment::new(EPOCH.to_owned());
    let application = Application::new(Arc::clone(&host), held(&environment));
    assert_eq!(application.supervised(), None, "nothing is declared");
    *host.ends.lock() = Some((137, "killed".to_owned()));
    host.for_memory.store(true, Ordering::SeqCst);
    let request = declared(Some(RestartPolicy::OnFailure));
    application.start(request).await.unwrap();
    tokio::time::sleep(RESTART_FIRST * 4).await;
    let report = application.supervised().unwrap();
    assert_eq!(report.name, APPLICATION_NAME);
    assert_eq!(report.restarts, 2, "{report:?}");
    let end = report.last_end.unwrap();
    assert!(end.oom_killed && !end.liveness);
    assert_eq!(end.exit_code, 137);
}
