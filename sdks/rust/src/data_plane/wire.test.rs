use agentrun_guest_wire::operations::AgentRequest;
use serde_json::json;

use super::*;

#[test]
fn a_client_s_requests_are_the_wire_s_operations() {
    let exec = ExecRequest {
        run_as: Some(RunAs::Root),
        oom_score_adj: Some(-500),
        ..ExecRequest::new(["true"])
    };
    assert_eq!(
        serde_json::to_value(AgentRequest::Execute(exec.to_wire().unwrap())).unwrap(),
        json!({"operation": "execute", "payload":
            {"argv": ["true"], "run_as": {"kind": "root"}, "oom_score_adj": -500}})
    );
    let mut user = ExecRequest::new(["id"]);
    user.run_as = Some(RunAs::User {
        name: "app".to_string(),
    });
    user.env.insert("A".to_string(), "b".to_string());
    assert_eq!(
        serde_json::to_value(user.to_wire().unwrap()).unwrap(),
        json!({"argv": ["id"], "env": {"A": "b"}, "run_as": {"kind": "user", "name": "app"}})
    );
    let mut whole = ExecRequest::new(["make"]);
    whole.whole_tree = true;
    assert_eq!(
        serde_json::to_value(whole.to_wire().unwrap()).unwrap(),
        json!({"argv": ["make"], "whole_tree": true})
    );
    let mut out_of_range = ExecRequest::new(["true"]);
    out_of_range.oom_score_adj = Some(1001);
    assert!(out_of_range.to_wire().is_err());
    assert_eq!(
        serde_json::to_value(SessionRequest::pty(["sh"], 24, 80).to_wire().unwrap()).unwrap(),
        json!({"argv": ["sh"], "kind": "pty", "rows": 24, "columns": 80})
    );
}

#[test]
fn a_confinement_is_the_wire_s_and_one_that_no_guest_takes_is_refused_before_it_is_sent() {
    let confined = |confinement| ExecRequest {
        run_as: Some(RunAs::User {
            name: "app".to_string(),
        }),
        confinement: Some(confinement),
        ..ExecRequest::new(["true"])
    };
    let wired = |request: &ExecRequest| {
        serde_json::to_value(request.to_wire().unwrap()).unwrap()["confinement"].clone()
    };
    assert_eq!(
        wired(&confined(Confinement::Hardened)),
        json!({"kind": "hardened"})
    );
    assert_eq!(
        wired(&confined(Confinement::Kernel)),
        json!({"kind": "kernel"})
    );
    let mut options = SandboxOptions::new(Duration::from_millis(1_500));
    options.workspace = Some("w1".to_string());
    assert_eq!(
        wired(&confined(Confinement::Sandbox(options.clone()))),
        json!({"kind": "sandbox", "network": "private", "timeout_ms": 1_500, "workspace_id": "w1"})
    );

    let mut of_root = confined(Confinement::Sandbox(options.clone()));
    of_root.run_as = None;
    assert!(of_root.to_wire().is_err());
    options.timeout = SandboxOptions::TIMEOUT_MOST + Duration::from_millis(1);
    assert!(confined(Confinement::Sandbox(options)).to_wire().is_err());
    // Root may be hardened.
    let mut root = confined(Confinement::Hardened);
    root.run_as = None;
    assert!(root.to_wire().is_ok());
}

#[test]
fn an_exec_carries_its_supervision_and_one_with_no_name_is_refused_before_it_is_sent() {
    let supervision = Supervision {
        liveness: Some(Liveness {
            probe: LivenessProbe::Tcp(TcpLivenessProbe { port: 8080 }),
            period_ms: 1_000,
            timeout_ms: 500,
            failure_threshold: 3,
            initial_delay_ms: None,
        }),
        restart: Some(RestartPolicy::OnFailure),
    };
    let supervised = ExecRequest {
        name: Some("web".to_string()),
        supervision: Some(supervision.clone()),
        ..ExecRequest::new(["server"])
    };
    let wired = supervised.to_wire().unwrap();
    assert_eq!(wired.supervision, Some(supervision.clone()));
    let value = serde_json::to_value(&wired).unwrap();
    assert_eq!(value["supervision"]["restart"], "on_failure");
    assert_eq!(value["supervision"]["liveness"]["probe"]["kind"], "tcp");

    let unnamed = ExecRequest {
        supervision: Some(supervision),
        ..ExecRequest::new(["server"])
    };
    assert!(unnamed.to_wire().is_err());
    // An exec with no supervision sends none.
    assert!(
        ExecRequest::new(["true"])
            .to_wire()
            .unwrap()
            .supervision
            .is_none()
    );
}

#[test]
fn a_transfer_s_options_open_it_on_the_wire() {
    let upload = UploadOptions {
        commit: TransferCommit::InPlace,
        mode: Some(0o600),
        sha256: true,
        ..UploadOptions::default()
    };
    assert_eq!(
        serde_json::to_value(upload.open("/x")).unwrap(),
        json!({"path": "/x", "digest": "sha256",
            "direction": {"kind": "upload", "commit": "in_place", "mode": 384}})
    );
    let download = DownloadOptions {
        offset: 4,
        window: 1024,
        ..DownloadOptions::default()
    };
    assert_eq!(
        serde_json::to_value(download.open("/y")).unwrap(),
        json!({"path": "/y", "direction": {"kind": "download", "offset": 4, "window": 1024}})
    );
}

#[test]
fn defaults_of_the_transfer_options() {
    let download = DownloadOptions::default();
    assert_eq!(download.window, 4 << 20);
    assert_eq!(download.offset, 0);
    assert_eq!(UploadOptions::default().commit, TransferCommit::Atomic);
}
