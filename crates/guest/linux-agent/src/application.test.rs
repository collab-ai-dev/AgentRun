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
    launches: std::sync::atomic::AtomicU64,
}

impl AppHost for Fake {
    fn launch(
        &self,
        _command: ExecRequest,
        _env: BTreeMap<String, String>,
    ) -> BoxFuture<Result<Launched, AgentError>> {
        let id = self
            .launches
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            + 1;
        let (ended, exit) = watch::channel(None);
        let signals = Arc::clone(&self.signals);
        Box::pin(async move {
            Ok(Launched {
                id,
                signal: Box::new(move |kill| {
                    signals.lock().push(kill);
                    let _ = ended.send(Some(if kill { 137 } else { 143 }));
                }),
                exit,
            })
        })
    }

    fn check(
        &self,
        probe: ApplicationProbe,
        _env: BTreeMap<String, String>,
        _timeout: Duration,
    ) -> BoxFuture<bool> {
        assert!(matches!(probe, ApplicationProbe::Tcp(_)));
        self.checks
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let alive = self.alive.load(std::sync::atomic::Ordering::SeqCst);
        Box::pin(async move { alive })
    }
}

/// A gate held or not, and a restore count.
struct Held {
    held: std::sync::atomic::AtomicBool,
    restores: watch::Sender<u64>,
}

impl CheckGate for Held {
    fn held(&self) -> bool {
        self.held.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn restores(&self) -> watch::Receiver<u64> {
        self.restores.subscribe()
    }
}

fn declared(restart: Option<RestartPolicy>) -> StartApplicationRequest {
    use agentrun_guest_wire::operations::{ApplicationReadiness, Supervision, TcpLivenessProbe};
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
            oom_score_adj: None,
        },
        readiness: ApplicationReadiness {
            probe: ApplicationProbe::Tcp(TcpLivenessProbe { port: 8080 }),
            period_ms: 10,
            timeout_ms: 10,
        },
        stop: None,
    }
}

async fn settle() {
    tokio::time::sleep(Duration::from_millis(150)).await;
}

#[tokio::test]
async fn a_live_application_keeps_running_and_a_dead_one_ends_after_its_failures() {
    let host = Arc::new(Fake::default());
    host.alive.store(true, std::sync::atomic::Ordering::SeqCst);
    let application = Application::new(Arc::clone(&host));
    let environment = Environment::new(EPOCH.to_owned());
    let started = application
        .start(declared(None), &environment)
        .await
        .unwrap();
    assert_eq!(started.phase, ApplicationPhase::Running);
    settle().await;
    assert!(host.checks.load(std::sync::atomic::Ordering::SeqCst) >= 3);
    assert!(host.signals.lock().is_empty());
    assert_eq!(
        application.status(&environment).phase,
        ApplicationPhase::Running
    );
    // Dead: three failures in a row end it with SIGTERM; no restart is declared.
    host.alive.store(false, std::sync::atomic::Ordering::SeqCst);
    settle().await;
    assert_eq!(*host.signals.lock(), vec![false]);
    let status = application.status(&environment);
    assert_eq!(status.phase, ApplicationPhase::Failed);
    assert!(status.failure.unwrap().contains("liveness"));
    assert_eq!(status.execution_id, None);
}

#[tokio::test]
async fn no_check_runs_while_the_checks_are_held() {
    let host = Arc::new(Fake::default());
    let application = Application::new(Arc::clone(&host));
    let gate = Arc::new(Held {
        held: std::sync::atomic::AtomicBool::new(true),
        restores: watch::channel(0).0,
    });
    application.attach_checks(Arc::clone(&gate) as Arc<dyn CheckGate>);
    let environment = Environment::new(EPOCH.to_owned());
    application
        .start(declared(Some(RestartPolicy::OnFailure)), &environment)
        .await
        .unwrap();
    settle().await;
    assert_eq!(host.checks.load(std::sync::atomic::Ordering::SeqCst), 0);
    assert_eq!(
        application.status(&environment).phase,
        ApplicationPhase::Running
    );
    // Released: the dead application ends, and its restart policy counts the end a failure.
    gate.held.store(false, std::sync::atomic::Ordering::SeqCst);
    settle().await;
    assert_eq!(*host.signals.lock(), vec![false]);
    assert_eq!(
        application.status(&environment).phase,
        ApplicationPhase::Running
    );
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
