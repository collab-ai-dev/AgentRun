#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use agentrun_guest_wire::operations::{AgentRequest, LivenessProbe, RestartPolicy};
use agentrun_guest_wire::{HelloAck, ReadyExpectation};
use agentrun_identity::{
    BackendId, BackendKind, ExecutionGeneration, ExecutionId, SandboxId, Tenancy,
};
use agentrun_node_store::NodeState;
use parking_lot::Mutex;

use super::{
    DueKind, ENVD_NAME, EnvdCredential, EnvdPhase, EnvdRun, SDK_PORT, bring_up, init_body,
    launch_request, metadata_document,
};
use crate::error::EngineError;
use crate::subsystems::{
    CancelFlag, EnvdLaunch, GuestAgent, GuestError, GuestTarget, HookOutcome, HookPoint,
    HttpAnswer, RestoreHello,
};
use crate::testing::{FakeNode, mutation, sandbox};

/// A credential's text and its SHA-512, computed apart.
const CREDENTIAL: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const CREDENTIAL_SHA512: &str = "ad2981aa58beca63a49b8831274b89d81766a23d7932474f03e55cf00cbe27004e66fd0912aed0b3cb1afee2aa904115c89db49d6c9bad785523023a9c309561";

fn credential() -> EnvdCredential {
    EnvdCredential(CREDENTIAL.to_owned())
}

fn run() -> EnvdRun {
    EnvdRun {
        port: SDK_PORT,
        credential: credential(),
        launch: 0,
        epoch: 0,
        phase: EnvdPhase::Starting,
        execution: None,
        user: Some("user".to_owned()),
        workdir: Some("/home/user".to_owned()),
    }
}

fn target(id: SandboxId) -> GuestTarget {
    GuestTarget {
        sandbox_id: id,
        tenancy: Tenancy::BIRTH,
        execution_id: ExecutionId::new_v7(),
        generation: ExecutionGeneration(4),
        backend_id: BackendId::new(BackendKind::Firecracker, 1, 1).unwrap(),
        vsock: std::path::PathBuf::from("/nonexistent/vsock"),
        gateway: None,
    }
}

/// What the fake agent was asked, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Asked {
    Launch { key: String, document: String },
    Init { body: String },
}

/// A fake agent: each start and each initialization answers the next scripted answer.
#[derive(Default)]
struct ScriptedAgent {
    launches: Mutex<VecDeque<Result<EnvdLaunch, GuestError>>>,
    inits: Mutex<VecDeque<Result<HttpAnswer, GuestError>>>,
    asked: Mutex<Vec<Asked>>,
}

fn silent() -> GuestError {
    GuestError::Unanswered {
        reason: "the port does not accept yet".to_owned(),
    }
}

fn answer(status: u16) -> Result<HttpAnswer, GuestError> {
    Ok(HttpAnswer {
        status,
        excerpt: if status == 204 {
            String::new()
        } else {
            "{\"code\":401,\"message\":\"unauthorized access\"}".to_owned()
        },
    })
}

impl GuestAgent for ScriptedAgent {
    fn wait_ready(
        &self,
        _target: &GuestTarget,
        _restore: Option<RestoreHello<'_>>,
        _expected: &ReadyExpectation,
        _deadline: Instant,
        _cancel: &CancelFlag,
    ) -> Result<HelloAck, GuestError> {
        Err(silent())
    }

    fn probe(&self, _target: &GuestTarget, _bound: Duration) -> Result<(), GuestError> {
        Ok(())
    }

    fn run_hook(
        &self,
        _target: &GuestTarget,
        _point: HookPoint,
        _key: &str,
        _bound: Duration,
    ) -> Result<HookOutcome, GuestError> {
        Err(silent())
    }

    fn prepare_capture(
        &self,
        _target: &GuestTarget,
        _drop_page_cache: bool,
        _step_budget: Duration,
    ) -> Result<(), GuestError> {
        Err(silent())
    }

    fn apply_size(
        &self,
        _target: &GuestTarget,
        _vcpus: u32,
        _plugged_mib: u64,
        _deadline: Instant,
    ) -> Result<(), GuestError> {
        Err(silent())
    }

    fn launch_envd(
        &self,
        _target: &GuestTarget,
        key: &str,
        document: &str,
        request: &agentrun_guest_wire::operations::ExecRequest,
        _bound: Duration,
    ) -> Result<EnvdLaunch, GuestError> {
        assert_eq!(
            request.name.as_deref(),
            Some(ENVD_NAME),
            "a start is by name"
        );
        self.asked.lock().push(Asked::Launch {
            key: key.to_owned(),
            document: document.to_owned(),
        });
        self.launches.lock().pop_front().unwrap_or(Err(silent()))
    }

    fn initialize_envd(
        &self,
        _target: &GuestTarget,
        port: u16,
        body: &str,
        _bound: Duration,
    ) -> Result<HttpAnswer, GuestError> {
        assert_eq!(port, SDK_PORT);
        self.asked.lock().push(Asked::Init {
            body: body.to_owned(),
        });
        self.inits.lock().pop_front().unwrap_or(Err(silent()))
    }
}

#[test]
fn a_metadata_document_names_the_sandbox_template_and_the_credential_s_hash() {
    assert_eq!(credential().hash(), CREDENTIAL_SHA512);
    let document: serde_json::Value = serde_json::from_str(&metadata_document(
        "acme_sbx-0123",
        "acme/python:v3",
        &credential(),
    ))
    .unwrap();
    assert_eq!(
        document,
        serde_json::json!({
            "instanceID": "acme_sbx-0123",
            "envID": "acme/python:v3",
            "address": "",
            "accessTokenHash": CREDENTIAL_SHA512,
        })
    );
    // The credential never prints, nor does the run that holds it.
    assert!(!format!("{:?}", credential()).contains(CREDENTIAL));
    assert!(!format!("{:?}", run()).contains(CREDENTIAL));
}

#[test]
fn a_minted_credential_is_64_lowercase_hexadecimal_characters_of_its_own() {
    let id = sandbox();
    let one = EnvdCredential::mint(id).unwrap();
    let two = EnvdCredential::mint(id).unwrap();
    assert_eq!(one.text().len(), 64);
    assert!(
        one.text()
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    );
    assert_ne!(one, two);
    let start = serde_json::json!({"envd": true, "user": "user", "cwd": "/home/user"});
    let run = EnvdRun::for_start(id, Some(&start)).unwrap().unwrap();
    assert_eq!(run.port, SDK_PORT);
    assert_eq!(run.phase, EnvdPhase::Starting);
    assert_eq!(run.user.as_deref(), Some("user"));
    assert_eq!(run.workdir.as_deref(), Some("/home/user"));
    let plain = serde_json::json!({"envd": false, "argv": ["sleep", "1"]});
    assert!(EnvdRun::for_start(id, Some(&plain)).unwrap().is_none());
    assert!(EnvdRun::for_start(id, None).unwrap().is_none());
}

#[test]
fn the_daemon_s_start_is_named_supervised_and_never_restarted() {
    let request = launch_request();
    assert_eq!(
        request.argv,
        vec![
            "/run/agentrun-tools/bin/sh".to_owned(),
            "-c".to_owned(),
            "exec /run/agentrun-tools/bin/envd -port 49983 >/dev/null".to_owned(),
        ]
    );
    assert_eq!(request.name.as_deref(), Some("e2b-envd"));
    assert_eq!(
        request
            .env
            .as_ref()
            .and_then(|env| env.get("PATH"))
            .map(String::as_str),
        Some("/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin")
    );
    assert_eq!(
        request.env.as_ref().map(std::collections::BTreeMap::len),
        Some(1)
    );
    assert_eq!(request.oom_score_adj, Some(-900));
    let supervision = request.supervision.clone().unwrap();
    assert_eq!(supervision.restart, Some(RestartPolicy::Never));
    let liveness = supervision.liveness.unwrap();
    match &liveness.probe {
        LivenessProbe::Http(http) => {
            assert_eq!(http.port, 49_983);
            assert_eq!(http.path, "/health");
        }
        other => panic!("the liveness is {other:?}"),
    }
    assert_eq!(
        (
            liveness.period_ms,
            liveness.timeout_ms,
            liveness.failure_threshold,
            liveness.initial_delay_ms
        ),
        (10_000, 2_000, 3, Some(10_000))
    );
    // The agent's wire takes it as it is sent.
    let value = serde_json::to_value(AgentRequest::Execute(request)).unwrap();
    agentrun_guest_wire::operations::validate::validate("AgentRequest", &value)
        .unwrap()
        .unwrap();
}

#[test]
fn an_initialization_carries_the_credential_the_defaults_and_no_timestamp() {
    let defaults = std::collections::BTreeMap::from([("KEPT".to_owned(), "kept".to_owned())]);
    let body: serde_json::Value =
        serde_json::from_str(&init_body(&run(), Some(&defaults))).unwrap();
    assert_eq!(
        body,
        serde_json::json!({
            "accessToken": CREDENTIAL,
            "defaultUser": "user",
            "defaultWorkdir": "/home/user",
            "envVars": {"KEPT": "kept"},
        })
    );
    let bare: serde_json::Value = serde_json::from_str(&init_body(
        &EnvdRun {
            user: None,
            workdir: None,
            ..run()
        },
        None,
    ))
    .unwrap();
    assert_eq!(bare, serde_json::json!({ "accessToken": CREDENTIAL }));
}

#[test]
fn a_bring_up_serves_metadata_before_it_starts_the_daemon() {
    let id = sandbox();
    let target = target(id);
    let agent = ScriptedAgent::default();
    // The first start answers a daemon that ended at once; the second runs.
    agent
        .launches
        .lock()
        .extend([Ok(EnvdLaunch::Ended), Ok(EnvdLaunch::Running(9))]);
    // The port accepts only at the third try.
    agent
        .inits
        .lock()
        .extend([Err(silent()), Err(silent()), answer(204)]);
    let mut run = run();
    bring_up(
        &agent,
        &target,
        &mut run,
        "acme/python:v3",
        None,
        Instant::now() + Duration::from_secs(20),
    )
    .unwrap();
    let document = metadata_document(&id.to_string(), "acme/python:v3", &credential());
    let asked = agent.asked.lock().clone();
    assert_eq!(asked.len(), 5, "{asked:?}");
    // Each start serves the document first, on its own connection, under a key of its launch.
    assert_eq!(
        asked[0],
        Asked::Launch {
            key: format!("{id}:4:envd:1"),
            document: document.clone(),
        }
    );
    assert_eq!(
        asked[1],
        Asked::Launch {
            key: format!("{id}:4:envd:2"),
            document,
        }
    );
    assert!(
        asked[2..]
            .iter()
            .all(|asked| matches!(asked, Asked::Init { .. }))
    );
    assert_eq!(run.phase, EnvdPhase::Ready);
    assert_eq!(
        run.epoch, 1,
        "a ready daemon opens the route at the next epoch"
    );
    assert_eq!(run.launch, 2);
    assert_eq!(run.execution, Some(9));

    // A daemon that refuses its initialization fails the bring-up with its status.
    let refusing = ScriptedAgent::default();
    refusing
        .launches
        .lock()
        .push_back(Ok(EnvdLaunch::Running(3)));
    refusing.inits.lock().push_back(answer(401));
    let mut refused = super::EnvdRun { ..run.clone() };
    let before = refused.epoch;
    let error = bring_up(
        &refusing,
        &target,
        &mut refused,
        "acme/python:v3",
        None,
        Instant::now() + Duration::from_secs(20),
    )
    .unwrap_err();
    match &error {
        EngineError::EnvdRefused {
            status, excerpt, ..
        } => {
            assert_eq!(*status, 401);
            assert!(excerpt.contains("unauthorized"));
        }
        other => panic!("the bring-up failed as {other}"),
    }
    assert_eq!(refused.epoch, before, "a failed bring-up opens nothing");

    // A daemon that never stays up fails after its bounded starts.
    let ending = ScriptedAgent::default();
    ending.launches.lock().extend([
        Ok(EnvdLaunch::Ended),
        Ok(EnvdLaunch::Ended),
        Ok(EnvdLaunch::Ended),
    ]);
    let error = bring_up(
        &ending,
        &target,
        &mut super::EnvdRun { ..run.clone() },
        "",
        None,
        Instant::now() + Duration::from_secs(20),
    )
    .unwrap_err();
    assert!(matches!(error, EngineError::EnvdNotReady { .. }), "{error}");
    assert_eq!(ending.asked.lock().len(), 3);
}

fn envd_start() -> crate::StartOptions {
    crate::StartOptions {
        start: Some(serde_json::json!({"envd": true, "user": "user"})),
        ..crate::StartOptions::default()
    }
}

fn pause() -> crate::PauseRequest {
    crate::PauseRequest {
        mutation: mutation(),
        filesystem_only: false,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    }
}

fn sdk_of(node: &FakeNode, id: SandboxId) -> Option<agentrun_node_channel::net::v1::SdkRoute> {
    let entry = node.engine().core.row(&id).unwrap();
    crate::subsystems::route_of(node.dir.path(), &entry, false).and_then(|route| route.sdk)
}

#[test]
fn a_create_brings_up_its_daemon_and_opens_its_route() {
    let node = FakeNode::new();
    let id = sandbox();
    node.engine()
        .create_with_options(node.boot_request(id), envd_start())
        .unwrap();
    let entry = node.engine().core.row(&id).unwrap();
    let run = EnvdRun::of(&entry.record).unwrap();
    assert_eq!(run.phase, EnvdPhase::Ready);
    let sdk = sdk_of(&node, id).unwrap();
    assert_eq!(sdk.port, u32::from(SDK_PORT));
    assert_eq!(sdk.epoch, 1);
    assert_eq!(sdk.credential.as_deref(), Some(run.credential.text()));
    let script = node.guest.script.lock();
    assert_eq!(script.envd_launches.len(), 1);
    let document: serde_json::Value = serde_json::from_str(&script.envd_launches[0].2).unwrap();
    assert_eq!(document["instanceID"], id.to_string());
    assert_eq!(document["accessTokenHash"], run.credential.hash());
    let body: serde_json::Value = serde_json::from_str(&script.envd_inits[0].1).unwrap();
    assert_eq!(body["accessToken"], run.credential.text());
    assert_eq!(body["defaultUser"], "user");
    drop(script);
    // The ready daemon is due a watch.
    assert_eq!(
        node.engine().core.envd.due_of(&id).map(|due| due.kind),
        Some(DueKind::Watch)
    );
    // A sandbox of a template that runs no daemon takes no exchange and has no SDK route.
    let plain = sandbox();
    node.engine().create(node.boot_request(plain)).unwrap();
    assert!(sdk_of(&node, plain).is_none());
    assert_eq!(node.guest.script.lock().envd_launches.len(), 1);
}

#[test]
fn a_create_whose_daemon_does_not_come_up_fails() {
    let node = FakeNode::new();
    let id = sandbox();
    node.guest.script.lock().envd_refuses.push(id);
    let error = node
        .engine()
        .create_with_options(node.boot_request(id), envd_start())
        .unwrap_err();
    assert!(error.to_string().contains("401"), "{error}");
    assert!(
        node.engine()
            .core
            .row(&id)
            .is_none_or(|entry| entry.state != NodeState::Running),
        "the create released its sandbox"
    );
}

#[test]
fn a_restore_whose_daemon_fails_keeps_the_sandbox_with_its_route_closed() {
    let node = FakeNode::new();
    let id = sandbox();
    node.engine()
        .create_with_options(node.boot_request(id), envd_start())
        .unwrap();
    let opened = sdk_of(&node, id).unwrap();
    assert!(opened.credential.is_some());
    node.engine().pause(id, pause()).unwrap();
    node.guest.script.lock().envd_refuses.push(id);
    let resumed = node.engine().resume(id, mutation()).unwrap();
    assert_eq!(
        resumed.state(),
        NodeState::Running,
        "the restore keeps its sandbox"
    );
    let closed = sdk_of(&node, id).unwrap();
    assert!(closed.credential.is_none(), "the route stays closed");
    assert_eq!(closed.epoch, opened.epoch);
    let entry = node.engine().core.row(&id).unwrap();
    let run = EnvdRun::of(&entry.record).unwrap();
    assert_eq!(run.phase, EnvdPhase::Closed);
    // The credential is the sandbox's across the pause.
    assert_eq!(Some(run.credential.text()), opened.credential.as_deref());
    // The watch's worker owes it a replacement.
    let due = node.engine().core.envd.due_of(&id).unwrap();
    assert_eq!(due.kind, DueKind::Replace);
    assert_eq!(due.generation, entry.record.execution_generation);

    // Once the daemon takes its credential, the worker opens the route at the next epoch.
    node.guest.script.lock().envd_refuses.clear();
    assert!(node.engine().serve_envd(Duration::from_secs(5)));
    assert_eq!(
        node.engine().core.envd.due_of(&id).map(|due| due.kind),
        Some(DueKind::Watch)
    );
    let reopened = sdk_of(&node, id).unwrap();
    assert_eq!(reopened.epoch, opened.epoch + 1);
    assert_eq!(reopened.credential, opened.credential);
}

#[test]
fn a_resume_brings_the_daemon_up_again_with_the_same_credential() {
    let node = FakeNode::new();
    let id = sandbox();
    node.engine()
        .create_with_options(node.boot_request(id), envd_start())
        .unwrap();
    let opened = sdk_of(&node, id).unwrap();
    node.engine().pause(id, pause()).unwrap();
    node.engine().resume(id, mutation()).unwrap();
    let resumed = sdk_of(&node, id).unwrap();
    assert_eq!(resumed.credential, opened.credential);
    assert_eq!(resumed.epoch, opened.epoch + 1);
    let script = node.guest.script.lock();
    assert_eq!(
        script.envd_launches.len(),
        2,
        "the restored guest's daemon is found by name"
    );
    // Each start serves the document, so the restored daemon reads its sandbox's hash again.
    assert_eq!(script.envd_launches[0].2, script.envd_launches[1].2);
    assert_ne!(script.envd_launches[0].1, script.envd_launches[1].1);
}

/// A start of a template that runs the daemon, delivering `environment`.
fn envd_start_with(environment: &[(&str, &str)]) -> crate::StartOptions {
    crate::StartOptions {
        environment: environment
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect(),
        ..envd_start()
    }
}

/// The defaults the daemon's last initialization of `id` carried.
fn last_defaults(node: &FakeNode, id: SandboxId) -> serde_json::Value {
    let script = node.guest.script.lock();
    let (_, body) = script
        .envd_inits
        .iter()
        .rev()
        .find(|(sandbox, _)| *sandbox == id)
        .unwrap();
    let body: serde_json::Value = serde_json::from_str(body).unwrap();
    body["envVars"].clone()
}

/// A patch of `id`'s environment at the version it holds, merging `entries`, under `mutation`.
fn patch(
    node: &FakeNode,
    id: SandboxId,
    mutation: crate::entry::Mutation,
    entries: &[(&str, &str)],
) -> crate::Result<crate::EnvironmentView> {
    let held = node.engine().environment(id).unwrap();
    node.engine().update_environment(
        id,
        crate::EnvironmentUpdate {
            mutation,
            expected_epoch: held.epoch,
            expected_revision: held.revision,
            change: crate::EnvironmentChange::Patch,
            entries: entries
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect(),
            remove: Vec::new(),
            reader_gid: None,
        },
    )
}

#[test]
fn a_live_update_initializes_the_ready_daemon_with_the_complete_map() {
    let node = FakeNode::new();
    let id = sandbox();
    node.engine()
        .create_with_options(node.boot_request(id), envd_start_with(&[("A", "1")]))
        .unwrap();
    assert_eq!(last_defaults(&node, id), serde_json::json!({"A": "1"}));
    let view = patch(&node, id, mutation(), &[("B", "2")]).unwrap();
    assert_eq!(view.envd_applied, Some(true));
    assert_eq!(view.failure, None);
    // The daemon takes the whole map the agent holds, not the patch alone.
    assert_eq!(node.guest.script.lock().envd_inits.len(), 2);
    assert_eq!(
        last_defaults(&node, id),
        serde_json::json!({"A": "1", "B": "2"})
    );
    // The ready route stays open at its epoch: no replacement is owed.
    assert_eq!(
        node.engine().core.envd.due_of(&id).map(|due| due.kind),
        Some(DueKind::Watch)
    );
}

#[test]
fn a_revision_the_daemon_did_not_take_blocks_captures_until_an_identical_retry() {
    let node = FakeNode::new();
    let id = sandbox();
    node.engine()
        .create_with_options(node.boot_request(id), envd_start())
        .unwrap();
    node.guest.script.lock().envd_refuses.push(id);
    let update = mutation();
    let view = patch(&node, id, update, &[("A", "1")]).unwrap();
    // The agent holds the revision; the daemon does not.
    assert!(view.agent_applied && view.file_applied);
    assert_eq!(view.envd_applied, Some(false));
    assert!(
        view.failure
            .as_deref()
            .is_some_and(|why| why.contains("401"))
    );
    let error = node.engine().pause(id, pause()).unwrap_err();
    assert!(matches!(error, EngineError::Conflict { .. }), "{error:?}");
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Running);

    // The identical retry initializes the daemon with the map the guest holds.
    node.guest.script.lock().envd_refuses.clear();
    let retried = node.engine().environment(id).unwrap();
    let repaired = node
        .engine()
        .update_environment(
            id,
            crate::EnvironmentUpdate {
                mutation: update,
                expected_epoch: retried.epoch.clone(),
                expected_revision: retried.revision - 1,
                change: crate::EnvironmentChange::Patch,
                entries: [("A".to_owned(), "1".to_owned())].into(),
                remove: Vec::new(),
                reader_gid: None,
            },
        )
        .unwrap();
    assert_eq!(repaired.envd_applied, Some(true));
    assert_eq!(repaired.revision, view.revision);
    assert_eq!(last_defaults(&node, id), serde_json::json!({"A": "1"}));
    assert_eq!(
        node.engine().pause(id, pause()).unwrap().state(),
        NodeState::Paused
    );
}

#[test]
fn a_replaced_daemon_takes_the_defaults_the_guest_holds_and_repairs_a_missed_revision() {
    let node = FakeNode::new();
    let id = sandbox();
    node.engine()
        .create_with_options(node.boot_request(id), envd_start())
        .unwrap();
    node.guest.script.lock().envd_refuses.push(id);
    let view = patch(&node, id, mutation(), &[("A", "1")]).unwrap();
    assert_eq!(view.envd_applied, Some(false));
    // The daemon exits; its replacement reads the map the guest holds.
    node.guest.script.lock().envd_refuses.clear();
    let generation = node
        .engine()
        .core
        .row(&id)
        .unwrap()
        .record
        .execution_generation;
    node.engine()
        .core
        .envd
        .failed(id, generation, DueKind::Replace);
    assert!(node.engine().serve_envd(Duration::from_secs(5)));
    assert_eq!(last_defaults(&node, id), serde_json::json!({"A": "1"}));
    assert_eq!(
        node.engine().environment(id).unwrap().envd_applied,
        Some(true)
    );
    assert_eq!(
        node.engine().pause(id, pause()).unwrap().state(),
        NodeState::Paused
    );
}
