use std::sync::atomic::AtomicBool;
use std::time::Duration;

use agentrun_agent_core::Agent;
use agentrun_agent_state::AgentBounds;
use agentrun_guest_wire::agent::v1::{GuestEnvelope, HostEnvelope, guest_envelope, host_envelope};
use agentrun_guest_wire::operations::{GuestFrame, HostFrame, MemoryMetricScope, RootfsTransport};
use agentrun_guest_wire::{GuestWireVersion, Hello, RestoreSeed, encode_control};
use prost::Message;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};

use super::*;
use crate::spawn::Launcher;

fn guest(dir: &std::path::Path) -> LinuxGuest {
    std::fs::write(dir.join("passwd"), "root:x:0:0:root:/root:/bin/sh\n").unwrap();
    std::fs::write(dir.join("group"), "root:x:0:\n").unwrap();
    let births = Births::start().unwrap();
    let launcher = Launcher {
        users: Arc::new(crate::users::UserFiles::at(
            dir.join("passwd"),
            dir.join("group"),
        )),
        privileged: false,
        oom: Arc::default(),
        trees: None,
        bubblewrap: std::path::PathBuf::new(),
        workspaces: None,
    };
    let environment = Arc::new(crate::application::HeldEnvironment::new(
        crate::application::Environment::new(EPOCH.to_owned()),
        dir.join("environment.env"),
    ));
    let held = Arc::clone(&environment);
    let application = Arc::new(crate::application::Application::new(
        Arc::new(crate::application::LinuxAppHost {
            births: births.clone(),
            launcher: launcher.clone(),
            sentry: None,
        }),
        Arc::new(move || held.get()),
    ));
    LinuxGuest {
        rootfs: RootfsState {
            transport: RootfsTransport::Block,
            device: "vda".to_string(),
            source: "/dev/vda".to_string(),
            filesystem: "ext4".to_string(),
            read_only: false,
            dax: false,
            lower: None,
        },
        vm_generation_device: vm_generation_device("/no/such/driver"),
        agent_start_uptime_us: 10,
        ready_uptime_us: AtomicU64::new(20),
        births: births.clone(),
        launcher,
        reclaim: crate::reclaim::Reclaim::new(
            Arc::new(crate::reclaim::KernelReclaim),
            crate::reclaim::ReclaimPaths::of_guest(),
            Arc::new(crate::reclaim::ReclaimHold::default()),
        ),
        free_lists: Arc::new(crate::free_lists::FreeLists::new(
            Arc::new(crate::reclaim::KernelReclaim),
            crate::free_lists::FreeListPaths::of_guest(),
            4096,
        )),
        idle_caches: Arc::new(crate::idle_caches::IdleCaches::new(
            Arc::new(crate::reclaim::KernelReclaim),
            Arc::new(crate::idle_caches::KernelClock),
            crate::idle_caches::IdlePaths::of(&dir.join("user")),
        )),
        seed: SeedTaker {
            machine_id_file: dir.join("machine-id"),
            reclaim_hold: Arc::new(AtomicBool::new(true)),
            sets_clock: false,
            reclaim_min_age_ms: std::sync::Arc::new(Mutex::new(None)),
            freezer: Arc::new(crate::freeze::Freezer::of_system()),
            hold: Arc::new(crate::hold::WorkloadHold::new(
                Arc::new(crate::hold::KernelHold::of_guest(
                    crate::within::Places::root(),
                )),
                births.clone(),
            )),
        },
        diagnostics: crate::diagnostics::Recorder::new(
            crate::diagnostics::DiagnosticsPaths {
                proc: dir.join("proc"),
                cpu_online: dir.join("online"),
                workload: None,
                root: dir.to_path_buf(),
                sentry_index: dir.join("index"),
            },
            Arc::new(GuardShared::default()),
            Arc::new(OomRecord::default()),
        ),
        guard: Arc::new(GuardShared::default()),
        oom: Arc::new(OomRecord::default()),
        metadata: Arc::new(Metadata::default()),
        started: Instant::now(),
        environment,
        application,
        places: crate::within::Places::root(),
        storage: crate::storage::Storage::new(crate::within::Places::root(), None),
        resize: crate::memory::Resize {
            meminfo: dir.join("meminfo"),
            iomem: dir.join("iomem"),
            workload: None,
            shm: None,
            damon: dir.join("damon"),
            reclaim: Arc::default(),
            sentry: false,
        },
        sentry: None,
        workspaces: None,
    }
}

const EPOCH: &str = "0123456789abcdef0123456789abcdef";

struct Host {
    stream: DuplexStream,
    next: u64,
}

impl Host {
    fn connect(agent: &Agent<LinuxGuest>) -> Host {
        let (host, guest) = tokio::io::duplex(1 << 20);
        let slot = agent.admit_connection().unwrap();
        let agent = agent.clone();
        tokio::spawn(async move { agent.serve(guest, slot, 1).await });
        Host {
            stream: host,
            next: 1,
        }
    }

    async fn send(&mut self, frame: &HostFrame) {
        let bytes = encode_control(frame).unwrap();
        self.stream.write_all(&bytes).await.unwrap();
    }

    async fn next(&mut self) -> guest_envelope::Payload {
        tokio::time::timeout(Duration::from_secs(10), async {
            let mut header = [0u8; 4];
            self.stream.read_exact(&mut header).await.unwrap();
            let mut payload = vec![0u8; u32::from_be_bytes(header) as usize];
            self.stream.read_exact(&mut payload).await.unwrap();
            GuestEnvelope::decode(&payload[..])
                .unwrap()
                .payload
                .unwrap()
        })
        .await
        .unwrap()
    }

    async fn control(&mut self) -> GuestFrame {
        match self.next().await {
            guest_envelope::Payload::ControlJson(json) => serde_json::from_slice(&json).unwrap(),
            other => panic!("{other:?}"),
        }
    }

    async fn hello(&mut self, restore: Option<RestoreSeed>) -> GuestFrame {
        self.say(Hello {
            wire: GuestWireVersion::CURRENT,
            restore,
            reclaim_min_age_ms: None,
            trim_free_lists_secs: None,
            idle_reclaim: None,
        })
        .await
    }

    /// Says `hello`: what the agent answers after its version.
    async fn say(&mut self, hello: Hello) -> GuestFrame {
        self.send(&HostFrame::Hello(hello)).await;
        assert!(matches!(self.control().await, GuestFrame::HelloAck(_)));
        self.control().await
    }

    /// Sends a request as JSON, whether or not the schema holds it.
    async fn request(&mut self, operation: &str, payload: Option<Value>) -> u64 {
        let request_id = self.next;
        self.next += 1;
        let mut request = json!({"operation": operation});
        if let Some(payload) = payload {
            request["payload"] = payload;
        }
        let frame = json!({
            "op": "request",
            "request_id": request_id,
            "idempotency_key": format!("key-{request_id}"),
            "request": request,
        });
        let envelope = HostEnvelope {
            payload: Some(host_envelope::Payload::ControlJson(
                serde_json::to_vec(&frame).unwrap(),
            )),
        };
        let mut bytes = (envelope.encoded_len() as u32).to_be_bytes().to_vec();
        envelope.encode(&mut bytes).unwrap();
        self.stream.write_all(&bytes).await.unwrap();
        request_id
    }

    async fn answer(&mut self, request_id: u64) -> AgentResponse {
        match self.control().await {
            GuestFrame::Response(response) => {
                assert_eq!(response.request_id, request_id);
                response.response
            }
            other => panic!("{other:?}"),
        }
    }
}

#[tokio::test]
async fn an_exec_of_sh_answers_ok() {
    let dir = tempfile::tempdir().unwrap();
    let agent = Agent::new(Arc::new(guest(dir.path())), AgentBounds::DEFAULT);
    let mut host = Host::connect(&agent);
    match host.hello(None).await {
        GuestFrame::Ready(ready) => {
            assert_eq!(ready.boot.agent_start_uptime_us, 10);
            assert_eq!(ready.boot.ready_uptime_us, 20);
            assert_eq!(ready.vm_generation_device, Some(false));
        }
        other => panic!("{other:?}"),
    }
    let id = host
        .request(
            "execute",
            Some(json!({"argv": ["/bin/sh", "-c", "echo ok"]})),
        )
        .await;
    let AgentResponse::ExecAccepted(accepted) = host.answer(id).await else {
        panic!("not accepted");
    };
    assert!(accepted.started);
    let mut stdout = Vec::new();
    loop {
        match host.next().await {
            guest_envelope::Payload::ExecutionOutput(output) => {
                assert_eq!(output.stream, 1);
                stdout.extend_from_slice(&output.data);
            }
            guest_envelope::Payload::ControlJson(json) => {
                match serde_json::from_slice::<GuestFrame>(&json).unwrap() {
                    GuestFrame::Exit(exit) => {
                        assert_eq!(exit.result.exit_code, 0);
                        break;
                    }
                    other => panic!("{other:?}"),
                }
            }
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(stdout, b"ok\n");
}

/// Every connection after the start's says a hello that names no interval.
#[tokio::test]
async fn a_hello_sets_how_often_the_free_lists_are_looked_at_and_an_absent_one_keeps_it() {
    let dir = tempfile::tempdir().unwrap();
    let platform = Arc::new(guest(dir.path()));
    let agent = Agent::new(Arc::clone(&platform), AgentBounds::DEFAULT);
    let secs = |secs| Some(std::time::Duration::from_secs(secs));
    assert_eq!(platform.free_lists.every(), secs(10));
    for (said, then) in [
        (Some(0), None),
        (None, None),
        (Some(60), secs(60)),
        (None, secs(60)),
    ] {
        let mut host = Host::connect(&agent);
        let answer = host.say(Hello::fresh().resting(said, None)).await;
        assert!(matches!(answer, GuestFrame::Ready(_)), "{answer:?}");
        assert_eq!(platform.free_lists.every(), then, "{said:?}");
    }
}

/// The guest's kernel has the file that a reclaim writes, or the ask is refused.
#[tokio::test]
async fn a_guest_whose_kernel_reclaims_from_no_cgroup_refuses_the_ask() {
    let dir = tempfile::tempdir().unwrap();
    let agent = Agent::new(Arc::new(guest(dir.path())), AgentBounds::DEFAULT);
    let ask = IdleReclaim {
        after_secs: 60,
        ..IdleReclaim::OFF
    };
    let refused = Host::connect(&agent)
        .say(Hello::fresh().resting(None, Some(ask)))
        .await;
    assert!(
        matches!(&refused, GuestFrame::Error(error)
            if error.error.code == agentrun_guest_wire::AgentErrorCode::Unsupported),
        "{refused:?}"
    );
    std::fs::create_dir(dir.path().join("user")).unwrap();
    std::fs::write(dir.path().join("user/memory.reclaim"), "").unwrap();
    for said in [ask, IdleReclaim::OFF] {
        let answer = Host::connect(&agent)
            .say(Hello::fresh().resting(None, Some(said)))
            .await;
        assert!(matches!(answer, GuestFrame::Ready(_)), "{answer:?}");
    }
}

#[tokio::test]
async fn the_guests_own_operations() {
    let dir = tempfile::tempdir().unwrap();
    let platform = Arc::new(guest(dir.path()));
    let agent = Agent::new(Arc::clone(&platform), AgentBounds::DEFAULT);
    let mut host = Host::connect(&agent);
    host.hello(None).await;
    let id = host
        .request("set_memory_guard", Some(json!({"early_kill": false})))
        .await;
    assert_eq!(host.answer(id).await, AgentResponse::MemoryGuardSet);
    assert!(!platform.guard.early_kill.load(Ordering::Acquire));
    let id = host.request("set_memory_guard", Some(json!({}))).await;
    assert!(matches!(
        host.control().await,
        GuestFrame::Error(error) if error.request_id == Some(id)
    ));
    let id = host.request("get_metrics", None).await;
    let AgentResponse::Metrics(metrics) = host.answer(id).await else {
        panic!("no metrics");
    };
    assert_eq!(
        metrics.memory_scope,
        MemoryMetricScope::GuestVisibleNotHostResident
    );
    let id = host
        .request(
            "serve_metadata",
            Some(json!({"document": "{\"envID\":\"e\"}"})),
        )
        .await;
    assert_eq!(host.answer(id).await, AgentResponse::MetadataServed);
    let port = platform
        .metadata
        .server
        .lock()
        .await
        .as_ref()
        .unwrap()
        .port();
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .unwrap();
    stream.write_all(b"GET / HTTP/1.1\r\n\r\n").await.unwrap();
    let mut reply = String::new();
    stream.read_to_string(&mut reply).await.unwrap();
    assert!(reply.ends_with("{\"envID\":\"e\"}"), "{reply}");
    let id = host.request("get_application", None).await;
    let AgentResponse::Application(application) = host.answer(id).await else {
        panic!("no application");
    };
    assert_eq!(
        application.phase,
        agentrun_guest_wire::operations::ApplicationPhase::Absent
    );
}

#[tokio::test]
async fn the_environment_is_published_then_answered_and_the_application_launched() {
    use agentrun_guest_wire::operations::ApplicationPhase;
    let dir = tempfile::tempdir().unwrap();
    let platform = Arc::new(guest(dir.path()));
    let agent = Agent::new(Arc::clone(&platform), AgentBounds::DEFAULT);
    let mut host = Host::connect(&agent);
    host.hello(None).await;
    let id = host
        .request(
            "set_environment",
            Some(json!({"env": {"GREETING": "hi"}, "mode": "replace", "epoch": EPOCH})),
        )
        .await;
    let AgentResponse::EnvironmentSet(set) = host.answer(id).await else {
        panic!("no environment");
    };
    assert_eq!(set.revision, 1);
    let file = std::fs::read_to_string(dir.path().join("environment.env")).unwrap();
    assert!(file.contains("# revision=1"), "{file}");
    assert!(file.contains("GREETING=\"hi\""), "{file}");
    // Another run's epoch, and a reserved name, are refused.
    for payload in [
        json!({"env": {}, "mode": "replace", "epoch": "ffffffffffffffffffffffffffffffff"}),
        json!({"env": {"AGENTRUN_INTERNAL_X": "1"}, "mode": "merge"}),
    ] {
        let id = host.request("set_environment", Some(payload)).await;
        assert!(matches!(
            host.control().await,
            GuestFrame::Error(error) if error.request_id == Some(id)
        ));
    }
    // The application launches with the environment; the node owns its readiness.
    let marker = dir.path().join("launched");
    let start = json!({
        "command": {"argv": ["/bin/sh", "-c", format!("echo $GREETING > {}; sleep 30", marker.display())]},
        "readiness": {"probe": {"kind": "exec", "argv": ["/bin/sh", "-c", "true"]}, "period_ms": 100, "timeout_ms": 2000},
    });
    let id = host.request("start_application", Some(start.clone())).await;
    let AgentResponse::Application(started) = host.answer(id).await else {
        panic!("no application");
    };
    assert_eq!(started.phase, ApplicationPhase::Running);
    assert_eq!(started.generation, 1);
    assert_eq!(started.environment_revision, 1);
    let id = host.request("start_application", Some(start)).await;
    let AgentResponse::Application(again) = host.answer(id).await else {
        panic!("no application");
    };
    assert_eq!(
        again.execution_id, started.execution_id,
        "the same declaration"
    );
    for _ in 0..100 {
        if std::fs::read_to_string(&marker).is_ok_and(|text| text == "hi\n") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "hi\n");
    // A replacement under the current environment waits for the readiness check.
    let id = host
        .request(
            "restart_application",
            Some(json!({"expected_epoch": EPOCH, "expected_revision": 1, "expected_generation": 1, "wait_ms": 20000})),
        )
        .await;
    let AgentResponse::Application(replaced) = host.answer(id).await else {
        panic!("no application");
    };
    assert_eq!(replaced.phase, ApplicationPhase::Ready, "{replaced:?}");
    assert_eq!(replaced.generation, 2);
    assert_ne!(replaced.execution_id, started.execution_id);
    // An older generation asks no replacement.
    let id = host
        .request(
            "restart_application",
            Some(json!({"expected_epoch": EPOCH, "expected_revision": 1, "expected_generation": 1, "wait_ms": 1000})),
        )
        .await;
    assert!(matches!(
        host.control().await,
        GuestFrame::Error(error) if error.request_id == Some(id)
    ));
}

#[tokio::test]
async fn a_restore_seed_writes_the_machine_id_and_releases_the_reclaim_hold() {
    let dir = tempfile::tempdir().unwrap();
    let platform = Arc::new(guest(dir.path()));
    let agent = Agent::new(Arc::clone(&platform), AgentBounds::DEFAULT);
    let mut host = Host::connect(&agent);
    let machine = "4f2c0a9e8b7d4c3a9f1e2d3c4b5a6978";
    match host
        .hello(Some(RestoreSeed {
            machine_id: machine.to_string(),
            wall_clock_unix_nanos: 1,
        }))
        .await
    {
        GuestFrame::Ready(ready) => assert_eq!(ready.restored.as_deref(), Some(machine)),
        other => panic!("{other:?}"),
    }
    assert_eq!(
        std::fs::read_to_string(dir.path().join("machine-id")).unwrap(),
        format!("{machine}\n")
    );
    assert!(!platform.seed.reclaim_hold.load(Ordering::Acquire));
}

#[tokio::test]
async fn a_hook_runs_as_a_process_of_the_guest_with_the_sandbox_environment() {
    let dir = tempfile::tempdir().unwrap();
    let platform = Arc::new(guest(dir.path()));
    let request = json!({"env": {"FROM_SANDBOX": "s"}, "mode": "replace"});
    platform
        .environment
        .set(&serde_json::from_value(request).unwrap())
        .unwrap();
    // Every process takes it, under what its request names.
    assert_eq!(
        platform.sandbox_environment(),
        [("FROM_SANDBOX".to_string(), "s".to_string())]
    );
    let agent = Agent::new(Arc::clone(&platform), AgentBounds::DEFAULT);
    let mut host = Host::connect(&agent);
    host.hello(None).await;
    let script = "test \"$FROM_SANDBOX$OWN$AGENTRUN_HOOK$AGENTRUN_HOOK_REASON\" = \
                  sobefore_checkpointcheckpoint || exit 9; echo failing >&2; exit 2";
    let id = host
        .request(
            "set_hooks",
            Some(json!({
                "env": {"OWN": "o"},
                "before_checkpoint": {
                    "action": {"kind": "exec", "argv": ["/bin/sh", "-c", script]},
                    "mode": "sync",
                    "on_failure": "abort",
                    "timeout_ms": 10_000,
                },
            })),
        )
        .await;
    assert_eq!(host.answer(id).await, AgentResponse::HooksSet);
    let id = host
        .request(
            "run_hook",
            Some(json!({"point": "before_checkpoint", "reason": "checkpoint", "wait_ms": 10_000})),
        )
        .await;
    let AgentResponse::HookRan(ran) = host.answer(id).await else {
        panic!("no hook ran");
    };
    assert_eq!(ran.exit_code, Some(2), "{ran:?}");
    assert_eq!(ran.stderr_tail.as_deref(), Some("failing\n"));
    // Neither a freeze nor a hold of the workload holds the supervised checks.
    assert!(!platform.check_holds().held);
}

#[tokio::test]
async fn the_diagnostics_requests_reach_the_recorder() {
    let dir = tempfile::tempdir().unwrap();
    let platform = Arc::new(guest(dir.path()));
    let agent = Agent::new(Arc::clone(&platform), AgentBounds::DEFAULT);
    let mut host = Host::connect(&agent);
    host.hello(None).await;
    let asked = json!({
        "lease_ms": 60_000, "period_ms": 1000, "top_n": 4, "watermark_percent": 0, "sentry": true,
    });
    let id = host.request("get_diagnostics", Some(asked.clone())).await;
    let AgentResponse::Diagnostics(first) = host.answer(id).await else {
        panic!("no diagnostics");
    };
    assert!(first.samples.is_empty());
    assert_eq!(first.sentries, Some(Vec::new()));
    let mut too_often = asked.clone();
    too_often["period_ms"] = json!(10);
    let id = host.request("get_diagnostics", Some(too_often)).await;
    assert!(matches!(
        host.control().await,
        GuestFrame::Error(error) if error.request_id == Some(id)
    ));
    let id = host
        .request("get_sentry_dumps", Some(json!({"containers": ["web"]})))
        .await;
    let AgentResponse::SentryDumps(dumps) = host.answer(id).await else {
        panic!("no dumps");
    };
    assert!(dumps.sentries.is_empty());
    platform.diagnostics.forget();
}

#[test]
fn the_build_names_the_agent() {
    assert!(BUILD.starts_with("agentrun-agent "));
    let dir = tempfile::tempdir().unwrap();
    // A driver directory with only its own files binds no device.
    std::fs::write(dir.path().join("module"), b"").unwrap();
    std::fs::write(dir.path().join("uevent"), b"").unwrap();
    assert!(!vm_generation_device(dir.path().to_str().unwrap()));
    std::os::unix::fs::symlink("/", dir.path().join("VMGENID:00")).unwrap();
    assert!(vm_generation_device(dir.path().to_str().unwrap()));
    assert!(format!("{:?}", guest(dir.path())).contains("LinuxGuest"));
    assert!(uptime_us(Instant::now()) < u64::MAX);
    assert_eq!(token().len(), 32);
}

/// The list of wire scenarios that every guest agent keeps, over this platform's processes and
/// files.
#[tokio::test(flavor = "multi_thread")]
async fn the_agent_keeps_the_wire_scenarios() {
    use agentrun_wire_scenarios::{Commands, Retention, Stream, System, run};

    let dir = tempfile::tempdir().unwrap();
    let agent = Agent::new(Arc::new(guest(dir.path())), AgentBounds::DEFAULT);
    let system = System {
        commands: Commands::Unix,
        directory: dir.path().to_str().unwrap().to_string(),
    };
    let retention = Retention {
        executions: AgentBounds::DEFAULT.exited_kept,
        uploads: AgentBounds::DEFAULT.completed_uploads,
    };
    let runtime = tokio::runtime::Handle::current();
    let kept = tokio::task::spawn_blocking(move || {
        let mut open = || {
            let (host, guest) = std::os::unix::net::UnixStream::pair()?;
            host.set_read_timeout(Some(Duration::from_secs(20)))?;
            guest.set_nonblocking(true)?;
            let slot = agent.admit_connection().unwrap();
            let agent = agent.clone();
            runtime.spawn(async move {
                let guest = tokio::net::UnixStream::from_std(guest).unwrap();
                agent.serve(guest, slot, 1).await;
            });
            Ok(Box::new(host) as Box<dyn Stream>)
        };
        run(&mut open, &system, retention)
    });
    kept.await.unwrap().unwrap();
}

#[tokio::test]
async fn a_metadata_redirect_that_does_not_attach_is_tried_again_beside_one_server() {
    let metadata = Metadata {
        cgroup: Some("/sys/fs/cgroup".to_owned()),
        ..Metadata::default()
    };
    let ports = Mutex::new(Vec::new());
    let attach = |_: &str, port| {
        let mut ports = ports.lock();
        ports.push(port);
        if ports.len() < 4 {
            return Err(std::io::ErrorKind::PermissionDenied.into());
        }
        let program = || Ok::<_, std::io::Error>(std::fs::File::open("/dev/null")?.into());
        Ok([program()?, program()?])
    };
    for turn in 1..=5 {
        let served = metadata
            .serve_with(format!("document {turn}"), attach)
            .await;
        assert_eq!(served.is_ok(), turn >= 4, "{turn}");
    }
    let ports = ports.lock();
    assert_eq!(ports.len(), 4, "an attached redirect is left alone");
    assert!(ports.iter().all(|port| *port == ports[0]), "{ports:?}");
}
