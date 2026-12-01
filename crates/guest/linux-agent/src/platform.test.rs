use std::collections::HashSet;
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
        births: Births::start().unwrap(),
        launcher: Launcher {
            passwd_path: dir.join("passwd").to_str().unwrap().to_string(),
            group_path: dir.join("group").to_str().unwrap().to_string(),
            children: Arc::new(Mutex::new(HashSet::new())),
            privileged: false,
            reaped: Arc::new(tokio::sync::Notify::new()),
        },
        seed: SeedTaker {
            machine_id_file: dir.join("machine-id"),
            reclaim_hold: Arc::new(AtomicBool::new(true)),
            sets_clock: false,
            reclaim_min_age_ms: Mutex::new(None),
        },
        guard: Arc::new(GuardShared::default()),
        oom: Arc::new(OomRecord::default()),
        metadata: Arc::new(Metadata::default()),
        started: Instant::now(),
    }
}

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
        self.send(&HostFrame::Hello(Hello {
            wire: GuestWireVersion::CURRENT,
            restore,
            reclaim_min_age_ms: None,
        }))
        .await;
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
    match host.control().await {
        GuestFrame::Error(error) => {
            assert_eq!(error.request_id, Some(id));
            assert_eq!(
                error.error.code,
                agentrun_guest_wire::AgentErrorCode::Unsupported
            );
        }
        other => panic!("{other:?}"),
    }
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
