use agentrun_agent_core::{LaunchKind, WholeTree};
use agentrun_guest_wire::IdempotencyKey;
use agentrun_guest_wire::operations::{
    EnvironmentApplyMode, RootfsTransport, ServiceBootstrap, SetEnvironmentRequest,
};

use super::*;
use crate::net::{CommandRunner, Outcome, Step};
use crate::service::ServiceSystem;

struct Quiet;

impl CommandRunner for Quiet {
    fn run(&self, _step: &Step) -> std::io::Result<Outcome> {
        Ok(Outcome::default())
    }
}

impl ServiceSystem for Quiet {
    fn set_clock(&self, _unix_nanos: u64) -> std::io::Result<()> {
        Ok(())
    }

    fn mix_entropy(&self, _bytes: &[u8; 32]) -> std::io::Result<()> {
        Ok(())
    }

    fn runner(&self) -> &dyn CommandRunner {
        self
    }

    fn note(&self, _line: &str) {}
}

fn core() -> Arc<MacosCore> {
    let service = Arc::new(Service::new(Arc::new(Quiet)));
    Arc::new(MacosCore::new(crate::rootfs::evidence(None), 7, service))
}

fn operation(request: AgentRequest) -> PlatformOperation {
    PlatformOperation {
        request,
        idempotency_key: IdempotencyKey::try_from("key".to_string()).unwrap(),
    }
}

fn bootstrap() -> AgentRequest {
    AgentRequest::ServiceBootstrap(ServiceBootstrap {
        instance_id: "vm".to_string(),
        network: None,
        adopt: false,
        sandbox_id: "sbx".to_string(),
        wall_clock_unix_nanos: 1,
    })
}

#[tokio::test]
async fn the_agent_port_reports_its_evidence_and_refuses_what_the_profile_refuses() {
    let core = core();
    let guest = MacosGuest::new(Arc::clone(&core), crate::spawn::SpawnGate::default()).unwrap();
    core.ready_uptime_us.store(9, Ordering::Release);
    let evidence = guest.ready_evidence();
    assert_eq!(evidence.boot.agent_start_uptime_us, 7);
    assert_eq!(evidence.boot.ready_uptime_us, 9);
    assert_eq!(evidence.rootfs.transport, RootfsTransport::WholeDisk);
    assert!(!evidence.vm_generation_device);
    assert!(guest.build().starts_with("agentrun-agent-macos"));

    let environment = AgentRequest::SetEnvironment(SetEnvironmentRequest {
        env: Default::default(),
        mode: EnvironmentApplyMode::Merge,
        epoch: None,
        revision: None,
        reader_gid: None,
    });
    let refused = guest.operate(operation(environment)).await.unwrap_err();
    assert_eq!(refused.code, AgentErrorCode::Unsupported);
    let bind = guest.operate(operation(bootstrap())).await.unwrap_err();
    assert_eq!(bind.code, AgentErrorCode::PermissionDenied);
    assert!(!core.service.bound());
    let quiesce = guest
        .operate_blocking(operation(AgentRequest::GetMetrics))
        .unwrap_err();
    assert_eq!(quiesce.code, AgentErrorCode::Unsupported);

    let pty = LaunchSpec {
        kind: LaunchKind::Pty {
            rows: 24,
            columns: 80,
        },
        argv: vec!["/bin/sh".to_string()],
        env: Vec::new(),
        cwd: None,
        run_as: None,
        confinement: None,
        oom_score_adj: None,
        whole_tree: WholeTree::Unasked,
    };
    let refused = guest.spawn(pty).await.unwrap_err();
    assert_eq!(refused.error.code, AgentErrorCode::Unsupported);
    assert!(!refused.indeterminate);
}

#[tokio::test]
async fn the_management_port_binds_the_service_and_does_nothing_else() {
    let core = core();
    let management = ManagementPort::new(Arc::clone(&core));
    let answer = management.operate(operation(bootstrap())).await.unwrap();
    assert!(matches!(answer, AgentResponse::ServiceBootstrapped(_)));
    assert!(core.service.bound());
    let refused = management
        .operate(operation(AgentRequest::GetMetrics))
        .await
        .unwrap_err();
    assert_eq!(refused.code, AgentErrorCode::PermissionDenied);
    let stat = management
        .stat(&FileStatRequest {
            path: "/".to_string(),
            follow_symlinks: None,
        })
        .unwrap_err();
    assert_eq!(stat.code, AgentErrorCode::PermissionDenied);
    assert!(management.open_download("/etc/hosts").is_err());
}

/// The node binds a restored guest on the management port. A seed would name a run with neither
/// its sandbox nor its network, so no port takes one.
#[tokio::test]
async fn a_seed_is_refused_and_the_bound_restore_is_named() {
    let core = core();
    let guest = MacosGuest::new(Arc::clone(&core), crate::spawn::SpawnGate::default()).unwrap();
    let management = ManagementPort::new(Arc::clone(&core));
    let seed = SeedPlan {
        restore: "restore-1".to_string(),
        write_machine_id: Some("restore-1".to_string()),
        set_clock_unix_nanos: Some(1),
        reclaim_min_age_ms: None,
    };
    for refused in [guest.take_seed(&seed), management.take_seed(&seed)] {
        assert_eq!(refused.unwrap_err().code, AgentErrorCode::Unsupported);
    }
    assert_eq!(guest.bound_restore_id(), None);
    let resume = AgentRequest::ServiceResume(agentrun_guest_wire::operations::ServiceResume {
        instance_id: "vm".to_string(),
        sandbox_id: "sbx".to_string(),
        tenancy: 1,
        generation: 2,
        restore_id: "restore-1".to_string(),
        wall_clock_unix_nanos: 1,
        network: None,
        entropy: "0f".repeat(32),
    });
    management.operate(operation(bootstrap())).await.unwrap();
    assert_eq!(guest.bound_restore_id(), None);
    management.operate(operation(resume)).await.unwrap();
    assert_eq!(guest.bound_restore_id().as_deref(), Some("restore-1"));
}
