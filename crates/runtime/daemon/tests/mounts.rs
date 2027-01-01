//! The control process's mount plane on the simulated backend, through its control listener: a
//! node-local create that declares a scratch disk is admitted, its rows and delta are the node
//! store's and the data directory's, and its kill tears them down; a restart reconciles what a
//! crash left in the mount ledger before the node serves.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_daemon::control::ControlProcess;
use agentrun_daemon::mounts::SCRATCH_DELTAS_DIR;
use agentrun_daemon::systemd::Manager;
use agentrun_identity::{OperationId, SandboxId, SemanticDigest, TenantId, Uuid};
use agentrun_mounts::declaration::ScratchFs;
use agentrun_mounts::scratch::{SCRATCH_BASES_DIR, ScratchShape};
use agentrun_mounts::{AttachmentPhase, AttachmentRecord, SessionIdentity, SessionRecord};
use agentrun_node::Phase;
use agentrun_node::subsystems::{LocalAssembly, LocalSettings, TemplateRecord};
use agentrun_node_config::{DevProfile, NodeConfiguration};
use agentrun_node_store::{BodyCodec, MountSessionRow, WriterUse};
use agentrun_vmm_ir::test_support::linux_spec;
use agentrun_vmm_simulated::SimBackend;
use serde_json::{Value, json};

const TEMPLATE: &str = "t0a1b2c3/base:1";
const TOKEN: &str = "control-token";

fn tenant() -> TenantId {
    TenantId::from_value(1_234_567).unwrap()
}

/// The development profile over `root`, its control calls under a token, with the test template
/// held by its assembly.
fn configuration(root: &Path) -> NodeConfiguration {
    let mut configuration = DevProfile {
        root: root.to_path_buf(),
        listen: "127.0.0.1:0".parse().unwrap(),
    }
    .configuration();
    let token = root.join("control.token");
    std::fs::write(&token, TOKEN).unwrap();
    std::fs::set_permissions(&token, std::fs::Permissions::from_mode(0o600)).unwrap();
    configuration.auth.control_token_file = Some(token);
    let system = &configuration.node.system_dir;
    std::fs::create_dir_all(system).unwrap();
    let assembly = LocalAssembly::open(LocalSettings::new(
        system,
        system.join("templates"),
        agentrun_vmm_simulated::MEMORY_FILE,
    ))
    .unwrap();
    assembly
        .install_template(TemplateRecord {
            reference: TEMPLATE.to_owned(),
            identity: Some(json!({ "root": "sha256:test" })),
            spec: linux_spec(&root.display().to_string()).unwrap(),
            disk_mib: 1_024,
            disk_base: None,
            kernel: None,
            boot_args: "console=off".to_owned(),
            before_checkpoint: false,
            after_restore: false,
            agent_wire: 1,
            network_adapter_profile_version: 1,
            chains: None,
        })
        .unwrap();
    configuration
}

/// Starts the control process and waits until it serves.
async fn serve(configuration: NodeConfiguration) -> ControlProcess<SimBackend> {
    // A standalone node signs tickets with the seed its node file names.
    agentrun_daemon::control::mint_dev_ticket_key(&configuration).unwrap();
    let mut process = ControlProcess::<SimBackend>::start(configuration, Arc::new(Manager::none()))
        .await
        .unwrap();
    process.recovered().await;
    let until = Instant::now() + Duration::from_secs(20);
    while process.engine().phase() != Phase::Serving && Instant::now() < until {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(process.engine().phase(), Phase::Serving);
    process
}

/// One exchange with the control listener: the status and the JSON answer.
fn call(addr: SocketAddr, method: &str, path: &str, body: Option<&Value>) -> (u16, Value) {
    let mut stream = TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(60)))
        .unwrap();
    let body = body.map(Value::to_string).unwrap_or_default();
    write!(
        stream,
        "{method} {path} HTTP/1.1\r\nHost: node\r\nAuthorization: Bearer {TOKEN}\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut answer = String::new();
    let _ = stream.read_to_string(&mut answer);
    let status = answer
        .split_ascii_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .unwrap_or(0);
    let payload = answer
        .split_once("\r\n\r\n")
        .map_or("", |(_, payload)| payload);
    (
        status,
        serde_json::from_str(payload).unwrap_or(Value::String(payload.to_owned())),
    )
}

async fn exchange(
    addr: SocketAddr,
    method: &'static str,
    path: String,
    body: Option<Value>,
) -> (u16, Value) {
    tokio::task::spawn_blocking(move || call(addr, method, &path, body.as_ref()))
        .await
        .unwrap()
}

/// A node-local create of the test template whose workload declares `mounts`.
fn create_body(process: &ControlProcess<SimBackend>, mounts: Value) -> Value {
    json!({
        "request_id": Uuid::now_v7(),
        "expected_instance": {
            "node_id": "node1",
            "instance_uid": process.engine().identity().instance().uuid(),
        },
        "resources": {"vcpus": 1, "mem_mib": 512, "disk_mib": 1024},
        "workload": {
            "tenant_id": tenant().as_str(),
            "start": {"kind": "boot_configured", "template_ref": TEMPLATE, "mounts": mounts},
            "budget_ms": 20_000,
            "effective_lifecycle": {"ttl_secs": 600, "on_expiry": "kill", "auto_resume": true},
            "network": {
                "egress_mode": "native",
                "required_capabilities": [],
                "adapter_profile_version": 1,
                "inspection": "packet",
                "policy": {"mandatory_epoch": 0, "restrictions": []}
            },
            "labels": {},
            "class": "latency_sensitive",
            "limits": {"disk": null, "egress": null},
            "remote_memory": ["device"],
            "rootfs": ["assembled"],
            "archive_target": "none"
        }
    })
}

/// A scratch disk of 1 GiB at `/<name>`.
fn scratch_disk(name: &str) -> Value {
    json!({
        "name": name,
        "guest_path": format!("/{name}"),
        "source": {"kind": "ephemeral", "size_bytes": 1u64 << 30, "fs": "ext4"},
        "snapshot_policy": "excluded"
    })
}

/// Creates a sandbox whose workload declares `mounts`; answers it.
async fn create(process: &ControlProcess<SimBackend>, mounts: Value) -> SandboxId {
    let (status, answer) = exchange(
        process.control_addr(),
        "POST",
        "/internal/v1/sandboxes".to_owned(),
        Some(create_body(process, mounts)),
    )
    .await;
    assert_eq!(status, 201, "{answer:#}");
    assert_eq!(answer["sandbox"]["state"], "running", "{answer:#}");
    SandboxId::parse(answer["sandbox"]["sandbox_id"].as_str().unwrap()).unwrap()
}

fn attachments(process: &ControlProcess<SimBackend>, sandbox: &SandboxId) -> Vec<AttachmentRecord> {
    process
        .engine()
        .store()
        .node()
        .read(|view| view.mount_attachments_of(sandbox))
        .unwrap()
        .iter()
        .map(|row| row.body.decode("mount_attachments").unwrap())
        .collect()
}

fn sessions(process: &ControlProcess<SimBackend>) -> Vec<SessionRecord> {
    process
        .engine()
        .store()
        .node()
        .read(|view| view.mount_sessions())
        .unwrap()
        .iter()
        .map(|row| row.body.decode("mount_sessions").unwrap())
        .collect()
}

fn mutation() -> Value {
    let operation = Uuid::now_v7();
    json!({
        "mutation": {
            "request_id": Uuid::now_v7(),
            "operation_id": operation,
            "operation_digest": SemanticDigest::of_bytes(operation.as_bytes()).to_string(),
            "tenant_id": tenant().to_string(),
        },
        "run": null
    })
}

fn delta(root: &Path, sandbox: &SandboxId, mount: &str) -> PathBuf {
    root.join("system")
        .join(SCRATCH_DELTAS_DIR)
        .join(sandbox.to_string())
        .join(format!("{mount}.delta"))
}

fn short_root(prefix: &str) -> tempfile::TempDir {
    // A short root: the per-VM socket paths under it fit `sun_path`.
    tempfile::Builder::new()
        .prefix(prefix)
        .tempdir_in("/tmp")
        .unwrap()
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}

#[test]
fn a_node_local_create_with_a_scratch_disk_is_admitted_and_its_kill_tears_the_disk_down() {
    let root = short_root("am");
    let configuration = configuration(root.path());
    runtime().block_on(async {
        let process = serve(configuration).await;
        let sandbox = create(&process, json!([scratch_disk("cache")])).await;

        // One attachment on the shape's shared base, armed into the VM: no simulated guest
        // mounts a scratch disk, so none proves it active. The sandbox's own delta beside it.
        let rows = attachments(&process, &sandbox);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].phase, AttachmentPhase::Armed);
        assert_eq!(rows[0].name().as_str(), "cache");
        let delta = delta(root.path(), &sandbox, "cache");
        assert!(delta.exists(), "{}", delta.display());
        assert_eq!(std::fs::metadata(&delta).unwrap().len(), 1 << 30);
        let base = root
            .path()
            .join("system")
            .join(SCRATCH_BASES_DIR)
            .join("ext4-1g.img");
        assert!(base.exists(), "{}", base.display());
        let shared = sessions(&process);
        assert_eq!(shared.len(), 1);
        assert_eq!(rows[0].session, shared[0].id);

        // A boot carries no live mount on this backend: refused before any side effect.
        let lake = json!([{
            "name": "lake",
            "guest_path": "/lake",
            "source": {"kind": "provider", "provider": "lake", "volume": "v1", "access": "read_only"},
            "snapshot_policy": "excluded"
        }]);
        let (status, answer) = exchange(
            process.control_addr(),
            "POST",
            "/internal/v1/sandboxes".to_owned(),
            Some(create_body(&process, lake)),
        )
        .await;
        assert!((400..500).contains(&status), "{status}: {answer:#}");

        // The kill ends the run and its mounts: the rows and the delta go, the base stays.
        let (status, answer) = exchange(
            process.control_addr(),
            "POST",
            format!("/internal/v1/sandboxes/{sandbox}:kill"),
            Some(mutation()),
        )
        .await;
        assert_eq!(status, 200, "{answer:#}");
        assert!(attachments(&process, &sandbox).is_empty());
        assert!(sessions(&process).is_empty(), "the base's session is released");
        assert!(!delta.exists());
        assert!(base.exists(), "no teardown deletes a base");
        process.stop().await;
    });
}

#[test]
fn a_restart_reconciles_what_a_crash_left_in_the_mount_ledger_before_it_serves() {
    let root = short_root("ar");
    let configuration = configuration(root.path());
    let runtime = runtime();
    let (sandbox, orphan) = runtime.block_on(async {
        let process = serve(configuration.clone()).await;
        let sandbox = create(&process, json!([scratch_disk("cache")])).await;
        assert!(delta(root.path(), &sandbox, "cache").exists());

        // The process dies in the middle of the sandbox's teardown (its row moved to
        // `releasing`) and of an acquire of another shape's base (`acquiring`, nothing built).
        let store = process.engine().store();
        let row = attachments(&process, &sandbox).remove(0);
        let releasing = row.with_phase(AttachmentPhase::Releasing);
        let orphan = SessionRecord::acquiring(
            SessionIdentity::ScratchBase {
                shape: ScratchShape::new(ScratchFs::Xfs, 3).unwrap(),
            },
            OperationId::new_create(),
            1,
        );
        store
            .node()
            .write(WriterUse::Mounts, |txn| {
                let mut stored = txn.mount_attachment(&sandbox, "cache")?.unwrap();
                stored.body = BodyCodec::json("mount_attachments", &releasing)?;
                txn.put_mount_attachment(&stored)?;
                txn.put_mount_session(&MountSessionRow {
                    session_id: orphan.id.to_string(),
                    opened_at_ms: 1,
                    body: BodyCodec::json("mount_sessions", &orphan)?,
                })
            })
            .unwrap();
        process.stop().await;
        (sandbox, orphan)
    });

    runtime.block_on(async {
        let process = serve(configuration).await;
        // The teardown is finished. No sandbox holds the two sessions: the node serves, and
        // their releases are done beside it.
        assert!(attachments(&process, &sandbox).is_empty());
        assert!(!delta(root.path(), &sandbox, "cache").exists());
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let left = sessions(&process);
            if left.is_empty() {
                break;
            }
            assert!(Instant::now() < deadline, "{orphan:?} or {left:?} stands");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }

        // The ledger is reconciled: a create that declares a device mount is admitted.
        let again = create(&process, json!([scratch_disk("data")])).await;
        assert_eq!(attachments(&process, &again).len(), 1);
        assert!(delta(root.path(), &again, "data").exists());
        process.stop().await;
    });
}
