//! The SDK daemon of a sandbox whose template's start runs it (`envd: true`): its credential,
//! the document the guest's metadata address answers it with, its named start, its
//! initialization and the SDK route a ready daemon opens; the bring-up a start runs, and the
//! watch that replaces a daemon that ended while its sandbox runs.
//!
//! - The run ([`EnvdRun`]) is the row's `envd` section: the port, the credential (32 random
//!   bytes as 64 hexadecimal characters, minted when the row is made and kept across resumes and
//!   rollbacks), the launch the last start was keyed by, the epoch of the SDK route and its
//!   phase. Its credential leaves the node only for the guest and the owner's SDK route: it
//!   never prints.
//! - A bring-up holds one session with the guest's agent: it serves the metadata document,
//!   starts the daemon by name (which finds the one a restored guest already runs), and posts
//!   `/init` until it answers `204` within 10 s, or until it ends. The run is then `ready` at its
//!   next epoch, which opens the route, and the session goes on as the daemon's watch.
//! - An initialization carries the sandbox's whole map of variables: the one a start delivered,
//!   else the one the guest's agent holds. A daemon whose variables are not known gets no open
//!   route. A live update initializes a ready daemon again with the complete map, after the
//!   agent took it.
//! - A create whose daemon does not come up fails. A restored run keeps its sandbox with the
//!   route closed and leaves the replacement to the watch.
//! - [`releases`] names the daemons this node was tested with, and admits a start that asks for
//!   one.
//! - [`watches`] holds what is due of the daemons, and [`replace`] does it.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_guest_wire::boot::{ENVD_PATH, SDK_CGROUP, TOOLS_MOUNT};
use agentrun_guest_wire::operations::{
    ExecRequest, HttpLivenessProbe, Liveness, LivenessProbe, RestartPolicy, Supervision,
};
use agentrun_identity::{ExecutionId, SandboxId};
use agentrun_node_channel::net::v1 as wire;
use agentrun_node_store::SandboxRecord;
use agentrun_vmm_driver::Driver;
use serde::{Deserialize, Serialize};

use crate::engine::haste::unless;
use crate::engine::{Core, Patience, section};
use crate::error::{EngineError, EnvdNotReadySnafu, EnvdRefusedSnafu, Result};
use crate::metrics::{EnvdPart, EnvdStart, EnvdTimed, METRICS};
use crate::subsystems::{
    EnvdInit, EnvdLaunch, EnvdSession, EnvironmentDelivery, GuestAgent, GuestEnvironment,
    GuestError, GuestTarget, HttpAnswer,
};

mod captured;
mod command;
mod releases;
mod replace;
mod watches;

pub use agentrun_guest_wire::boot::{ENVD_NAME, SDK_PORT};
pub use captured::CapturedEnvd;
pub(crate) use captured::still_up;
pub use command::CommandAnswer;
pub(crate) use command::{ANSWER_MAX, answer_of, check_command, start_request};
pub(crate) use releases::admit;
pub use releases::{QUALIFIED_DAEMONS, check_release};
pub(crate) use replace::after_running;
#[cfg(test)]
pub use watches::DueKind;
pub use watches::{EnvdWatches, WORKERS};

/// The `PATH` the daemon starts with, which it gives the SDK's processes that name none.
const BASE_PATH: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";

/// The daemon's OOM score adjustment: the guest's kernel ends a workload process first.
const ENVD_OOM_SCORE_ADJ: i32 = -900;

/// The daemon's liveness: a `GET /health` every 10 s, the first 10 s after its start, each
/// within 2 s, ending it after 3 failures in a row.
const LIVENESS_PERIOD_MS: u32 = 10_000;
const LIVENESS_TIMEOUT_MS: u32 = 2_000;
const LIVENESS_FAILURES: u32 = 3;

/// How long an initialization is retried until the daemon answers it.
const INIT_BUDGET: Duration = Duration::from_secs(10);

/// The pause between two tries of an initialization the daemon did not answer.
const INIT_RETRY: Duration = Duration::from_millis(100);

/// The bound of one start's exchanges.
const LAUNCH_BOUND: Duration = Duration::from_secs(5);

/// How many starts one bring-up makes of a daemon that ends before its attach.
const MAX_START_ATTEMPTS: usize = 3;

/// The bytes of a credential.
const CREDENTIAL_BYTES: usize = 32;

/// A daemon's credential: 64 lowercase hexadecimal characters. It never prints.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EnvdCredential(String);

impl EnvdCredential {
    /// A fresh credential of 32 random bytes, for `sandbox`.
    pub fn mint(sandbox: SandboxId) -> Result<Self> {
        use ring::rand::SecureRandom as _;
        let mut bytes = [0u8; CREDENTIAL_BYTES];
        ring::rand::SystemRandom::new()
            .fill(&mut bytes)
            .map_err(|_| {
                EnvdNotReadySnafu {
                    sandbox,
                    reason: "the host's random source gave no credential".to_owned(),
                }
                .build()
            })?;
        Ok(EnvdCredential(lower_hex(&bytes)))
    }

    /// The credential's text, as the daemon and the owner's route take it.
    pub fn text(&self) -> &str {
        &self.0
    }

    /// The lowercase hexadecimal SHA-512 of the credential's text: what the metadata document
    /// answers, against which a restored daemon takes a credential it never held.
    pub fn hash(&self) -> String {
        use sha2::Digest as _;
        lower_hex(&sha2::Sha512::digest(self.0.as_bytes()))
    }
}

impl fmt::Debug for EnvdCredential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("EnvdCredential(..)")
    }
}

/// Where a daemon's run stands, which says whether its route is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnvdPhase {
    /// Minted with its row; no daemon took the credential yet. The route is closed.
    Starting,
    /// The daemon answered its initialization: the route is open at the run's epoch.
    Ready,
    /// The daemon ended or did not come up: the route is closed until a replacement is ready.
    Closed,
}

/// What a template's start gives its SDK daemon.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EnvdDefaults {
    /// The template's user, the daemon's default.
    pub user: Option<String>,
    /// The template's directory, the daemon's default.
    pub workdir: Option<String>,
}

/// The SDK daemon's run, as the row's `envd` section holds it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnvdRun {
    /// The daemon's port in the guest.
    pub port: u16,
    /// The credential the daemon is initialized with.
    pub credential: EnvdCredential,
    /// The launch the last start was keyed by; each start of a run takes the next.
    #[serde(default)]
    pub launch: u32,
    /// The route's epoch: one more for each daemon that became ready.
    #[serde(default)]
    pub epoch: u64,
    /// Where the run stands.
    pub phase: EnvdPhase,
    /// The daemon's execution in the guest, once one ran.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution: Option<u64>,
    /// The template's user, the daemon's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    /// The template's directory, the daemon's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workdir: Option<String>,
}

impl fmt::Debug for EnvdRun {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EnvdRun")
            .field("port", &self.port)
            .field("launch", &self.launch)
            .field("epoch", &self.epoch)
            .field("phase", &self.phase)
            .field("execution", &self.execution)
            .finish_non_exhaustive()
    }
}

/// Whether a start in the template start's shape asks for the daemon (`envd: true`).
pub(crate) fn asked(start: Option<&serde_json::Value>) -> bool {
    start.and_then(|start| start.get("envd")) == Some(&serde_json::Value::Bool(true))
}

impl EnvdRun {
    /// The run a start in the template start's shape asks for: a fresh credential where it
    /// sets `envd: true`, with its user and directory; none otherwise.
    pub fn for_start(
        sandbox: SandboxId,
        start: Option<&serde_json::Value>,
    ) -> Result<Option<Self>> {
        let Some(start) = start.filter(|start| asked(Some(start))) else {
            return Ok(None);
        };
        let text = |field: &str| {
            start
                .get(field)
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        };
        let defaults = EnvdDefaults {
            user: text("user"),
            workdir: text("cwd"),
        };
        Self::fresh(sandbox, defaults).map(Some)
    }

    /// A run that no daemon took yet, with a fresh credential.
    pub(crate) fn fresh(sandbox: SandboxId, defaults: EnvdDefaults) -> Result<Self> {
        Ok(EnvdRun {
            port: SDK_PORT,
            credential: EnvdCredential::mint(sandbox)?,
            launch: 0,
            epoch: 0,
            phase: EnvdPhase::Starting,
            execution: None,
            user: defaults.user,
            workdir: defaults.workdir,
        })
    }

    /// What the daemon runs with that is its template's.
    pub fn defaults(&self) -> EnvdDefaults {
        EnvdDefaults {
            user: self.user.clone(),
            workdir: self.workdir.clone(),
        }
    }

    /// The run a row records; none for a row whose template runs no daemon, or whose section
    /// this build cannot read ([`sdk_route`] keeps the port of the latter closed).
    pub fn of(record: &SandboxRecord) -> Option<Self> {
        record.envd.as_ref()?.decode().ok()
    }

    /// Records the run in a row.
    pub(crate) fn write(&self, record: &mut SandboxRecord) -> Result<()> {
        record.envd = section(self)?.map(agentrun_node_store::SecretSection::from);
        Ok(())
    }

    /// Whether the route is open.
    pub fn is_ready(&self) -> bool {
        self.phase == EnvdPhase::Ready
    }

    /// The run with its route closed, at the same epoch.
    fn closed(&self) -> Self {
        EnvdRun {
            phase: EnvdPhase::Closed,
            ..self.clone()
        }
    }

    /// What a bring-up of this run that failed leaves while its sandbox is kept: the route
    /// closed at the epoch it had, with the launches `tried` took, so the next start is keyed
    /// afresh.
    pub(crate) fn kept_after(&self, tried: &EnvdRun) -> Self {
        EnvdRun {
            launch: tried.launch,
            ..self.closed()
        }
    }
}

/// The document the guest's metadata address answers the daemon with: the sandbox, its template
/// and the credential's hash; `address`, where the daemon would ship its logs, is empty.
pub fn metadata_document(instance_id: &str, env_id: &str, credential: &EnvdCredential) -> String {
    serde_json::json!({
        "instanceID": instance_id,
        "envID": env_id,
        "address": "",
        "accessTokenHash": credential.hash(),
    })
    .to_string()
}

/// The daemon's start: by name, through the tools' shell, its output dropped, on two threads with
/// the base `PATH`, a low OOM score, an HTTP liveness and no restart (the node replaces it).
pub fn launch_request() -> ExecRequest {
    ExecRequest {
        argv: vec![
            format!("{TOOLS_MOUNT}/bin/sh"),
            "-c".to_owned(),
            // It moves itself into its cgroup first; where the guest's programs see none, it runs
            // on. A cgroup root that is no cgroup file system keeps the daemon from managing any:
            // it would write its own limits into the workload's group, which a resize of the guest
            // then leaves behind, and run terminals outside of it.
            format!(
                "{{ echo $$ >{SDK_CGROUP}/cgroup.procs; }} 2>/dev/null; \
                 exec {ENVD_PATH} -port {SDK_PORT} -cgroup-root {TOOLS_MOUNT} >/dev/null"
            ),
        ],
        cwd: None,
        // Its commands get none of these but the path. Two threads run it: an idle daemon is
        // smaller by a quarter, and with one a large file would keep its liveness waiting.
        env: Some(BTreeMap::from([
            ("GOMAXPROCS".to_owned(), "2".to_owned()),
            ("PATH".to_owned(), BASE_PATH.to_owned()),
        ])),
        run_as: None,
        confinement: None,
        name: Some(ENVD_NAME.to_owned()),
        supervision: Some(Supervision {
            liveness: Some(Liveness {
                probe: LivenessProbe::Http(HttpLivenessProbe {
                    port: u32::from(SDK_PORT),
                    path: "/health".to_owned(),
                }),
                period_ms: LIVENESS_PERIOD_MS,
                timeout_ms: LIVENESS_TIMEOUT_MS,
                failure_threshold: LIVENESS_FAILURES,
                initial_delay_ms: Some(LIVENESS_PERIOD_MS),
            }),
            restart: Some(RestartPolicy::Never),
        }),
        whole_tree: None,
        oom_score_adj: Some(ENVD_OOM_SCORE_ADJ),
        output_window: None,
    }
}

/// The body of the daemon's initialization: the credential, the template's user and directory,
/// and the sandbox's whole map of variables, unless the daemon keeps the one it holds; never a
/// timestamp, which the daemon would compare to the last it took and skip the whole
/// initialization for if older.
pub fn init_body(run: &EnvdRun, defaults: Option<&BTreeMap<String, String>>) -> String {
    let mut body = serde_json::Map::new();
    body.insert(
        "accessToken".to_owned(),
        serde_json::Value::from(run.credential.text()),
    );
    if let Some(user) = &run.user {
        body.insert(
            "defaultUser".to_owned(),
            serde_json::Value::from(user.as_str()),
        );
    }
    if let Some(workdir) = &run.workdir {
        body.insert(
            "defaultWorkdir".to_owned(),
            serde_json::Value::from(workdir.as_str()),
        );
    }
    // Sent even when empty: the daemon keeps the map it holds where the key is absent.
    if let Some(defaults) = defaults {
        let vars = defaults
            .iter()
            .map(|(name, value)| (name.clone(), serde_json::Value::from(value.as_str())))
            .collect();
        body.insert("envVars".to_owned(), serde_json::Value::Object(vars));
    }
    serde_json::Value::Object(body).to_string()
}

/// The key of a start in the run `execution`: one per launch, so a retried exchange is answered
/// as it was and the next launch starts afresh. No other run of the sandbox, on this node or on
/// one before it, ever used it.
fn launch_key(execution: ExecutionId, launch: u32) -> String {
    format!("{execution}:envd:{launch}")
}

/// The SDK route a row's run gives its owner: open with the credential while the daemon is
/// ready, closed otherwise; none for a row whose template runs no daemon. A section that cannot
/// be read is a daemon all the same: its port stays closed, and is no port like the others.
pub fn sdk_route(record: &SandboxRecord) -> Option<wire::SdkRoute> {
    let section = record.envd.as_ref()?;
    let run: EnvdRun = match section.decode() {
        Ok(run) => run,
        Err(error) => {
            tracing::warn!(%error, "a sandbox's SDK daemon is recorded in a form this build does not read: its route stays closed");
            return Some(wire::SdkRoute {
                port: u32::from(SDK_PORT),
                epoch: 0,
                credential: None,
            });
        }
    };
    Some(wire::SdkRoute {
        port: u32::from(run.port),
        epoch: run.epoch,
        credential: run.is_ready().then(|| run.credential.text().to_owned()),
    })
}

/// The variables a bring-up initializes the daemon with.
#[derive(Clone, Copy, Debug)]
pub enum Defaults<'a> {
    /// The whole map the start delivered to the guest.
    Given(&'a BTreeMap<String, String>),
    /// The map the guest's agent holds, read once the daemon runs.
    Held {
        /// The execution of a daemon that holds this map already: it came out of one memory with
        /// the agent, had missed nothing, and no start delivered anything since. Where the start
        /// finds this one running, nothing is read or sent.
        complete: Option<u64>,
    },
}

/// What a bring-up is asked for.
#[derive(Clone, Copy, Debug)]
pub struct BringUp<'a> {
    /// The template the run started from, as the metadata document names it.
    pub template: &'a str,
    /// The variables.
    pub defaults: Defaults<'a>,
    /// What it is brought up for.
    pub start: EnvdStart,
    /// Whether no start of this run was ever asked before. The agent may answer any other start
    /// from its memory.
    pub fresh: bool,
    /// When it is given up.
    pub deadline: Instant,
}

impl BringUp<'_> {
    /// Records the time since `from` as `phase` of this bring-up.
    fn timed(&self, phase: EnvdPart, from: Instant) {
        let start = self.start;
        METRICS
            .envd_phase_seconds
            .with(EnvdTimed { phase, start })
            .observe_duration(from.elapsed());
    }
}

/// A daemon that a bring-up left ready.
pub struct Up {
    /// The session that watches it from its start on.
    pub session: Box<dyn EnvdSession>,
    /// The epoch and the revision of the variables that were read for it.
    pub given: Option<(String, u64)>,
}

impl fmt::Debug for Up {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Up")
            .field("given", &self.given)
            .finish_non_exhaustive()
    }
}

fn not_ready(sandbox: SandboxId, reason: String) -> EngineError {
    EnvdNotReadySnafu { sandbox, reason }.build()
}

/// The time left until `deadline`, of at most `most`; an error once none is.
fn left(sandbox: SandboxId, deadline: Instant, most: Duration) -> Result<Duration> {
    let left = deadline.saturating_duration_since(Instant::now()).min(most);
    if left.is_zero() {
        return Err(not_ready(sandbox, "its time is over".to_owned()));
    }
    Ok(left)
}

/// Brings up the daemon of `run` in the guest `target` names: the metadata document served, the
/// daemon started or found by name, then initialized. On success the run is ready at its next
/// epoch; on failure it is as it was but for the launches it took. A session that breaks on the
/// way is opened once more, and the start asked again under its key: the agent remembers it.
pub fn bring_up(
    guest: &dyn GuestAgent,
    target: &GuestTarget,
    run: &mut EnvdRun,
    ask: &BringUp<'_>,
) -> Result<Up> {
    let sandbox = target.sandbox_id;
    let failed = |what: &str, error: GuestError| not_ready(sandbox, format!("{what}: {error}"));
    let open = || -> Result<Box<dyn EnvdSession>> {
        guest
            .open_envd(target, left(sandbox, ask.deadline, LAUNCH_BOUND)?)
            .map_err(|error| failed("its session", error))
    };
    let document = metadata_document(&sandbox.to_string(), ask.template, &run.credential);
    let request = launch_request();
    let mut session = open()?;
    let mut broken = false;
    let mut again = !ask.fresh;
    let mut launch = run.launch.saturating_add(1);
    let mut ended = Vec::new();
    while ended.len() < MAX_START_ATTEMPTS {
        run.launch = launch;
        METRICS.envd_starts_total.inc();
        let asked = Instant::now();
        let launched = session.launch(
            &launch_key(target.execution_id, launch),
            again,
            &document,
            &request,
            left(sandbox, ask.deadline, LAUNCH_BOUND)?,
        );
        let said = match launched {
            Ok(EnvdLaunch::Running { execution, started }) => {
                ask.timed(EnvdPart::Launch, asked);
                run.execution = Some(execution);
                let found = (!started).then_some(execution);
                let variables = variables_of(session.as_mut(), sandbox, found, ask)?;
                let body = init_body(run, variables.map(ask.defaults));
                let posted = Instant::now();
                match initialize(session.as_mut(), sandbox, run.port, &body, ask.deadline)? {
                    EnvdInit::Answered(_) => {
                        ask.timed(EnvdPart::Init, posted);
                        run.phase = EnvdPhase::Ready;
                        run.epoch = run.epoch.saturating_add(1);
                        return Ok(Up {
                            session,
                            given: variables.version(),
                        });
                    }
                    EnvdInit::Ended(said) => Some(said),
                    EnvdInit::Lost => None,
                }
            }
            // Ended a moment after the agent answered: the next launch starts it again.
            Ok(EnvdLaunch::Ended) => Some(String::new()),
            Err(GuestError::Unanswered { reason }) if broken => {
                return Err(not_ready(sandbox, format!("its start: {reason}")));
            }
            Err(GuestError::Unanswered { .. }) => None,
            Err(error) => return Err(failed("its start", error)),
        };
        match said {
            Some(said) => {
                ended.push(said);
                launch = launch.saturating_add(1);
                again = !ask.fresh;
            }
            None if broken => {
                return Err(not_ready(sandbox, "its session broke twice".to_owned()));
            }
            None => {
                broken = true;
                again = true;
                session = open()?;
            }
        }
    }
    let said = ended.into_iter().rfind(|said| !said.trim().is_empty());
    Err(not_ready(
        sandbox,
        match said {
            Some(said) => format!(
                "no daemon stayed up through {MAX_START_ATTEMPTS} starts; the last said: {}",
                said.trim()
            ),
            None => format!("no daemon stayed up through {MAX_START_ATTEMPTS} starts"),
        },
    ))
}

/// [`bring_up`] in a start, which is not waited for once `cut` says that the start was cancelled.
/// Answers the run as the bring-up left it, or as it was where it was cut.
pub(crate) fn bring_up_unless(
    guest: &Arc<dyn GuestAgent>,
    target: &GuestTarget,
    run: &EnvdRun,
    ask: &BringUp<'_>,
    cut: &dyn Fn() -> bool,
) -> (EnvdRun, Result<Up>) {
    let (guest, asked, mut tried) = (Arc::clone(guest), target.clone(), run.clone());
    let template = ask.template.to_owned();
    let (given, complete) = match ask.defaults {
        Defaults::Given(map) => (Some(map.clone()), None),
        Defaults::Held { complete } => (None, complete),
    };
    let BringUp {
        start,
        fresh,
        deadline,
        ..
    } = *ask;
    let brought = unless(&target.sandbox_id, cut, move || {
        let held = Defaults::Held { complete };
        let ask = BringUp {
            template: &template,
            defaults: given.as_ref().map_or(held, Defaults::Given),
            start,
            fresh,
            deadline,
        };
        let up = bring_up(guest.as_ref(), &asked, &mut tried, &ask);
        (tried, up)
    });
    brought.unwrap_or_else(|| {
        let error = not_ready(target.sandbox_id, "its start was cancelled".to_owned());
        (run.clone(), Err(error))
    })
}

/// The variables of one initialization.
enum Variables {
    /// The map the start delivered.
    Given,
    /// The map the guest's agent holds.
    Read(GuestEnvironment),
    /// None are sent: the daemon keeps its own.
    Kept,
}

impl Variables {
    fn map<'a>(&'a self, defaults: Defaults<'a>) -> Option<&'a BTreeMap<String, String>> {
        match (self, defaults) {
            (Variables::Read(held), _) => Some(&held.entries),
            (Variables::Given, Defaults::Given(map)) => Some(map),
            _ => None,
        }
    }

    fn version(self) -> Option<(String, u64)> {
        match self {
            Variables::Read(held) => Some((held.epoch, held.revision)),
            _ => None,
        }
    }
}

/// The variables to initialize the daemon of `session` with, whose execution is `found` where
/// the guest already ran it; an error where nobody can say whether what it holds is right.
fn variables_of(
    session: &mut dyn EnvdSession,
    sandbox: SandboxId,
    found: Option<u64>,
    ask: &BringUp<'_>,
) -> Result<Variables> {
    let Defaults::Held { complete } = ask.defaults else {
        return Ok(Variables::Given);
    };
    if found.is_some() && found == complete {
        return Ok(Variables::Kept);
    }
    let asked = Instant::now();
    session
        .environment(left(sandbox, ask.deadline, LAUNCH_BOUND)?)
        .inspect(|_| ask.timed(EnvdPart::Defaults, asked))
        .map(Variables::Read)
        .map_err(|error| {
            not_ready(
                sandbox,
                format!("the guest's variables were not read for it: {error}"),
            )
        })
}

/// Posts `body` until the daemon answers it with `204`, for up to 10 s within `deadline`: then
/// the answer, or how the wait for one ended. Another status fails at once, with the status and
/// the start of the body.
fn initialize(
    session: &mut dyn EnvdSession,
    sandbox: SandboxId,
    port: u16,
    body: &str,
    deadline: Instant,
) -> Result<EnvdInit> {
    initialize_until(sandbox, deadline, |bound| {
        session.initialize(port, body, bound)
    })
}

fn initialize_until(
    sandbox: SandboxId,
    deadline: Instant,
    mut post: impl FnMut(Duration) -> std::result::Result<EnvdInit, GuestError>,
) -> Result<EnvdInit> {
    let until = deadline.min(Instant::now() + INIT_BUDGET);
    let mut last = String::from("no try ran");
    loop {
        let bound = until.saturating_duration_since(Instant::now());
        if bound.is_zero() {
            return Err(not_ready(
                sandbox,
                format!("its initialization was not answered in time: {last}"),
            ));
        }
        METRICS.envd_init_tries_total.inc();
        match post(bound) {
            Ok(EnvdInit::Answered(HttpAnswer { status, excerpt })) if status != 204 => {
                return EnvdRefusedSnafu {
                    sandbox,
                    status,
                    excerpt,
                }
                .fail();
            }
            Ok(answered) => return Ok(answered),
            Err(GuestError::Unanswered { reason }) => {
                last = reason;
                std::thread::sleep(INIT_RETRY.min(until.saturating_duration_since(Instant::now())));
            }
            Err(error) => {
                return Err(not_ready(sandbox, format!("its initialization: {error}")));
            }
        }
    }
}

/// Initializes a daemon that runs with `defaults`, the whole map it is to hold.
fn initialize_running(
    guest: &dyn GuestAgent,
    target: &GuestTarget,
    run: &EnvdRun,
    defaults: &BTreeMap<String, String>,
    deadline: Instant,
) -> Result<()> {
    let body = init_body(run, Some(defaults));
    initialize_until(target.sandbox_id, deadline, |bound| {
        guest
            .initialize_envd(target, run.port, &body, bound)
            .map(EnvdInit::Answered)
    })?;
    Ok(())
}

/// Reads the guest's variables and initializes the daemon of `run`, which runs, with them;
/// answers their epoch and their revision.
fn initialize_again(
    guest: &dyn GuestAgent,
    target: &GuestTarget,
    run: &EnvdRun,
    deadline: Instant,
) -> Result<(String, u64)> {
    // A key of its own for each read: the agent answers a repeated one from its memory, with the
    // map of then.
    let key = format!("envd:read:{}", agentrun_identity::OperationId::new_create());
    let held = guest
        .set_environment(
            target,
            &key,
            &EnvironmentDelivery::read(),
            deadline.min(Instant::now() + LAUNCH_BOUND),
        )
        .map_err(|error| {
            not_ready(
                target.sandbox_id,
                format!("the guest's variables were not read for it: {error}"),
            )
        })?;
    initialize_running(guest, target, run, &held.entries, deadline)?;
    Ok((held.epoch, held.revision))
}

/// What became of an environment update at the sandbox's SDK daemon.
#[derive(Debug)]
pub(crate) enum Delivery {
    /// The sandbox runs none.
    NoDaemon,
    /// Its route is closed: the daemon that opens it takes the whole map first.
    Pending,
    /// The ready daemon took it.
    Taken,
    /// The ready daemon did not take it.
    Refused(Box<EngineError>),
}

/// Initializes the ready daemon of `record`'s run again with `defaults`, the complete map the
/// agent holds, before `deadline`.
pub(crate) fn deliver_defaults(
    guest: &dyn GuestAgent,
    target: &GuestTarget,
    record: &SandboxRecord,
    defaults: &BTreeMap<String, String>,
    deadline: Instant,
) -> Delivery {
    if record.envd.is_none() {
        return Delivery::NoDaemon;
    }
    let Some(run) = EnvdRun::of(record).filter(EnvdRun::is_ready) else {
        return Delivery::Pending;
    };
    match initialize_running(guest, target, &run, defaults, deadline) {
        Ok(()) => Delivery::Taken,
        Err(error) => Delivery::Refused(Box::new(error)),
    }
}

/// The run of `record` with its route closed and its daemon due for a replacement: what a
/// daemon that did not take the defaults its sandbox was given leaves.
pub(crate) fn closed_run(record: &SandboxRecord) -> Option<EnvdRun> {
    EnvdRun::of(record).map(|run| run.closed())
}

/// The lowercase hexadecimal text of `bytes`.
fn lower_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut out, byte| {
            let _ = write!(out, "{byte:02x}");
            out
        })
}

/// The template a row's run started from, as the metadata document names it.
fn template_of(record: &SandboxRecord) -> &str {
    record.start.template_version.as_deref().unwrap_or_default()
}

/// The bound of a bring-up the node makes outside a create: a start and its initialization.
pub(crate) fn replacement_deadline() -> Instant {
    Instant::now() + LAUNCH_BOUND + INIT_BUDGET
}

/// What a start's bring-up leaves for its running commit: the run the row records and, where its
/// daemon came up, the session it is watched on.
pub(crate) struct Brought {
    /// The run.
    pub run: EnvdRun,
    /// The session.
    pub session: Option<Box<dyn EnvdSession>>,
}

/// Runs `application` and, on a thread of its own beside it, `daemon`: the two need nothing of
/// each other, so the start takes as long as the slower one. An application that fails ends its
/// VM before it returns: the daemon's exchanges with the guest break then, and its error is not
/// heard. Without a thread the two run one after the other.
pub(crate) fn beside<A, E, B: Send>(
    daemon: impl FnOnce() -> Option<B> + Send,
    application: impl FnOnce() -> std::result::Result<A, E>,
) -> std::result::Result<(A, Option<B>), E> {
    let waiting = parking_lot::Mutex::new(Some(daemon));
    let bring_up = || {
        let daemon = waiting.lock().take();
        daemon.and_then(|daemon| daemon())
    };
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new()
            .name("envd-start".to_owned())
            .spawn_scoped(scope, bring_up);
        let applied = application()?;
        let brought = match thread {
            Ok(thread) => thread
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
            Err(error) => {
                tracing::debug!(%error, "no thread to bring the SDK daemon up beside the application");
                bring_up()
            }
        };
        Ok((applied, brought))
    })
}

/// Brings up the daemon of a restored run (a resume, a rollback, a boot over a checkpoint's
/// disks) before its running commit: ready at its next epoch, or closed, the sandbox kept, with
/// a replacement due once the row commits. A start that is cancelled does not wait for it: the run
/// is committed, and whoever cancelled it ends what runs.
pub(crate) fn bring_up_restored<D: Driver + 'static>(
    core: &Core<D>,
    target: &GuestTarget,
    record: &SandboxRecord,
    defaults: Option<&BTreeMap<String, String>>,
    patience: Patience<'_>,
) -> Option<Brought> {
    let before = EnvdRun::of(record)?;
    let ask = BringUp {
        template: template_of(record),
        // A restored guest's defaults are the map its memory kept, which its agent holds.
        defaults: defaults.map_or(Defaults::Held { complete: None }, Defaults::Given),
        start: EnvdStart::Resume,
        // A recovery may finish a restore whose bring-up another process began.
        fresh: false,
        deadline: patience.until.min(replacement_deadline()),
    };
    let cut = || patience.cancel.is_cancelled();
    let (run, up) = bring_up_unless(&core.guest, target, &before, &ask, &cut);
    Some(match up {
        Ok(up) => Brought {
            run,
            session: Some(up.session),
        },
        Err(error) => {
            tracing::warn!(sandbox = %target.sandbox_id, %error, "a restored run's SDK daemon did not come up: its route stays closed");
            Brought {
                run: before.kept_after(&run),
                session: None,
            }
        }
    })
}

#[cfg(test)]
#[path = "envd.test.rs"]
mod tests;
