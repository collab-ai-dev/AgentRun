use agentrun_guest_wire::operations::{HardenedConfinement, NoConfinement, RunAsRoot, RunAsUser};

use super::*;

#[test]
fn every_operation_of_the_wire_has_an_admission() {
    for name in AgentRequest::OPERATIONS {
        assert!(
            ProfileAdmission::admission(name).is_some(),
            "`{name}` has no admission"
        );
    }
    assert_eq!(TABLE.len(), AgentRequest::OPERATIONS.len());
    assert_eq!(ProfileAdmission::admission("teleport"), None);
}

#[test]
fn exec_files_and_sessions_are_admitted() {
    for name in [
        "probe",
        "execute",
        "create_session",
        "close_session",
        "attach",
        "open_transfer",
        "stat_file",
    ] {
        assert_eq!(ProfileAdmission::admission(name), Some(Admission::Core));
    }
}

#[test]
fn each_refused_operation_is_refused_unsupported_on_the_agent_port() {
    let mut refused = 0;
    for name in AgentRequest::OPERATIONS {
        if let Some(Admission::Refused(reason)) = ProfileAdmission::admission(name) {
            refused += 1;
            let error = ProfileAdmission::refusal(name, Port::Agent);
            assert_eq!(error.code, AgentErrorCode::Unsupported, "{name}");
            assert_eq!(error.message, reason);
            assert!(!error.retryable);
        }
    }
    assert_eq!(refused, 34);
    for name in [
        "set_environment",
        "mount_filesystems",
        "quiesce_guest",
        "get_metrics",
    ] {
        assert!(matches!(
            ProfileAdmission::admission(name),
            Some(Admission::Refused(_))
        ));
    }
}

#[test]
fn the_binding_is_taken_on_the_management_port_alone() {
    for name in ["service_bootstrap", "service_resume"] {
        assert_eq!(ProfileAdmission::admission(name), Some(Admission::Binding));
        let error = ProfileAdmission::refusal(name, Port::Agent);
        assert_eq!(error.code, AgentErrorCode::PermissionDenied);
    }
    let error = ProfileAdmission::refusal("execute", Port::Management);
    assert_eq!(error.code, AgentErrorCode::PermissionDenied);
}

fn spec(kind: LaunchKind, run_as: Option<RunAs>, confinement: Option<Confinement>) -> LaunchSpec {
    LaunchSpec {
        kind,
        argv: vec!["/bin/echo".to_string()],
        env: Vec::new(),
        cwd: None,
        run_as,
        confinement,
        oom_score_adj: None,
        whole_tree: WholeTree::Unasked,
    }
}

#[test]
fn a_process_runs_as_root_with_pipes_and_no_confinement() {
    let admitted = [
        spec(LaunchKind::Pipes, None, None),
        spec(
            LaunchKind::Pipes,
            Some(RunAs::Root(RunAsRoot {})),
            Some(Confinement::None(NoConfinement {})),
        ),
    ];
    for spec in admitted {
        ProfileAdmission::check_launch(&spec).unwrap();
    }
    let mut whole = spec(LaunchKind::Pipes, None, None);
    whole.whole_tree = WholeTree::Preferred;
    ProfileAdmission::check_launch(&whole).unwrap();
    whole.whole_tree = WholeTree::Required;
    let refused = [
        whole,
        spec(
            LaunchKind::Pty {
                rows: 24,
                columns: 80,
            },
            None,
            None,
        ),
        spec(LaunchKind::Pipes, Some(RunAs::User(user("admin"))), None),
        spec(
            LaunchKind::Pipes,
            None,
            Some(Confinement::Hardened(HardenedConfinement {})),
        ),
    ];
    for spec in refused {
        let error = ProfileAdmission::check_launch(&spec).unwrap_err();
        assert_eq!(error.code, AgentErrorCode::Unsupported);
    }
}

fn user(name: &str) -> RunAsUser {
    RunAsUser {
        name: name.to_string(),
    }
}
