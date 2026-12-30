use agentrun_guest_wire::operations::{RunAs, RunAsRoot, RunAsUser};
use agentrun_identity::{ArtifactId, ArtifactPurpose, Uuid};
use agentrun_node_store::NodeState;
use serde_json::json;

use super::*;
use crate::testing::{FakeNode, sandbox};

fn start(user: Option<&str>) -> serde_json::Value {
    json!({
        "argv": ["serve"],
        "env": {"MODE": "prod"},
        "user": user,
        "cwd": "/srv",
        "prime": [
            {"argv": ["warm", "shell"], "timeout_ms": 2_000},
            {"argv": ["warm-workers"], "timeout_ms": 500},
        ],
    })
}

#[test]
fn a_start_s_commands_run_as_its_application_does() {
    let prime = StartupPrime::of(&start(Some("app"))).unwrap().unwrap();
    assert_eq!(prime.bound(), Duration::from_millis(2_500));
    let (exec, bound) = &prime.commands[0];
    assert_eq!(*bound, Duration::from_secs(2));
    assert_eq!(exec.argv, ["warm", "shell"]);
    assert_eq!(exec.cwd.as_deref(), Some("/srv"));
    // The sandbox's environment, which has the start's, is every command's.
    assert_eq!(exec.env, None);
    let user = RunAsUser {
        name: "app".to_owned(),
    };
    assert_eq!(exec.run_as, Some(RunAs::User(user)));
    let root = StartupPrime::of(&start(None)).unwrap().unwrap();
    assert_eq!(root.commands[1].0.run_as, Some(RunAs::Root(RunAsRoot {})));

    assert_eq!(StartupPrime::of(&json!({"argv": ["serve"]})).unwrap(), None);
    for bad in [json!([{"argv": ["a"]}]), json!([{"timeout_ms": 5}])] {
        assert!(StartupPrime::of(&json!({ "prime": bad })).is_err(), "{bad}");
    }
}

/// A build of a running guest under `prime`: the staged checkpoint and how it ended.
fn build(node: &FakeNode, prime: &StartupPrime) -> (SandboxId, ArtifactId, Result<ArtifactId>) {
    let id = sandbox();
    node.engine().create(node.boot_request(id)).unwrap();
    let operation = OperationId::from_uuid(Uuid::now_v7());
    let purpose = ArtifactPurpose::StartupCheckpoint;
    let artifact = ArtifactId::of_operation(false, id.tenant(), operation, purpose);
    let captured =
        (node.engine()).capture_startup(id, operation, Some(artifact), false, Some(prime));
    (id, artifact, captured)
}

#[test]
fn a_build_runs_its_commands_in_order_before_the_guest_settles() {
    let node = FakeNode::new();
    let prime = StartupPrime::of(&start(Some("app"))).unwrap().unwrap();
    let (id, artifact, captured) = build(&node, &prime);
    assert_eq!(captured.unwrap(), artifact);
    let script = node.guest.script.lock();
    let ran: Vec<_> = (script.commands.iter())
        .map(|(sandbox, argv)| (*sandbox, argv.join(" ")))
        .collect();
    let of = |argv: &str| (id, argv.to_owned());
    assert_eq!(ran, [of("warm shell"), of("warm-workers"), of("ls -al /")]);
    let keys: Vec<_> = script.execs.iter().map(|(_, key, _)| key).collect();
    assert!(keys[0].ends_with(":prime:build:0"), "{keys:?}");
    assert!(keys[1].ends_with(":prime:build:1"), "{keys:?}");
    assert_eq!(script.execs[1].2, prime.commands[1].0);
}

#[test]
fn a_command_that_does_not_end_well_ends_the_build_and_its_guest() {
    let reason = || "no such user".to_owned();
    let exited = |exit_code, stderr: &str| CommandEnd::Exited {
        exit_code,
        stderr: stderr.to_owned(),
    };
    for (end, told) in [
        (exited(1, ""), "exited with 1"),
        (exited(3, "no module"), "exited with 3: no module"),
        (CommandEnd::TimedOut, "ran past its 2000 ms"),
        (
            CommandEnd::Refused { reason: reason() },
            "did not run: no such user",
        ),
        (
            CommandEnd::Unseen { reason: reason() },
            "may run on: no such user",
        ),
    ] {
        let node = FakeNode::new();
        (node.guest.script.lock().program_ends).insert("warm".to_owned(), end);
        let prime = StartupPrime::of(&start(None)).unwrap().unwrap();
        let (id, artifact, captured) = build(&node, &prime);
        let error = captured.unwrap_err().to_string();
        assert!(error.contains(told), "{error}");
        assert!(!node.engine().holds_artifact(&artifact));
        assert!(
            (node.engine().store().live_rows().iter())
                .all(|row| row.sandbox_id != id || row.state != NodeState::Running),
            "the build's guest ended"
        );
        // Nothing ran after it.
        assert_eq!(node.guest.script.lock().commands.len(), 1);
    }
}
