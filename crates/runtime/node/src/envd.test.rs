#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_error::{ErrorExt as _, InternalCode, StatusCode};
use agentrun_guest_wire::operations::{AgentRequest, LivenessProbe, RestartPolicy};
use agentrun_guest_wire::{HelloAck, ReadyExpectation};
use agentrun_identity::{
    BackendId, BackendKind, ExecutionGeneration, ExecutionId, SandboxId, Tenancy,
};
use agentrun_node_store::NodeState;
use parking_lot::Mutex;

use super::{
    BringUp, Defaults, DueKind, ENVD_NAME, EnvdCredential, EnvdPhase, EnvdRun, SDK_PORT, bring_up,
    init_body, launch_request, metadata_document,
};
use crate::error::EngineError;
use crate::subsystems::{
    CancelFlag, EnvdInit, EnvdLaunch, EnvdSession, EnvdWatchEnd, GuestAgent, GuestEnvironment,
    GuestError, GuestHello, GuestTarget, HookOutcome, HookPoint, HttpAnswer, TemplateHooks,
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
        agent_port: agentrun_guest_wire::transport::MANAGEMENT_PORT,
        gateway: None,
    }
}

/// What the fake agent was asked, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Asked {
    Open,
    Launch { key: String, again: bool },
    Environment,
    Init { variables: serde_json::Value },
}

#[derive(Default)]
struct Scripted {
    launches: VecDeque<Result<EnvdLaunch, GuestError>>,
    inits: VecDeque<Result<EnvdInit, GuestError>>,
    variables: Option<std::collections::BTreeMap<String, String>>,
    asked: Vec<Asked>,
    documents: Vec<String>,
}

/// A fake agent: each start and each initialization answers the next scripted answer.
#[derive(Clone, Default)]
struct ScriptedAgent(Arc<Mutex<Scripted>>);

impl ScriptedAgent {
    fn of(
        launches: impl IntoIterator<Item = Result<EnvdLaunch, GuestError>>,
        inits: impl IntoIterator<Item = Result<EnvdInit, GuestError>>,
    ) -> Self {
        ScriptedAgent(Arc::new(Mutex::new(Scripted {
            launches: launches.into_iter().collect(),
            inits: inits.into_iter().collect(),
            ..Scripted::default()
        })))
    }

    fn asked(&self) -> Vec<Asked> {
        self.0.lock().asked.clone()
    }

    /// The keys the daemon was started under, and whether each was asked before.
    fn starts(&self) -> Vec<(String, bool)> {
        self.asked()
            .into_iter()
            .filter_map(|asked| match asked {
                Asked::Launch { key, again } => Some((key, again)),
                _ => None,
            })
            .collect()
    }
}

fn running(execution: u64, started: bool) -> Result<EnvdLaunch, GuestError> {
    Ok(EnvdLaunch::Running { execution, started })
}

impl EnvdSession for ScriptedAgent {
    fn launch(
        &mut self,
        key: &str,
        again: bool,
        document: &str,
        request: &agentrun_guest_wire::operations::ExecRequest,
        _bound: Duration,
    ) -> Result<EnvdLaunch, GuestError> {
        assert_eq!(
            request.name.as_deref(),
            Some(ENVD_NAME),
            "a start is by name"
        );
        let mut script = self.0.lock();
        script.asked.push(Asked::Launch {
            key: key.to_owned(),
            again,
        });
        script.documents.push(document.to_owned());
        script.launches.pop_front().unwrap_or(Err(silent()))
    }

    fn attach(&mut self, _execution: u64, _bound: Duration) -> Result<bool, GuestError> {
        Err(silent())
    }

    fn environment(&mut self, _bound: Duration) -> Result<GuestEnvironment, GuestError> {
        let mut script = self.0.lock();
        script.asked.push(Asked::Environment);
        script
            .variables
            .clone()
            .map(|entries| GuestEnvironment {
                epoch: "e".to_owned(),
                revision: 5,
                entries,
                reader_gid: None,
            })
            .ok_or_else(silent)
    }

    fn initialize(
        &mut self,
        port: u16,
        body: &str,
        _bound: Duration,
    ) -> Result<EnvdInit, GuestError> {
        assert_eq!(port, SDK_PORT);
        let body: serde_json::Value = serde_json::from_str(body).unwrap();
        let mut script = self.0.lock();
        script.asked.push(Asked::Init {
            variables: body["envVars"].clone(),
        });
        script.inits.pop_front().unwrap_or(Err(silent()))
    }

    fn watch(self: Box<Self>, _ended: Box<dyn FnOnce(EnvdWatchEnd) + Send>) {}
}

fn silent() -> GuestError {
    GuestError::Unanswered {
        reason: "the port does not accept yet".to_owned(),
    }
}

fn answer(status: u16) -> Result<EnvdInit, GuestError> {
    Ok(EnvdInit::Answered(HttpAnswer {
        status,
        excerpt: if status == 204 {
            String::new()
        } else {
            "{\"code\":401,\"message\":\"unauthorized access\"}".to_owned()
        },
    }))
}

impl GuestAgent for ScriptedAgent {
    fn wait_ready(
        &self,
        _target: &GuestTarget,
        _hello: GuestHello<'_>,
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
        _steps: &[agentrun_guest_wire::operations::ReclaimStep],
        _step_budget: Duration,
    ) -> Result<Vec<agentrun_guest_wire::operations::ReclaimStepOutcome>, GuestError> {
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

    fn open_envd(
        &self,
        _target: &GuestTarget,
        _bound: Duration,
    ) -> Result<Box<dyn EnvdSession>, GuestError> {
        self.0.lock().asked.push(Asked::Open);
        Ok(Box::new(self.clone()))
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
            "{ echo $$ >/sys/fs/cgroup/user/sdk/cgroup.procs; } 2>/dev/null; \
             exec /run/agentrun-tools/bin/envd -port 49983 -cgroup-root /run/agentrun-tools \
             >/dev/null"
                .to_owned(),
        ]
    );
    assert_eq!(request.name.as_deref(), Some("e2b-envd"));
    let path = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";
    let env = [("GOMAXPROCS", "2"), ("PATH", path)];
    let env = env.map(|(name, value)| (name.to_owned(), value.to_owned()));
    assert_eq!(request.env, Some(env.into()));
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
    // A map with nothing in it is said: the daemon keeps the one it holds where none is named.
    let none = std::collections::BTreeMap::new();
    let emptied: serde_json::Value = serde_json::from_str(&init_body(&run(), Some(&none))).unwrap();
    assert_eq!(emptied["envVars"], serde_json::json!({}));
}

fn ask<'a>(defaults: Defaults<'a>, fresh: bool) -> BringUp<'a> {
    BringUp {
        template: "acme/python:v3",
        defaults,
        start: crate::metrics::EnvdStart::Create,
        fresh,
        deadline: Instant::now() + Duration::from_secs(20),
    }
}

const HELD: Defaults<'static> = Defaults::Held { complete: None };

#[test]
fn a_bring_up_starts_the_daemon_and_initializes_it_with_the_given_map() {
    let id = sandbox();
    let target = target(id);
    let key = |launch: u32| format!("{}:envd:{launch}", target.execution_id);
    // The first daemon ends during its initialization. The second one's port accepts only at
    // the third try.
    let agent = ScriptedAgent::of(
        [running(8, true), running(9, true)],
        [
            Ok(EnvdInit::Ended("no memory".to_owned())),
            Err(silent()),
            Err(silent()),
            answer(204),
        ],
    );
    let given = std::collections::BTreeMap::from([("A".to_owned(), "1".to_owned())]);
    let mut run = run();
    let up = bring_up(
        &agent,
        &target,
        &mut run,
        &ask(Defaults::Given(&given), true),
    )
    .unwrap();
    assert_eq!(up.given, None);
    let init = Asked::Init {
        variables: serde_json::json!({"A": "1"}),
    };
    let start = |launch| Asked::Launch {
        key: key(launch),
        again: false,
    };
    // One session holds all of it, and the map that was given is not read.
    assert_eq!(
        agent.asked(),
        [
            Asked::Open,
            start(1),
            init.clone(),
            start(2),
            init.clone(),
            init.clone(),
            init
        ]
    );
    let document = metadata_document(&id.to_string(), "acme/python:v3", &credential());
    assert_eq!(agent.0.lock().documents, [document.clone(), document]);
    assert_eq!(run.phase, EnvdPhase::Ready);
    assert_eq!(
        run.epoch, 1,
        "a ready daemon opens the route at the next epoch"
    );
    assert_eq!((run.launch, run.execution), (2, Some(9)));

    // A daemon that refuses its initialization fails the bring-up with its status.
    let refusing = ScriptedAgent::of([running(3, true)], [answer(401)]);
    let mut refused = run.clone();
    let error = bring_up(
        &refusing,
        &target,
        &mut refused,
        &ask(Defaults::Given(&given), true),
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
    assert_eq!(refused.epoch, run.epoch, "a failed bring-up opens nothing");

    // One that never stays up fails after three starts, with the last words any of them said.
    let words = |said: &str| Ok(EnvdInit::Ended(said.to_owned()));
    let ending = ScriptedAgent::of(
        [running(1, true), running(2, true), Ok(EnvdLaunch::Ended)],
        [words("first"), words("cannot bind\n")],
    );
    let error = bring_up(
        &ending,
        &target,
        &mut run,
        &ask(Defaults::Given(&given), false),
    )
    .unwrap_err()
    .to_string();
    assert!(
        error.contains("3 starts; the last said: cannot bind"),
        "{error}"
    );
    assert_eq!(
        ending.starts(),
        [(key(3), true), (key(4), true), (key(5), true)],
        "each under a launch of its own"
    );
    assert_eq!(run.launch, 5);
}

#[test]
fn a_bring_up_whose_session_breaks_asks_the_same_start_again_once() {
    let target = target(sandbox());
    let key = |launch: u32| format!("{}:envd:{launch}", target.execution_id);
    let given = std::collections::BTreeMap::new();
    // The start's answer is lost: a new session asks for the same start, attached this time.
    let agent = ScriptedAgent::of([Err(silent()), running(8, true)], [answer(204)]);
    let mut run = run();
    bring_up(
        &agent,
        &target,
        &mut run,
        &ask(Defaults::Given(&given), true),
    )
    .unwrap();
    assert_eq!(agent.starts(), [(key(1), false), (key(1), true)]);
    assert_eq!(
        agent.asked().iter().filter(|a| **a == Asked::Open).count(),
        2
    );
    assert_eq!((run.launch, run.execution), (1, Some(8)));

    // So does a session that breaks during the initialization. A second break is a failure.
    let agent = ScriptedAgent::of(
        [running(8, true), running(8, true)],
        [Ok(EnvdInit::Lost), Ok(EnvdInit::Lost)],
    );
    let mut lost = run.clone();
    let error = bring_up(
        &agent,
        &target,
        &mut lost,
        &ask(Defaults::Given(&given), true),
    );
    assert!(matches!(error, Err(EngineError::EnvdNotReady { .. })));
    assert_eq!(agent.starts(), [(key(2), false), (key(2), true)]);
    assert_eq!(lost.epoch, run.epoch);
    assert_eq!(lost.launch, 2, "the launch it took is known");
}

#[test]
fn a_daemon_whose_variables_nobody_can_say_does_not_become_ready() {
    let target = target(sandbox());
    let complete = Defaults::Held { complete: Some(8) };
    // The agent answers: the daemon takes its whole map, and the caller hears which it was.
    let agent = ScriptedAgent::of([running(8, false)], [answer(204)]);
    let map = std::collections::BTreeMap::from([("A".to_owned(), "1".to_owned())]);
    agent.0.lock().variables = Some(map);
    let up = bring_up(&agent, &target, &mut run(), &ask(HELD, false)).unwrap();
    assert_eq!(up.given, Some(("e".to_owned(), 5)));
    assert_eq!(
        agent.asked().last(),
        Some(&Asked::Init {
            variables: serde_json::json!({"A": "1"})
        })
    );

    // A daemon that came with its guest's memory, and lacked nothing in it, keeps its own map:
    // nobody is asked for it.
    let agent = ScriptedAgent::of([running(8, false)], [answer(204)]);
    let up = bring_up(&agent, &target, &mut run(), &ask(complete, false)).unwrap();
    assert_eq!(up.given, None);
    assert_eq!(agent.asked().len(), 3, "a session, a start and `/init`");
    assert_eq!(
        agent.asked().last(),
        Some(&Asked::Init {
            variables: serde_json::Value::Null
        }),
        "no map is named"
    );
    // Neither one that this start made, nor another one, nor one that nobody vouches for.
    for (execution, started, defaults) in
        [(8, true, complete), (9, false, complete), (8, false, HELD)]
    {
        let agent = ScriptedAgent::of([running(execution, started)], [answer(204)]);
        let mut run = run();
        let error = bring_up(&agent, &target, &mut run, &ask(defaults, false)).unwrap_err();
        assert!(error.to_string().contains("variables"), "{error}");
        assert_eq!(run.epoch, 0);
    }
}

fn soon() -> Instant {
    Instant::now() + Duration::from_secs(5)
}

/// The daemon of `id` ends and its route closes; the replacement waits.
fn close(node: &FakeNode, id: SandboxId) {
    node.guest.end_daemon(id);
    node.engine().core.envd.ripen(&id);
    assert!(node.engine().serve_envd(Duration::from_secs(1)));
    assert!(sdk_of(node, id).unwrap().credential.is_none());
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

#[test]
fn a_start_that_cannot_have_its_daemon_is_refused_before_its_guest_boots() {
    // The drive of this template holds no daemon: another node's may.
    let node = FakeNode::new();
    let mut pull = node.template_pull("plain", "origin", crate::TemplateDisk::Holes);
    pull.template.spec.tools.envd = None;
    node.assembly.pulled.lock().push((pull.template, None));
    let id = sandbox();
    let refused = node
        .engine()
        .create_with_options(node.template_request(id, "plain"), envd_start())
        .unwrap_err();
    assert_eq!(
        refused.status_code(),
        StatusCode::Internal(InternalCode::NodeInfeasible)
    );
    assert!(node.engine().core.row_any(&id).unwrap().is_none());
    // The same template without the daemon starts.
    node.engine()
        .create(node.template_request(id, "plain"))
        .unwrap();

    // A node with no network process serves no SDK call, wherever the start goes.
    let node = FakeNode::with(TemplateHooks::default(), |settings| {
        settings.has_data_plane = false;
    });
    let refused = node
        .engine()
        .create_with_options(node.boot_request(id), envd_start())
        .unwrap_err();
    assert_eq!(
        refused.status_code(),
        StatusCode::Internal(InternalCode::Unsupported)
    );
    assert!(node.engine().core.row_any(&id).unwrap().is_none());
}

/// Serves the daemon of `id` until nothing is due of it.
fn serve(node: &FakeNode, id: SandboxId) {
    for _ in 0..10 {
        assert!(node.engine().serve_envd(Duration::from_secs(5)));
        if node.engine().core.envd.due_of(&id).is_none() {
            return;
        }
    }
    panic!("due still: {:?}", node.engine().core.envd.due_of(&id));
}

fn sdk_of(node: &FakeNode, id: SandboxId) -> Option<agentrun_node_channel::net::v1::SdkRoute> {
    let entry = node.engine().core.row(&id).unwrap();
    let guests =
        crate::subsystems::Guests::new(node.dir.path(), &agentrun_artifact_format::profile::LINUX);
    crate::subsystems::route_of(&guests, &entry, false).and_then(|route| route.sdk)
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
    // The daemon is watched from its start on: nothing is due.
    assert_eq!(node.guest.watches_of(id), 1);
    assert!(node.engine().core.envd.due_of(&id).is_none());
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
fn a_usage_reading_asks_a_ready_daemon_for_its_figures() {
    let node = FakeNode::new();
    let id = sandbox();
    node.engine()
        .create_with_options(node.boot_request(id), envd_start())
        .unwrap();
    let credential = sdk_of(&node, id).unwrap().credential.unwrap();
    let figures = || node.engine().usage(id).unwrap().daemon;
    // One that does not answer leaves its part out, and the rest of the reading stands.
    assert_eq!(figures(), None);
    assert_eq!(
        node.guest.script.lock().envd_asked,
        [(id, SDK_PORT, credential)]
    );
    let answers = |status, body: &str| {
        let answer = (status, body.to_owned());
        node.guest.script.lock().envd_readings.insert(id, answer);
    };
    answers(
        200,
        r#"{"ts":1,"cpu_count":2,"cpu_used_pct":12.5,"mem_total_mib":512,"mem_used_mib":100,"mem_total":536870912,"mem_used":104857600,"mem_cache":7,"disk_used":8,"disk_total":9}"#,
    );
    let read = figures().unwrap();
    assert_eq!((read.cpu_count, read.cpu_used_pct), (2, 12.5));
    assert_eq!((read.mem_total, read.mem_used), (512 << 20, 100 << 20));
    assert_eq!(
        (read.mem_cache, read.disk_used, read.disk_total),
        (Some(7), Some(8), Some(9))
    );
    // Without the first four there are no figures; without the others there are.
    answers(200, r#"{"cpu_count":2,"cpu_used_pct":0,"mem_total":5}"#);
    assert_eq!(figures(), None);
    answers(
        200,
        r#"{"cpu_count":2,"cpu_used_pct":0,"mem_total":5,"mem_used":4}"#,
    );
    assert_eq!(figures().unwrap().disk_total, None);
    answers(401, "{}");
    assert_eq!(figures(), None);

    // A daemon that is not ready is not asked, nor is one of a template that runs none.
    let asked = node.guest.script.lock().envd_asked.len();
    close(&node, id);
    assert_eq!(figures(), None);
    let plain = node.create();
    assert_eq!(node.engine().usage(plain).unwrap().daemon, None);
    assert_eq!(node.guest.script.lock().envd_asked.len(), asked);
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
    // The checkpoint says that its daemon was being replaced.
    close(&node, id);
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
    assert!(matches!(due.kind, DueKind::Replace), "{due:?}");
    assert_eq!(due.generation, entry.record.execution_generation);

    // Once the daemon takes its credential, the worker opens the route at the next epoch.
    node.guest.script.lock().envd_refuses.clear();
    serve(&node, id);
    assert_eq!(
        node.guest.watches_of(id),
        1,
        "the first daemon's ended with it"
    );
    let reopened = sdk_of(&node, id).unwrap();
    assert_eq!(reopened.epoch, opened.epoch + 1);
    assert_eq!(reopened.credential, opened.credential);
}

#[test]
fn a_resume_whose_daemon_was_gone_starts_one_with_the_same_credential() {
    let node = FakeNode::new();
    let id = sandbox();
    node.engine()
        .create_with_options(node.boot_request(id), envd_start())
        .unwrap();
    let opened = sdk_of(&node, id).unwrap();
    close(&node, id);
    node.engine().pause(id, pause()).unwrap();
    node.engine().resume(id, mutation()).unwrap();
    let resumed = sdk_of(&node, id).unwrap();
    assert_eq!(resumed.credential, opened.credential);
    assert_eq!(resumed.epoch, opened.epoch + 1);
    let script = node.guest.script.lock();
    assert_eq!(script.envd_launches.len(), 2);
    // Each start serves the document, so the daemon reads its sandbox's hash.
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
    assert!(node.engine().core.envd.due_of(&id).is_none());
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
    serve(&node, id);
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

#[test]
fn a_restored_run_whose_daemon_fails_is_kept_closed_with_the_launches_it_took() {
    let node = FakeNode::new();
    let id = sandbox();
    node.engine()
        .create_with_options(node.boot_request(id), envd_start())
        .unwrap();
    let core = &node.engine().core;
    let entry = core.row(&id).unwrap();
    let before = EnvdRun::of(&entry.record).unwrap();
    let (backend, generation) = core.live.filed(&id).unwrap();
    let target = core.target(&entry, backend, generation).unwrap();
    node.guest.script.lock().envd_refuses.push(id);
    let cancel = crate::subsystems::CancelFlag::new();
    let patience = || crate::engine::Patience {
        until: soon(),
        cancel: &cancel,
    };
    let brought = super::bring_up_restored(core, &target, &entry.record, None, patience());
    let brought = brought.unwrap();
    assert!(brought.session.is_none());
    let kept = brought.run;
    assert_eq!(kept.phase, EnvdPhase::Closed);
    assert_eq!(kept.epoch, before.epoch, "the route opens at no new epoch");
    assert_eq!(kept.credential, before.credential);
    assert_eq!(
        kept.launch,
        before.launch + 1,
        "the launch the failure took is kept: the next start is keyed afresh"
    );
    assert_eq!(kept, before.kept_after(&kept));
    let script = node.guest.script.lock();
    let last = &script.envd_launches.last().unwrap().1;
    assert_eq!(
        *last,
        format!("{}:envd:{}", target.execution_id, kept.launch)
    );
    drop(script);
    // A row whose template runs no daemon brings nothing up.
    let plain = sandbox();
    node.engine().create(node.boot_request(plain)).unwrap();
    let entry = core.row(&plain).unwrap();
    let (backend, generation) = core.live.filed(&plain).unwrap();
    let target = core.target(&entry, backend, generation).unwrap();
    let launches = node.guest.script.lock().envd_launches.len();
    let brought = super::bring_up_restored(core, &target, &entry.record, None, patience());
    assert!(brought.is_none());
    assert_eq!(node.guest.script.lock().envd_launches.len(), launches);
}

#[test]
fn an_archived_resume_whose_daemon_fails_keeps_the_sandbox_with_its_route_closed() {
    use crate::Clock as _;
    let node = FakeNode::new();
    let id = sandbox();
    node.engine()
        .create_with_options(node.boot_request(id), envd_start())
        .unwrap();
    let paused = node
        .engine()
        .pause(
            id,
            crate::PauseRequest {
                archived: true,
                ..pause()
            },
        )
        .unwrap();
    let artifact = paused.checkpoint().unwrap();
    for _ in 0..6 {
        node.clock.advance(1_000);
        node.engine().run_chores();
        node.engine().run_archives();
        for status in node.engine().owed_publications().unwrap() {
            node.engine().turn_publication(status.artifact_id).unwrap();
        }
    }
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Ended);
    let mut request = node.boot_request(id);
    request.source = crate::StartSource::Checkpoint {
        artifact_id: artifact,
    };
    request.digest = agentrun_identity::SemanticDigest::of_bytes(b"archived resume");
    node.guest.script.lock().envd_refuses.push(id);
    let restored = node
        .engine()
        .restore_archived(
            request,
            crate::ArchivedLease {
                tenancy: Tenancy(1),
                lease_until_ms: node.clock.now_ms() + 900_000,
                execution: None,
            },
            None,
            envd_start(),
        )
        .unwrap();
    assert_eq!(
        restored.sandbox.state(),
        NodeState::Running,
        "the restore keeps its sandbox"
    );
    let entry = node.engine().core.row(&id).unwrap();
    let run = EnvdRun::of(&entry.record).unwrap();
    assert_eq!(run.phase, EnvdPhase::Closed);
    assert!(run.launch > 0, "the launches the failure took are kept");
    assert!(sdk_of(&node, id).unwrap().credential.is_none());
    // The watch's worker owes it a replacement, which opens the route once the daemon takes
    // its credential.
    let due = node.engine().core.envd.due_of(&id).unwrap();
    assert!(matches!(due.kind, DueKind::Replace), "{due:?}");
    assert_eq!(due.generation, entry.record.execution_generation);
    node.guest.script.lock().envd_refuses.clear();
    serve(&node, id);
    let opened = sdk_of(&node, id).unwrap();
    assert_eq!(opened.credential.as_deref(), Some(run.credential.text()));
    assert_eq!(opened.epoch, run.epoch + 1);
}

#[test]
fn the_daemon_and_the_application_start_beside_each_other() {
    use crate::testing::EnvdStep;
    let start = |timeout_secs: u64| crate::StartOptions {
        start: Some(serde_json::json!({
            "envd": true,
            "argv": ["server"],
            "readiness": {
                "probe": {"kind": "tcp", "port": 80},
                "period_ms": 100,
                "timeout_secs": timeout_secs,
            },
        })),
        ..crate::StartOptions::default()
    };
    let never_ready = |node: &FakeNode| {
        let mut script = node.guest.script.lock();
        script.never_ready.push("server".to_owned());
    };
    // This application answers only once the daemon was initialized: one after the other, the
    // create would fail.
    let node = FakeNode::new();
    let id = sandbox();
    never_ready(&node);
    let script = Arc::clone(&node.guest.script);
    node.guest.at(EnvdStep::Initialized, move || {
        script.lock().never_ready.clear();
    });
    node.engine()
        .create_with_options(node.boot_request(id), start(5))
        .unwrap();
    assert!(sdk_of(&node, id).unwrap().credential.is_some());
    assert_eq!(node.guest.watches_of(id), 1);

    // Both fail: the create says what became of the application, and nothing is left.
    let node = FakeNode::new();
    let id = sandbox();
    never_ready(&node);
    node.guest.script.lock().envd_refuses.push(id);
    let error = node
        .engine()
        .create_with_options(node.boot_request(id), start(1))
        .unwrap_err();
    assert!(error.to_string().contains("readiness"), "{error}");
    assert!(node.host.live().is_empty());
    assert_eq!(node.guest.daemons.lock().sessions, 0);
}

#[test]
fn a_failed_application_does_not_wait_for_the_daemon_s_own_bound() {
    let (gone, vm_ended) = std::sync::mpsc::channel::<()>();
    let started = Instant::now();
    let failed = super::beside(
        // An exchange with a guest that hangs, until its VM ends.
        move || vm_ended.recv_timeout(Duration::from_secs(20)).err(),
        move || {
            drop(gone);
            Err::<(), _>("the application")
        },
    );
    assert_eq!(failed.unwrap_err(), "the application");
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
fn an_application_that_ends_fails_its_create_at_once_and_says_why() {
    let node = FakeNode::new();
    let id = sandbox();
    {
        let mut script = node.guest.script.lock();
        let end = (
            "the application exited 3".to_owned(),
            "no such table: users".to_owned(),
        );
        script.ends_at_once.insert("server".to_owned(), end);
    }
    let start = crate::StartOptions {
        start: Some(serde_json::json!({
            "argv": ["server"],
            "readiness": {
                "probe": {"kind": "tcp", "port": 80},
                "period_ms": 5_000,
                "timeout_secs": 60,
            },
        })),
        ..crate::StartOptions::default()
    };
    let asked = std::time::Instant::now();
    let error = node
        .engine()
        .create_with_options(node.boot_request(id), start)
        .unwrap_err();
    assert!(
        asked.elapsed() < Duration::from_secs(5),
        "it waited for a probe that nothing answers"
    );
    assert!(error.to_string().contains("exited 3"), "{error}");
    // What the application wrote is its tenant's: who asked is told, and no log reads it.
    assert!(!format!("{error} {error:?}").contains("no such table"));
    let told = agentrun_error::ErrorExt::public_detail(&error).unwrap();
    assert!(
        told.contains("exited 3") && told.contains("no such table"),
        "{told}"
    );
    assert!(node.host.live().is_empty());
}
