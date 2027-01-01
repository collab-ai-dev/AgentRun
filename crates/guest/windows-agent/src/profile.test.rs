use std::collections::BTreeMap;

use agentrun_guest_wire::AgentErrorCode;
use agentrun_guest_wire::operations::{
    AttachRequest, DownloadTransfer, FileStatRequest, HardenedConfinement, NoConfinement,
    RunAsRoot, RunAsUser, UploadTransfer,
};
use serde_json::json;

use super::*;

fn exec(argv: &[&str]) -> ExecRequest {
    ExecRequest {
        argv: argv.iter().map(|arg| arg.to_string()).collect(),
        cwd: None,
        env: None,
        run_as: None,
        confinement: None,
        name: None,
        supervision: None,
        whole_tree: None,
        oom_score_adj: None,
        output_window: None,
    }
}

fn code(result: Result<(), AgentError>) -> Option<AgentErrorCode> {
    result.err().map(|error| error.code)
}

#[test]
fn every_operation_is_admitted_or_refused() {
    for operation in AgentRequest::OPERATIONS {
        let admitted = ADMITTED.contains(&operation);
        let refused = refusal_of(operation).is_some();
        assert!(admitted != refused, "{operation}");
    }
}

#[test]
fn a_refused_operation_is_unsupported_on_either_port() {
    let request: AgentRequest = serde_json::from_value(json!({
        "operation": "set_environment",
        "payload": {"env": {}, "mode": "merge"}
    }))
    .unwrap();
    for port in [Port::Agent, Port::Management] {
        assert_eq!(
            code(admit(&request, port)),
            Some(AgentErrorCode::Unsupported)
        );
    }
    let metrics: AgentRequest =
        serde_json::from_value(json!({"operation": "get_metrics"})).unwrap();
    assert_eq!(
        code(admit(&metrics, Port::Agent)),
        Some(AgentErrorCode::Unsupported)
    );
}

#[test]
fn only_the_management_port_binds_and_it_takes_nothing_else() {
    let bootstrap: AgentRequest = serde_json::from_value(json!({
        "operation": "service_bootstrap",
        "payload": {"instance_id": "i", "adopt": false, "sandbox_id": "s", "wall_clock_unix_nanos": 1}
    }))
    .unwrap();
    assert!(admit(&bootstrap, Port::Management).is_ok());
    assert_eq!(
        code(admit(&bootstrap, Port::Agent)),
        Some(AgentErrorCode::PermissionDenied)
    );
    let run = AgentRequest::Execute(exec(&[r"C:\Windows\System32\cmd.exe"]));
    assert_eq!(
        code(admit(&run, Port::Management)),
        Some(AgentErrorCode::PermissionDenied)
    );
    assert!(admit(&AgentRequest::Probe, Port::Management).is_ok());
    assert!(admit(&AgentRequest::Probe, Port::Agent).is_ok());
}

#[test]
fn an_execution_runs_as_the_service_unconfined() {
    let mut request = exec(&[r"C:\Windows\System32\cmd.exe", "/c", "dir"]);
    request.env = Some(BTreeMap::from([("PATH".to_string(), "C:\\x".to_string())]));
    request.run_as = Some(RunAs::Root(RunAsRoot {}));
    request.confinement = Some(Confinement::None(NoConfinement {}));
    request.name = Some("server".to_string());
    // Every execution is a job object, which ends with everything in it.
    request.whole_tree = Some(true);
    assert!(check_exec(&request).is_ok());

    let mut user = request.clone();
    user.run_as = Some(RunAs::User(RunAsUser {
        name: "agent".to_string(),
    }));
    assert_eq!(code(check_exec(&user)), Some(AgentErrorCode::Unsupported));

    let mut confined = request.clone();
    confined.confinement = Some(Confinement::Hardened(HardenedConfinement {}));
    assert_eq!(
        code(check_exec(&confined)),
        Some(AgentErrorCode::Unsupported)
    );

    let mut oom = request.clone();
    oom.oom_score_adj = Some(-100);
    assert_eq!(code(check_exec(&oom)), Some(AgentErrorCode::Unsupported));

    let mut bad_env = request.clone();
    bad_env.env = Some(BTreeMap::from([("A=B".to_string(), String::new())]));
    assert_eq!(
        code(check_exec(&bad_env)),
        Some(AgentErrorCode::InvalidRequest)
    );

    let nul = exec(&["C:\\x.exe", "a\0b"]);
    assert_eq!(code(check_exec(&nul)), Some(AgentErrorCode::InvalidRequest));
}

#[test]
fn sessions_and_modes_are_refused() {
    let attach = AgentRequest::Attach(AttachRequest {
        kind: ProcessKind::Session,
        id: 1,
        output: None,
        output_window: None,
        exit_only: None,
    });
    assert_eq!(
        code(admit(&attach, Port::Agent)),
        Some(AgentErrorCode::Unsupported)
    );
    let upload = |commit, truncate, mode| {
        AgentRequest::OpenTransfer(OpenTransferRequest {
            path: r"C:\file".to_string(),
            direction: TransferDirection::Upload(UploadTransfer {
                commit,
                create: None,
                truncate,
                mode,
            }),
            digest: None,
        })
    };
    assert!(admit(&upload(TransferCommit::Atomic, None, None), Port::Agent).is_ok());
    assert_eq!(
        code(admit(
            &upload(TransferCommit::Atomic, Some(false), None),
            Port::Agent
        )),
        Some(AgentErrorCode::InvalidRequest)
    );
    assert_eq!(
        code(admit(
            &upload(TransferCommit::InPlace, None, Some(0o644)),
            Port::Agent
        )),
        Some(AgentErrorCode::Unsupported)
    );
    let download = AgentRequest::OpenTransfer(OpenTransferRequest {
        path: r"C:\file".to_string(),
        direction: TransferDirection::Download(DownloadTransfer {
            offset: None,
            length: None,
            window: 1,
        }),
        digest: None,
    });
    assert!(admit(&download, Port::Agent).is_ok());
    let stat = AgentRequest::StatFile(FileStatRequest {
        follow_symlinks: None,
        path: r"C:\file".to_string(),
    });
    assert!(admit(&stat, Port::Agent).is_ok());
}
