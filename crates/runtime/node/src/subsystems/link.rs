//! The guest seam over the agent link: each call dials the guest's agent through the VMM's
//! hybrid vsock socket, runs the handshake, and asks its one request. The engine's calls are
//! synchronous and run on blocking threads of the process's runtime; this adapter waits for the
//! link's futures on that runtime, so it must never be called from an async task.

use std::fmt;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_agent_link::{
    AgentLink, Connected, Error as LinkError, LinkConfig, ServiceBinding, ServiceBound, VsockTarget,
};
use agentrun_guest_wire::handshake::SERVICE_RETRY_GAP;
use agentrun_guest_wire::operations::{
    AgentRequest, AgentResponse, ApplicationStatus, EnvironmentApplyMode, ExpiryHookAbort,
    HoldWorkloadRequest, HookFailure, HookOutcome as WireOutcome, HookPoint as WirePoint,
    HookReason, QuiesceGuestRequest, ReleaseWorkloadRequest, RestartApplicationRequest,
    RunHookRequest, SetEnvironmentRequest, SetMemoryGuardRequest, SetOnlineMemoryRequest,
    SetOnlineVcpusRequest, ThawGuestRequest,
};
use agentrun_guest_wire::{Hello, HelloAck, IdempotencyKey, ReclaimGuestRequest, ReclaimStep};
use tokio::runtime::Handle;

use crate::metrics::{HookEnd, HookRun, METRICS, PHASES, PhaseLabel};
use crate::subsystems::guest::STDERR_KEPT;
use crate::subsystems::{
    ApplicationRestart, CancelFlag, CommandEnd, EnvdInit, EnvdLaunch, EnvdSession, EnvdWatchEnd,
    EnvironmentDelivery, EnvironmentMode, GuestAgent, GuestApplication, GuestEnvironment,
    GuestError, GuestHello, GuestTarget, HookOutcome, HookPoint, HttpAnswer,
};

/// How long a command ended past its bound has to report its end.
const COMMAND_END_WAIT: Duration = Duration::from_secs(1);

/// The longest step budget of a guest reclaim the agent wire takes.
const STEP_BUDGET_MAX_MS: u32 = 60_000;

/// The exchange of a workload's hold, beside the budget the guest has for the hold itself.
const HOLD_EXCHANGE: Duration = Duration::from_secs(5);

/// The shed of a guest's memory before a capture: `steps`, each within `budget`; the wire bounds a
/// step to 1 ms to 60 s.
fn reclaim_request(
    generation: u64,
    steps: &[ReclaimStep],
    budget: Duration,
) -> ReclaimGuestRequest {
    ReclaimGuestRequest {
        generation,
        steps: steps.to_vec(),
        step_budget_ms: u32::try_from(budget.as_millis())
            .unwrap_or(STEP_BUDGET_MAX_MS)
            .clamp(1, STEP_BUDGET_MAX_MS),
        trim_round: None,
    }
}

/// The guest seam over the agent link.
#[derive(Clone)]
pub struct LinkedGuest {
    runtime: Handle,
    config: LinkConfig,
}

impl fmt::Debug for LinkedGuest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LinkedGuest")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

impl LinkedGuest {
    /// The seam over links of `config`, waiting on `runtime`.
    pub fn new(runtime: Handle, config: LinkConfig) -> Self {
        LinkedGuest { runtime, config }
    }

    fn link(&self, target: &GuestTarget) -> AgentLink {
        self.link_of(target, self.config)
    }

    fn link_of(&self, target: &GuestTarget, config: LinkConfig) -> AgentLink {
        let socket = target.vsock.clone();
        AgentLink::new(VsockTarget::Hybrid { socket }, config)
    }

    /// Dials and handshakes once, within `bound`.
    fn connect(&self, target: &GuestTarget, bound: Duration) -> Result<Connected, GuestError> {
        self.connect_with(target, &Hello::fresh(), bound)
    }

    /// Dials and says `hello` once, within `bound`.
    fn connect_with(
        &self,
        target: &GuestTarget,
        hello: &Hello,
        bound: Duration,
    ) -> Result<Connected, GuestError> {
        let link = self.link(target);
        let deadline = tokio::time::Instant::now() + bound;
        self.runtime
            .block_on(link.wait_ready(hello, deadline))
            .map_err(classify)
    }

    /// Sends the HTTP `request`, which closes its connection, to the daemon on the guest's `port`
    /// and answers its status and at most `most` characters of its body; `what` names the
    /// exchange in an error.
    async fn ask_port(
        &self,
        target: &GuestTarget,
        port: u16,
        request: &str,
        what: &str,
        most: usize,
        bound: Duration,
    ) -> Result<HttpAnswer, GuestError> {
        let enough =
            |answer: &[u8]| answer.len() >= HTTP_ANSWER_MAX || answer_complete(answer, most);
        let answer = self
            .converse(target, port, request.as_bytes(), what, enough, bound)
            .await?;
        http_answer(&answer, most).ok_or_else(|| GuestError::Unanswered {
            reason: format!("the daemon's answer to its {what} is no HTTP answer"),
        })
    }

    /// Sends `request` to the daemon on the guest's `port` through the agent's forward, and
    /// answers the bytes that came back until they were `enough` or the daemon closed.
    async fn converse(
        &self,
        target: &GuestTarget,
        port: u16,
        request: &[u8],
        what: &str,
        enough: impl Fn(&[u8]) -> bool,
        bound: Duration,
    ) -> Result<Vec<u8>, GuestError> {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let link = self.link(target);
        let failed = |reason: String| GuestError::Unanswered { reason };
        // The forward waits inside the guest for the port to accept, within the bound.
        let prelude = agentrun_guest_wire::ForwardPrelude {
            port,
            wait_ms: Some(millis_u32(bound).min(agentrun_guest_wire::forward::MAX_WAIT_MS)),
        };
        let exchanged = tokio::time::timeout(bound, async {
            // One write takes the dial and the request into the guest.
            let mut stream = link.forward_early(prelude).await.map_err(classify)?;
            stream
                .write_all(request)
                .await
                .map_err(|error| failed(format!("the daemon's {what} was not sent: {error}")))?;
            let mut answer = Vec::with_capacity(512);
            let mut buffer = [0u8; 512];
            while !enough(&answer) {
                match stream.read(&mut buffer).await {
                    Ok(0) => break,
                    Ok(read) => answer.extend_from_slice(&buffer[..read]),
                    Err(error) if answer.is_empty() => {
                        return Err(failed(format!(
                            "the daemon did not answer its {what}: {error}"
                        )));
                    }
                    Err(_) => break,
                }
            }
            Ok(answer)
        })
        .await;
        exchanged.unwrap_or_else(|_| Err(failed(format!("the daemon's {what} ran past its bound"))))
    }

    /// Asks one request of the agent within `bound`.
    fn ask(
        &self,
        target: &GuestTarget,
        key: &str,
        request: AgentRequest,
        bound: Duration,
    ) -> Result<AgentResponse, GuestError> {
        let started = Instant::now();
        let connected = self.connect(target, bound)?;
        let key =
            IdempotencyKey::try_from(key.to_owned()).map_err(|reason| GuestError::Unanswered {
                reason: format!("the request's key is refused: {reason}"),
            })?;
        let left = bound.saturating_sub(started.elapsed());
        let deadline = tokio::time::Instant::now() + left;
        let session = connected.session;
        let answer = self
            .runtime
            .block_on(async { session.request(key, request, deadline).await });
        session.close();
        answer.map(|answer| answer.response).map_err(classify)
    }
}

/// A link's error as the engine judges it: a request the agent's wire cannot carry, an answer
/// that disqualifies the guest, or a guest that has not answered.
fn classify(error: LinkError) -> GuestError {
    match error {
        LinkError::WireTooOld { source, .. } => GuestError::Unsupported {
            reason: source.to_string(),
        },
        // The agent answered that it cannot: a guest as sound as before the ask.
        LinkError::Refused { refusal, .. }
            if refusal.code == agentrun_guest_wire::AgentErrorCode::Unsupported =>
        {
            GuestError::Unsupported {
                reason: refusal.message,
            }
        }
        error if error.disqualifies() => GuestError::Disqualified {
            reason: error.to_string(),
        },
        error => GuestError::Unanswered {
            reason: error.to_string(),
        },
    }
}

/// Records what a guest's agent says it took for `phase`.
fn observe_micros(phase: PhaseLabel, spent: Option<u64>) {
    if let Some(spent) = spent {
        PHASES.observe(phase, Duration::from_micros(spent));
    }
}

fn unexpected(response: &AgentResponse) -> GuestError {
    GuestError::Disqualified {
        reason: format!("the agent answered {}", response.operation()),
    }
}

/// The application as the engine reads the agent's status.
fn application_of(status: ApplicationStatus) -> GuestApplication {
    GuestApplication {
        generation: status.generation,
        phase: status.phase.as_str().to_owned(),
        environment_epoch: status.environment_epoch,
        environment_revision: status.environment_revision,
        failure: status.failure,
        last_output: status.last_output,
    }
}

/// Whether an HTTP status line's start names a 2xx status.
fn http_success(head: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(head) else {
        return false;
    };
    let mut words = text.split(' ');
    matches!(words.next(), Some(version) if version.starts_with("HTTP/"))
        && words
            .next()
            .is_some_and(|code| code.len() == 3 && code.starts_with('2'))
}

/// The hello of a readiness wait: a fresh boot's, or a restore's with its seed and its class's
/// reclaim age; and in either what the guest does while it rests.
fn hello_of(says: GuestHello<'_>) -> Hello {
    let hello = match says.restore {
        Some(restore) => Hello::restore(restore.seed.clone(), Some(restore.reclaim_min_age_ms)),
        None => Hello::fresh(),
    };
    let settings = says.settings;
    hello.resting(settings.trim_free_lists_secs, settings.idle_reclaim)
}

/// A bound in whole milliseconds a wire field holds.
fn millis_u32(bound: Duration) -> u32 {
    u32::try_from(bound.as_millis()).unwrap_or(u32::MAX)
}

/// The gateway a target's guest reaches the node's servers at.
fn gateway_of(target: &GuestTarget) -> Result<std::net::IpAddr, GuestError> {
    target.gateway.ok_or_else(|| GuestError::Unanswered {
        reason: "the guest has no gateway: the node runs no native network".to_owned(),
    })
}

/// A key of a mount request: the run and what it mounts.
fn mount_key(target: &GuestTarget, what: &str) -> String {
    let mut key = format!("{}:{}:{what}", target.sandbox_id, target.generation.0);
    // A key is bounded: a long one is its digest.
    if key.len() > 128 {
        use sha2::Digest as _;
        let digest = sha2::Sha256::digest(key.as_bytes());
        key = digest.iter().fold(String::from("mount:"), |mut out, byte| {
            out.push_str(&format!("{byte:02x}"));
            out
        });
    }
    key
}

/// The request that has the guest of `target` mount `mounts` at `generation`; `servers_replaced`
/// says that other servers than an earlier request's answer behind them.
fn nfs_request(
    target: &GuestTarget,
    generation: u64,
    mounts: &[agentrun_mounts::live::GuestLiveMount],
    servers_replaced: bool,
) -> Result<agentrun_guest_wire::operations::MountNfsRequest, GuestError> {
    use agentrun_guest_wire::operations::{MountNfsRequest, NfsMount};
    let server = gateway_of(target)?.to_string();
    Ok(MountNfsRequest {
        generation,
        servers_replaced: servers_replaced.then_some(true),
        mounts: mounts
            .iter()
            .map(|mount| NfsMount {
                name: mount.name.to_string(),
                guest_path: mount.guest_path.as_str().to_owned(),
                server: server.clone(),
                port: u32::from(mount.gateway_port),
                read_only: mount.read_only,
                cache: mount.cached,
                cache_secs: mount.cache_secs,
                cache_lookups: mount.cache_lookups.map(nfs_lookups),
            })
            .collect(),
    })
}

impl LinkedGuest {
    /// Asks the guest to run its hook of `point`.
    fn ask_hook(
        &self,
        target: &GuestTarget,
        point: HookPoint,
        key: &str,
        bound: Duration,
    ) -> Result<HookOutcome, GuestError> {
        let (wire_point, reason) = match point {
            HookPoint::BeforeCheckpoint => (WirePoint::BeforeCheckpoint, HookReason::Checkpoint),
            HookPoint::AfterRestore => (WirePoint::AfterRestore, HookReason::Restored),
            HookPoint::SourceResumed => (WirePoint::AfterRestore, HookReason::SourceResumed),
        };
        let wait_ms = u32::try_from(bound.as_millis()).unwrap_or(u32::MAX);
        let response = match self.ask(
            target,
            key,
            AgentRequest::RunHook(RunHookRequest {
                point: wire_point,
                reason,
                wait_ms,
            }),
            bound,
        ) {
            Ok(response) => response,
            Err(GuestError::Unanswered { .. }) => return Ok(HookOutcome::Unanswered),
            Err(error) => return Err(error),
        };
        match response {
            AgentResponse::HookRan(ran) => Ok(match ran.outcome {
                WireOutcome::None | WireOutcome::Passed | WireOutcome::Started => HookOutcome::Ran,
                WireOutcome::Failed | WireOutcome::TimedOut => match ran.on_failure {
                    Some(HookFailure::Abort) => HookOutcome::Aborted {
                        reason: format!("the hook {}", ran.outcome.as_str()),
                        disks_alone_at_expiry: ran.on_expiry_abort
                            == Some(ExpiryHookAbort::FilesystemOnly),
                    },
                    _ => HookOutcome::Ignored,
                },
            }),
            other => Err(unexpected(&other)),
        }
    }
}

impl GuestAgent for LinkedGuest {
    fn mount_live(
        &self,
        target: &GuestTarget,
        mounts: &[agentrun_mounts::live::GuestLiveMount],
        deadline: Instant,
    ) -> Result<(), GuestError> {
        let Some(first) = mounts.first() else {
            return Ok(());
        };
        let generation = first.generation.wire();
        let request = nfs_request(target, generation, mounts, false)?;
        let key = mount_key(target, &format!("mount-nfs:{generation}"));
        let asked = Instant::now();
        let bound = deadline.saturating_duration_since(asked);
        match self.ask(target, &key, AgentRequest::MountNfs(request), bound)? {
            AgentResponse::NfsMounted(done) => {
                PHASES.observe(PhaseLabel::LiveMountGuest, asked.elapsed());
                observe_micros(PhaseLabel::LiveMountSyscall, done.mount_us);
                Ok(())
            }
            other => Err(unexpected(&other)),
        }
    }

    fn mount_live_of_new_servers(
        &self,
        target: &GuestTarget,
        key: &str,
        mounts: &[agentrun_mounts::live::GuestLiveMount],
        deadline: Instant,
    ) -> Result<(), GuestError> {
        let Some(first) = mounts.first() else {
            return Ok(());
        };
        let request = nfs_request(target, first.generation.wire(), mounts, true)?;
        let key = mount_key(target, &format!("mount-nfs-replaced:{key}"));
        let asked = Instant::now();
        let bound = deadline.saturating_duration_since(asked);
        match self.ask(target, &key, AgentRequest::MountNfs(request), bound)? {
            AgentResponse::NfsMounted(done) => {
                PHASES.observe(PhaseLabel::LiveMountGuest, asked.elapsed());
                observe_micros(PhaseLabel::LiveMountSyscall, done.mount_us);
                Ok(())
            }
            other => Err(unexpected(&other)),
        }
    }

    fn place_placeholders(
        &self,
        target: &GuestTarget,
        paths: &[String],
        deadline: Instant,
    ) -> Result<(), GuestError> {
        use agentrun_guest_wire::operations::PlaceNfsPlaceholdersRequest;
        if paths.is_empty() {
            return Ok(());
        }
        let key = mount_key(target, &format!("placeholders:{}", paths.join(",")));
        let bound = deadline.saturating_duration_since(Instant::now());
        let request = AgentRequest::PlaceNfsPlaceholders(PlaceNfsPlaceholdersRequest {
            guest_paths: paths.to_vec(),
        });
        match self.ask(target, &key, request, bound)? {
            AgentResponse::NfsPlaceholdersPlaced(_) => Ok(()),
            other => Err(unexpected(&other)),
        }
    }

    fn mount_toolkits(
        &self,
        target: &GuestTarget,
        port: u16,
        mounts: &[agentrun_guest_wire::operations::ToolkitGuestMount],
        deadline: Instant,
    ) -> Result<(), GuestError> {
        use agentrun_guest_wire::operations::MountToolkitsRequest;
        let request = MountToolkitsRequest {
            server: gateway_of(target)?.to_string(),
            port: u32::from(port),
            mounts: mounts.to_vec(),
        };
        let key = mount_key(target, "mount-toolkits");
        let asked = Instant::now();
        let bound = deadline.saturating_duration_since(asked);
        match self.ask(target, &key, AgentRequest::MountToolkits(request), bound)? {
            AgentResponse::ToolkitsMounted(done) => {
                PHASES.observe(PhaseLabel::ToolkitMountGuest, asked.elapsed());
                observe_micros(PhaseLabel::ToolkitMountSyscall, done.mount_us);
                Ok(())
            }
            other => Err(unexpected(&other)),
        }
    }

    fn mount_export(
        &self,
        target: &GuestTarget,
        port: u16,
        path: &str,
        name: &str,
        key: &str,
        deadline: Instant,
    ) -> Result<(), GuestError> {
        use agentrun_guest_wire::operations::MountExportRequest;
        let request = MountExportRequest {
            server: gateway_of(target)?.to_string(),
            port: u32::from(port),
            path: path.to_owned(),
            name: name.to_owned(),
        };
        let key = mount_key(target, &format!("mount-export:{name}:{key}"));
        let bound = deadline.saturating_duration_since(Instant::now());
        match self.ask(target, &key, AgentRequest::MountExport(request), bound)? {
            AgentResponse::ExportMounted(_) => Ok(()),
            other => Err(unexpected(&other)),
        }
    }

    fn mount_block(
        &self,
        target: &GuestTarget,
        request: &agentrun_guest_wire::operations::MountBlockRequest,
        deadline: Instant,
    ) -> Result<(), GuestError> {
        let key = mount_key(
            target,
            &format!("mount-block:{}:{}", request.name, request.generation),
        );
        let bound = deadline.saturating_duration_since(Instant::now());
        match self.ask(
            target,
            &key,
            AgentRequest::MountBlock(request.clone()),
            bound,
        )? {
            AgentResponse::BlockMounted(_) => Ok(()),
            other => Err(unexpected(&other)),
        }
    }

    fn mount_filesystems(
        &self,
        target: &GuestTarget,
        generation: u64,
        filesystems: &[agentrun_mounts::plane::GuestFilesystem],
        deadline: Instant,
    ) -> Result<(), GuestError> {
        use agentrun_guest_wire::operations::{
            FilesystemMountMode, MountFilesystemsRequest, VirtioFsMount,
        };
        if filesystems.is_empty() {
            return Ok(());
        }
        let request = MountFilesystemsRequest {
            generation,
            mode: FilesystemMountMode::Coldplug,
            mounts: filesystems
                .iter()
                .map(|fs| VirtioFsMount {
                    tag: fs.tag.clone(),
                    mount_point: fs.guest_path.as_str().to_owned(),
                    read_only: fs.read_only,
                })
                .collect(),
        };
        let key = mount_key(target, &format!("mount-filesystems:{generation}"));
        let bound = deadline.saturating_duration_since(Instant::now());
        match self.ask(target, &key, AgentRequest::MountFilesystems(request), bound)? {
            AgentResponse::FilesystemsMounted(_) => Ok(()),
            other => Err(unexpected(&other)),
        }
    }

    fn unmount_filesystems(
        &self,
        target: &GuestTarget,
        key: &str,
        filesystems: &[agentrun_mounts::plane::GuestFilesystem],
        deadline: Instant,
    ) -> Result<(), GuestError> {
        use agentrun_guest_wire::operations::UnmountFilesystemsRequest;
        if filesystems.is_empty() {
            return Ok(());
        }
        let request = UnmountFilesystemsRequest {
            generation: target.generation.0,
            mounts: virtio_fs_mounts(filesystems),
        };
        let key = mount_key(target, &format!("unmount-filesystems:{key}"));
        let bound = deadline.saturating_duration_since(Instant::now());
        match self.ask(
            target,
            &key,
            AgentRequest::UnmountFilesystems(request),
            bound,
        )? {
            AgentResponse::FilesystemsUnmounted(_) => Ok(()),
            other => Err(unexpected(&other)),
        }
    }

    fn remount_filesystems(
        &self,
        target: &GuestTarget,
        key: &str,
        filesystems: &[agentrun_mounts::plane::GuestFilesystem],
        deadline: Instant,
    ) -> Result<(), GuestError> {
        use agentrun_guest_wire::operations::{FilesystemMountMode, MountFilesystemsRequest};
        if filesystems.is_empty() {
            return Ok(());
        }
        let request = MountFilesystemsRequest {
            generation: target.generation.0,
            mode: FilesystemMountMode::RestoreReconcile,
            mounts: virtio_fs_mounts(filesystems),
        };
        let key = mount_key(target, &format!("mount-filesystems-again:{key}"));
        let bound = deadline.saturating_duration_since(Instant::now());
        match self.ask(target, &key, AgentRequest::MountFilesystems(request), bound)? {
            AgentResponse::FilesystemsMounted(_) => Ok(()),
            other => Err(unexpected(&other)),
        }
    }

    fn unmount_live(
        &self,
        target: &GuestTarget,
        key: &str,
        generation: u64,
        names: &[String],
        deadline: Instant,
    ) -> Result<(), GuestError> {
        use agentrun_guest_wire::operations::UnmountNfsRequest;
        if names.is_empty() {
            return Ok(());
        }
        let key = mount_key(target, &format!("unmount-nfs:{key}"));
        let asked = Instant::now();
        let bound = deadline.saturating_duration_since(asked);
        let request = UnmountNfsRequest {
            generation,
            names: names.to_vec(),
        };
        match self.ask(target, &key, AgentRequest::UnmountNfs(request), bound)? {
            AgentResponse::NfsUnmounted(_) => {
                PHASES.observe(PhaseLabel::LiveMountUnmount, asked.elapsed());
                Ok(())
            }
            other => Err(unexpected(&other)),
        }
    }

    fn unmount_block(
        &self,
        target: &GuestTarget,
        key: &str,
        request: &agentrun_guest_wire::operations::UnmountBlockRequest,
        deadline: Instant,
    ) -> Result<Option<String>, GuestError> {
        let key = mount_key(target, &format!("unmount-block:{}:{key}", request.name));
        let bound = deadline.saturating_duration_since(Instant::now());
        match self.ask(
            target,
            &key,
            AgentRequest::UnmountBlock(request.clone()),
            bound,
        )? {
            AgentResponse::BlockUnmounted(answer) => Ok(answer.device),
            other => Err(unexpected(&other)),
        }
    }

    fn write_back_block(
        &self,
        target: &GuestTarget,
        key: &str,
        name: Option<&str>,
        deadline: Instant,
    ) -> Result<(), GuestError> {
        use agentrun_guest_wire::operations::WriteBackBlockRequest;
        let asked = name.unwrap_or("the root");
        let key = mount_key(target, &format!("write-back-block:{asked}:{key}"));
        let bound = deadline.saturating_duration_since(Instant::now());
        let request = WriteBackBlockRequest {
            name: name.map(str::to_owned),
        };
        match self.ask(target, &key, AgentRequest::WriteBackBlock(request), bound)? {
            // The answer names the disk: another name is another disk's write-back.
            AgentResponse::BlockWrittenBack(answer) if answer.name.as_deref() == name => Ok(()),
            AgentResponse::BlockWrittenBack(answer) => Err(GuestError::Unanswered {
                reason: format!(
                    "the guest wrote the disk {} back and was asked for {asked}",
                    answer.name.as_deref().unwrap_or("the root")
                ),
            }),
            other => Err(unexpected(&other)),
        }
    }

    fn mount_again(
        &self,
        target: &GuestTarget,
        key: &str,
        live: &[agentrun_mounts::live::GuestLiveMount],
        blocks: &[agentrun_guest_wire::operations::MountBlockRequest],
        deadline: Instant,
    ) -> Result<(), GuestError> {
        for block in blocks {
            let block_key = mount_key(target, &format!("mount-block-again:{}:{key}", block.name));
            let bound = deadline.saturating_duration_since(Instant::now());
            match self.ask(
                target,
                &block_key,
                AgentRequest::MountBlock(block.clone()),
                bound,
            )? {
                AgentResponse::BlockMounted(_) => {}
                other => return Err(unexpected(&other)),
            }
        }
        let Some(first) = live.first() else {
            return Ok(());
        };
        let request = nfs_request(target, first.generation.wire(), live, false)?;
        let live_key = mount_key(target, &format!("mount-nfs-again:{key}"));
        let bound = deadline.saturating_duration_since(Instant::now());
        match self.ask(target, &live_key, AgentRequest::MountNfs(request), bound)? {
            AgentResponse::NfsMounted(_) => Ok(()),
            other => Err(unexpected(&other)),
        }
    }

    fn wait_ready(
        &self,
        target: &GuestTarget,
        hello: GuestHello<'_>,
        expected: &agentrun_guest_wire::ReadyExpectation,
        deadline: Instant,
        cancel: &CancelFlag,
    ) -> Result<HelloAck, GuestError> {
        self.wait_ready_timed(target, hello, expected, deadline, cancel)
            .map(|(ack, _)| ack)
    }

    fn wait_ready_timed(
        &self,
        target: &GuestTarget,
        hello: GuestHello<'_>,
        expected: &agentrun_guest_wire::ReadyExpectation,
        deadline: Instant,
        cancel: &CancelFlag,
    ) -> Result<(HelloAck, crate::subsystems::ReadyParts), GuestError> {
        let link = self.link(target).expecting(expected.clone());
        let hello = hello_of(hello);
        let deadline = tokio::time::Instant::from_std(deadline);
        let cancel = cancel.clone();
        let waited = self.runtime.block_on(async move {
            tokio::select! {
                connected = link.wait_ready(&hello, deadline) => Some(connected),
                () = cancel.ended() => None,
            }
        });
        match waited {
            None => Err(GuestError::Cancelled),
            Some(Ok(connected)) => {
                let ack = connected.session.hello_ack().clone();
                let parts = ready_parts(&connected);
                connected.session.close();
                Ok((ack, parts))
            }
            Some(Err(error)) => Err(classify(error)),
        }
    }

    fn bind_service(
        &self,
        target: &GuestTarget,
        binding: &ServiceBinding,
        deadline: Instant,
        cancel: &CancelFlag,
    ) -> Result<ServiceBound, GuestError> {
        // Its system boots for tens of seconds, and each attempt wakes the VMM.
        let link = self.link_of(
            target,
            LinkConfig {
                longest_gap: SERVICE_RETRY_GAP,
                ..self.config
            },
        );
        let deadline = tokio::time::Instant::from_std(deadline);
        let cancel = cancel.clone();
        let bound = self.runtime.block_on(async {
            tokio::select! {
                bound = link.bind_service(binding, deadline) => Some(bound),
                () = cancel.ended() => None,
            }
        });
        bound.ok_or(GuestError::Cancelled)?.map_err(classify)
    }

    fn probe(&self, target: &GuestTarget, bound: Duration) -> Result<(), GuestError> {
        let connected = self.connect(target, bound)?;
        connected.session.close();
        Ok(())
    }

    fn probe_then(
        self: Arc<Self>,
        target: GuestTarget,
        bound: Duration,
        done: Box<dyn FnOnce(bool) + Send>,
    ) {
        let link = self.link(&target);
        let deadline = tokio::time::Instant::now() + bound;
        self.runtime.spawn(async move {
            let answered = match link.wait_ready(&Hello::fresh(), deadline).await {
                Ok(connected) => {
                    connected.session.close();
                    true
                }
                Err(_) => false,
            };
            done(answered);
        });
    }

    fn run_hook(
        &self,
        target: &GuestTarget,
        point: HookPoint,
        key: &str,
        bound: Duration,
    ) -> Result<HookOutcome, GuestError> {
        let ran = self.ask_hook(target, point, key, bound);
        let labels = HookRun {
            point: point.into(),
            outcome: HookEnd::of(&ran),
        };
        METRICS.hook_runs_total.with(labels).inc();
        ran
    }

    fn prepare_capture(
        &self,
        target: &GuestTarget,
        steps: &[ReclaimStep],
        step_budget: Duration,
    ) -> Result<Vec<agentrun_guest_wire::operations::ReclaimStepOutcome>, GuestError> {
        let request = reclaim_request(target.generation.0, steps, step_budget);
        // Every step within its budget, and one budget more for the exchange itself.
        let steps = u32::try_from(request.steps.len()).unwrap_or(u32::MAX);
        let bound = Duration::from_millis(u64::from(request.step_budget_ms))
            .saturating_mul(steps.saturating_add(1));
        let key = format!("{}:{}:reclaim", target.sandbox_id, target.generation.0);
        self.reclaim(target, &key, &request, bound)
    }

    fn hold_workload(
        &self,
        target: &GuestTarget,
        key: &str,
        paths: &[String],
        budget: Duration,
    ) -> Result<(), GuestError> {
        let request = AgentRequest::HoldWorkload(HoldWorkloadRequest {
            generation: target.generation.0,
            sync_paths: paths.to_vec(),
            budget_ms: u32::try_from(budget.as_millis()).unwrap_or(u32::MAX).max(1),
        });
        let bound = budget.saturating_add(HOLD_EXCHANGE);
        match self.ask(target, &format!("{key}:hold"), request, bound)? {
            AgentResponse::WorkloadHeld(held) if held.synced == paths => Ok(()),
            other => Err(unexpected(&other)),
        }
    }

    fn release_workload(
        &self,
        target: &GuestTarget,
        key: &str,
        bound: Duration,
    ) -> Result<bool, GuestError> {
        let request = AgentRequest::ReleaseWorkload(ReleaseWorkloadRequest {
            generation: target.generation.0,
        });
        match self.ask(target, &format!("{key}:release"), request, bound)? {
            AgentResponse::WorkloadReleased(answer) => Ok(answer.released),
            other => Err(unexpected(&other)),
        }
    }

    fn reclaim(
        &self,
        target: &GuestTarget,
        key: &str,
        request: &ReclaimGuestRequest,
        bound: Duration,
    ) -> Result<Vec<agentrun_guest_wire::operations::ReclaimStepOutcome>, GuestError> {
        match self.ask(
            target,
            key,
            AgentRequest::ReclaimGuest(request.clone()),
            bound,
        )? {
            AgentResponse::GuestReclaimed(reclaimed) => Ok(reclaimed.steps),
            other => Err(unexpected(&other)),
        }
    }

    fn run_exec(
        &self,
        target: &GuestTarget,
        key: &str,
        exec: agentrun_guest_wire::operations::ExecRequest,
        bound: Duration,
    ) -> Result<CommandEnd, GuestError> {
        let key =
            IdempotencyKey::try_from(key.to_owned()).map_err(|reason| GuestError::Unanswered {
                reason: format!("the command's key is refused: {reason}"),
            })?;
        let started = Instant::now();
        let connected = self.connect(target, bound)?;
        let session = connected.session;
        let deadline = tokio::time::Instant::now() + bound.saturating_sub(started.elapsed());
        let end = self.runtime.block_on(async {
            let mut stderr = Tail::default();
            let (accepted, mut stream) = match session.execute(key, exec, deadline).await {
                Ok(opened) => opened,
                // An answer that refuses the command: it never ran.
                Err(
                    error @ (LinkError::Refused { .. }
                    | LinkError::Unsupported { .. }
                    | LinkError::WireTooOld { .. }),
                ) => {
                    return CommandEnd::Refused {
                        reason: error.to_string(),
                    };
                }
                Err(error) => {
                    return CommandEnd::Unseen {
                        reason: error.to_string(),
                    };
                }
            };
            let ended = ended_with(&mut stream, &mut stderr);
            match tokio::time::timeout_at(deadline, ended).await {
                Ok(Some(result)) => match result.setup_error {
                    Some(reason) => CommandEnd::Refused { reason },
                    None => CommandEnd::Exited {
                        exit_code: result.exit_code,
                        stderr: stderr.text(),
                    },
                },
                Ok(None) => CommandEnd::Unseen {
                    reason: "the command's stream closed before its end".to_owned(),
                },
                Err(_) => {
                    // Past its bound: the node ends it, and waits a short while for its end.
                    if let Err(error) = session.kill_execution(accepted.execution_id, None).await {
                        return CommandEnd::Unseen {
                            reason: format!("the command ran past its bound: {error}"),
                        };
                    }
                    match tokio::time::timeout(COMMAND_END_WAIT, exit_of(&mut stream)).await {
                        Ok(Some(_)) => CommandEnd::TimedOut,
                        _ => CommandEnd::Unseen {
                            reason: "the command ran past its bound and its end was not seen"
                                .to_owned(),
                        },
                    }
                }
            }
        });
        session.close();
        Ok(end)
    }

    fn freeze_filesystems(
        &self,
        target: &GuestTarget,
        key: &str,
        bound: Duration,
    ) -> Result<(), GuestError> {
        let request = AgentRequest::QuiesceGuest(QuiesceGuestRequest {
            generation: target.generation.0,
        });
        match self.ask(target, &format!("{key}:quiesce"), request, bound)? {
            // An empty list is no proof of a freeze.
            AgentResponse::GuestQuiesced(quiesced) if !quiesced.frozen.is_empty() => Ok(()),
            other => Err(unexpected(&other)),
        }
    }

    fn thaw_filesystems(
        &self,
        target: &GuestTarget,
        key: &str,
        bound: Duration,
    ) -> Result<(), GuestError> {
        let request = AgentRequest::ThawGuest(ThawGuestRequest {
            generation: target.generation.0,
        });
        match self.ask(target, &format!("{key}:thaw"), request, bound)? {
            AgentResponse::GuestThawed(_) => Ok(()),
            other => Err(unexpected(&other)),
        }
    }

    fn apply_size(
        &self,
        target: &GuestTarget,
        vcpus: u32,
        plugged_mib: u64,
        deadline: Instant,
    ) -> Result<(), GuestError> {
        let bound = deadline.saturating_duration_since(Instant::now());
        let key = format!(
            "{}:{}:vcpus:{vcpus}",
            target.sandbox_id, target.generation.0
        );
        match self.ask(
            target,
            &key,
            AgentRequest::SetOnlineVcpus(SetOnlineVcpusRequest { count: vcpus }),
            bound,
        )? {
            AgentResponse::OnlineVcpusSet(set) if set.online == vcpus => {}
            other => return Err(unexpected(&other)),
        }
        let bound = deadline.saturating_duration_since(Instant::now());
        let key = format!(
            "{}:{}:memory:{plugged_mib}",
            target.sandbox_id, target.generation.0
        );
        match self.ask(
            target,
            &key,
            AgentRequest::SetOnlineMemory(SetOnlineMemoryRequest { plugged_mib }),
            bound,
        )? {
            AgentResponse::OnlineMemorySet(set) if set.plugged_mib >= plugged_mib => Ok(()),
            other => Err(unexpected(&other)),
        }
    }

    fn restart_application(
        &self,
        target: &GuestTarget,
        key: &str,
        environment: &std::collections::BTreeMap<String, String>,
        deadline: Instant,
    ) -> Result<(), GuestError> {
        // The take's environment replaces the guest's map, then the application is replaced
        // under the version that delivery reached.
        let delivered = self.set_environment(
            target,
            &format!("{key}:environment"),
            &EnvironmentDelivery {
                mode: EnvironmentMode::Replace,
                entries: environment.clone(),
                epoch: None,
                revision: None,
                reader_gid: None,
            },
            deadline,
        )?;
        let application = self.replace_application(
            target,
            key,
            &ApplicationRestart {
                expected_epoch: delivered.epoch,
                expected_revision: delivered.revision,
                expected_generation: None,
            },
            deadline,
        )?;
        if application.phase == "ready" {
            Ok(())
        } else {
            Err(GuestError::Unanswered {
                reason: format!(
                    "the application is {}: {}",
                    application.phase,
                    application.failure.unwrap_or_default()
                ),
            })
        }
    }

    fn set_environment(
        &self,
        target: &GuestTarget,
        key: &str,
        delivery: &EnvironmentDelivery,
        deadline: Instant,
    ) -> Result<GuestEnvironment, GuestError> {
        let bound = deadline.saturating_duration_since(Instant::now());
        environment_of(self.ask(target, key, environment_request(delivery), bound)?)
    }

    fn application(
        &self,
        target: &GuestTarget,
        bound: Duration,
    ) -> Result<GuestApplication, GuestError> {
        let key = format!(
            "{}:{}:application:read",
            target.sandbox_id, target.generation.0
        );
        match self.ask(target, &key, AgentRequest::GetApplication, bound)? {
            AgentResponse::Application(status) => Ok(application_of(status)),
            other => Err(unexpected(&other)),
        }
    }

    fn replace_application(
        &self,
        target: &GuestTarget,
        key: &str,
        restart: &ApplicationRestart,
        deadline: Instant,
    ) -> Result<GuestApplication, GuestError> {
        let bound = deadline.saturating_duration_since(Instant::now());
        let request = AgentRequest::RestartApplication(RestartApplicationRequest {
            expected_epoch: restart.expected_epoch.clone(),
            expected_revision: restart.expected_revision,
            expected_generation: restart.expected_generation,
            wait_ms: millis_u32(bound),
        });
        match self.ask(target, key, request, bound)? {
            AgentResponse::Application(status) => Ok(application_of(status)),
            other => Err(unexpected(&other)),
        }
    }

    fn set_memory_guard(
        &self,
        target: &GuestTarget,
        early_kill: bool,
        bound: Duration,
    ) -> Result<(), GuestError> {
        let key = format!(
            "{}:{}:memory-guard:{early_kill}",
            target.sandbox_id, target.generation.0
        );
        match self.ask(
            target,
            &key,
            AgentRequest::SetMemoryGuard(SetMemoryGuardRequest { early_kill }),
            bound,
        )? {
            AgentResponse::MemoryGuardSet => Ok(()),
            other => Err(unexpected(&other)),
        }
    }

    fn tell_settings(
        &self,
        target: &GuestTarget,
        settings: crate::GuestSettings,
        bound: Duration,
    ) -> Result<(), GuestError> {
        let hello = hello_of(GuestHello {
            restore: None,
            settings,
        });
        self.connect_with(target, &hello, bound)?.session.close();
        Ok(())
    }

    fn set_hooks(
        &self,
        target: &GuestTarget,
        key: &str,
        hooks: &agentrun_guest_wire::operations::SetHooksRequest,
        bound: Duration,
    ) -> Result<(), GuestError> {
        match self.ask(target, key, AgentRequest::SetHooks(hooks.clone()), bound)? {
            AgentResponse::HooksSet => Ok(()),
            other => Err(unexpected(&other)),
        }
    }

    fn sentry_dumps(
        &self,
        target: &GuestTarget,
        containers: Option<Vec<String>>,
        bound: Duration,
    ) -> Result<Vec<agentrun_guest_wire::operations::SentryDiagnostics>, GuestError> {
        let key = format!("{}:{}:sentry-dumps", target.sandbox_id, target.generation.0);
        let request =
            AgentRequest::GetSentryDumps(agentrun_guest_wire::operations::GetSentryDumpsRequest {
                containers,
            });
        match self.ask(target, &key, request, bound)? {
            AgentResponse::SentryDumps(dumps) => Ok(dumps.sentries),
            other => Err(unexpected(&other)),
        }
    }

    fn start_application(
        &self,
        target: &GuestTarget,
        key: &str,
        request: &agentrun_guest_wire::operations::StartApplicationRequest,
        bound: Duration,
    ) -> Result<GuestApplication, GuestError> {
        match self.ask(
            target,
            key,
            AgentRequest::StartApplication(request.clone()),
            bound,
        )? {
            AgentResponse::Application(status) => Ok(application_of(status)),
            other => Err(unexpected(&other)),
        }
    }

    fn probe_application(
        &self,
        target: &GuestTarget,
        application: &agentrun_guest_wire::operations::StartApplicationRequest,
        bound: Duration,
    ) -> Result<bool, GuestError> {
        use agentrun_guest_wire::operations::ApplicationProbe;
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let link = self.link(target);
        match &application.readiness.probe {
            ApplicationProbe::Tcp(tcp) => {
                let Ok(port) = u16::try_from(tcp.port) else {
                    return Ok(false);
                };
                let opened = self.runtime.block_on(async {
                    tokio::time::timeout(
                        bound,
                        link.forward(agentrun_guest_wire::ForwardPrelude {
                            port,
                            wait_ms: None,
                        }),
                    )
                    .await
                });
                Ok(matches!(opened, Ok(Ok(_))))
            }
            ApplicationProbe::Http(http) => {
                let Ok(port) = u16::try_from(http.port) else {
                    return Ok(false);
                };
                let path = http.path.clone();
                let passed = self.runtime.block_on(async {
                    tokio::time::timeout(bound, async {
                        let Ok(mut stream) = link
                            .forward(agentrun_guest_wire::ForwardPrelude {
                                port,
                                wait_ms: None,
                            })
                            .await
                        else {
                            return false;
                        };
                        let request = format!(
                            "GET {path} HTTP/1.0\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
                        );
                        if stream.write_all(request.as_bytes()).await.is_err() {
                            return false;
                        }
                        let mut head = [0u8; 12];
                        let mut read = 0;
                        while read < head.len() {
                            match stream.read(&mut head[read..]).await {
                                Ok(0) | Err(_) => break,
                                Ok(n) => read += n,
                            }
                        }
                        http_success(&head[..read])
                    })
                    .await
                    .unwrap_or(false)
                });
                Ok(passed)
            }
            ApplicationProbe::Exec(exec) => {
                static PROBES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
                let key = format!(
                    "{}:{}:readiness:{}",
                    target.sandbox_id,
                    target.generation.0,
                    PROBES.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                );
                let key =
                    IdempotencyKey::try_from(key).map_err(|reason| GuestError::Unanswered {
                        reason: format!("the probe's key is refused: {reason}"),
                    })?;
                let started = Instant::now();
                let connected = self.connect(target, bound)?;
                let session = connected.session;
                let left = bound.saturating_sub(started.elapsed());
                let deadline = tokio::time::Instant::now() + left;
                let exec = agentrun_guest_wire::operations::ExecRequest {
                    argv: exec.argv.clone(),
                    cwd: application.command.cwd.clone(),
                    env: None,
                    run_as: application.command.run_as.clone(),
                    confinement: None,
                    name: None,
                    supervision: None,
                    oom_score_adj: None,
                };
                let passed = self.runtime.block_on(async {
                    let Ok((_, mut stream)) = session.execute(key, exec, deadline).await else {
                        return false;
                    };
                    let ended = tokio::time::timeout_at(deadline, async {
                        while let Some(event) = stream.next().await {
                            if let agentrun_agent_link::ProcessEvent::Exit(result) = event {
                                return result.exit_code == 0;
                            }
                        }
                        false
                    })
                    .await;
                    ended.unwrap_or(false)
                });
                session.close();
                Ok(passed)
            }
        }
    }

    fn diagnostics(
        &self,
        target: &GuestTarget,
        request: &agentrun_guest_wire::operations::GetDiagnosticsRequest,
        bound: Duration,
    ) -> Result<agentrun_guest_wire::operations::GetDiagnosticsResponse, GuestError> {
        // Each drain is a new ask, never answered from an earlier one's record.
        static DRAINS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let key = format!(
            "{}:{}:diagnostics:{}:{}",
            target.sandbox_id,
            target.generation.0,
            request.ack_offer.unwrap_or(0),
            DRAINS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        );
        match self.ask(target, &key, AgentRequest::GetDiagnostics(*request), bound)? {
            AgentResponse::Diagnostics(answer) => Ok(answer),
            other => Err(unexpected(&other)),
        }
    }

    fn metrics(
        &self,
        target: &GuestTarget,
        bound: Duration,
    ) -> Result<agentrun_guest_wire::operations::MetricsResponse, GuestError> {
        let key = format!("{}:{}:metrics", target.sandbox_id, target.generation.0);
        match self.ask(target, &key, AgentRequest::GetMetrics, bound)? {
            AgentResponse::Metrics(metrics) => Ok(metrics),
            other => Err(unexpected(&other)),
        }
    }

    fn open_envd(
        &self,
        target: &GuestTarget,
        bound: Duration,
    ) -> Result<Box<dyn EnvdSession>, GuestError> {
        Ok(Box::new(LinkedEnvd {
            session: self.connect(target, bound)?.session,
            guest: self.clone(),
            target: target.clone(),
            stream: None,
            said: String::new(),
        }))
    }

    fn initialize_envd(
        &self,
        target: &GuestTarget,
        port: u16,
        body: &str,
        bound: Duration,
    ) -> Result<HttpAnswer, GuestError> {
        self.runtime.block_on(self.ask_port(
            target,
            port,
            &init_request(port, body),
            "initialization",
            EXCERPT_MAX,
            bound,
        ))
    }

    fn envd_command(
        &self,
        target: &GuestTarget,
        port: u16,
        credential: &str,
        argv: &[&str],
        bound: Duration,
    ) -> Result<crate::envd::CommandAnswer, GuestError> {
        use crate::envd::{ANSWER_MAX, answer_of, start_request};
        let request = start_request(port, credential, argv);
        let enough =
            |answer: &[u8]| answer.len() >= ANSWER_MAX || answer_of(answer, false).is_some();
        let answer = self
            .runtime
            .block_on(self.converse(target, port, &request, "command", enough, bound))?;
        answer_of(&answer, true).ok_or_else(|| GuestError::Unanswered {
            reason: "the daemon said nothing of its command".to_owned(),
        })
    }

    fn envd_metrics(
        &self,
        target: &GuestTarget,
        port: u16,
        credential: &str,
        bound: Duration,
    ) -> Result<HttpAnswer, GuestError> {
        let request = format!(
            "GET /metrics HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-Access-Token: {credential}\r\n\
             Connection: close\r\n\r\n"
        );
        self.runtime
            .block_on(self.ask_port(target, port, &request, "reading", READING_MAX, bound))
    }
}

/// The request of a delivery or a read of the guest's environment.
fn environment_request(delivery: &EnvironmentDelivery) -> AgentRequest {
    let mode = match delivery.mode {
        EnvironmentMode::Read => EnvironmentApplyMode::Inherit,
        EnvironmentMode::Merge => EnvironmentApplyMode::Merge,
        EnvironmentMode::Replace => EnvironmentApplyMode::Replace,
    };
    AgentRequest::SetEnvironment(SetEnvironmentRequest {
        env: delivery.entries.clone(),
        mode,
        epoch: delivery.epoch.clone(),
        revision: delivery.revision,
        reader_gid: delivery.reader_gid,
    })
}

/// What the guest's agent holds, as it answers a delivery or a read.
fn environment_of(answer: AgentResponse) -> Result<GuestEnvironment, GuestError> {
    match answer {
        AgentResponse::EnvironmentSet(snapshot) => Ok(GuestEnvironment {
            epoch: snapshot.epoch,
            revision: snapshot.revision,
            entries: snapshot.env,
            reader_gid: snapshot.reader_gid,
        }),
        other => Err(unexpected(&other)),
    }
}

/// The request that initializes the SDK daemon on the guest's `port`.
fn init_request(port: u16, body: &str) -> String {
    format!(
        "POST /init HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

/// The agent's session of one SDK daemon.
struct LinkedEnvd {
    guest: LinkedGuest,
    target: GuestTarget,
    session: agentrun_agent_link::GuestSession,
    /// The daemon's events, from the launch or the attach that found it running.
    stream: Option<agentrun_agent_link::ProcessStream>,
    /// The end of what the daemon said on its standard error.
    said: String,
}

/// How the stream of a daemon ended.
enum StreamEnd {
    Exited(agentrun_guest_wire::operations::ExecResult),
    Lost,
}

/// Follows a daemon's stream to its end, keeping the end of what it says in `said`. Dropped
/// before that, it has lost no event.
async fn follow(
    stream: &mut agentrun_agent_link::ProcessStream,
    session: &agentrun_agent_link::GuestSession,
    said: &mut String,
) -> StreamEnd {
    loop {
        let event = tokio::select! {
            biased;
            event = stream.next() => event,
            _ = session.closed() => return StreamEnd::Lost,
        };
        match event {
            Some(agentrun_agent_link::ProcessEvent::Exit(result)) => {
                return StreamEnd::Exited(result);
            }
            Some(agentrun_agent_link::ProcessEvent::Output { data, .. }) => {
                said.push_str(&String::from_utf8_lossy(&data));
                let from = said.len().saturating_sub(EXCERPT_MAX);
                if let Some(from) = (from..said.len()).find(|at| said.is_char_boundary(*at)) {
                    said.drain(..from);
                }
            }
            Some(_) => {}
            None => return StreamEnd::Lost,
        }
    }
}

impl LinkedEnvd {
    /// A key of this process's own: an exchange under it is never answered from an earlier
    /// one's record.
    fn fresh_key(&self, what: &str) -> Result<IdempotencyKey, GuestError> {
        key_of(format!(
            "{}:envd:{what}:{}",
            self.target.execution_id,
            agentrun_identity::OperationId::new_create()
        ))
    }
}

impl EnvdSession for LinkedEnvd {
    fn launch(
        &mut self,
        key: &str,
        again: bool,
        document: &str,
        request: &agentrun_guest_wire::operations::ExecRequest,
        bound: Duration,
    ) -> Result<EnvdLaunch, GuestError> {
        use agentrun_guest_wire::operations::ServeMetadataPayload;
        let deadline = tokio::time::Instant::now() + bound;
        let metadata = self.fresh_key("metadata")?;
        let attach = self.fresh_key("attach")?;
        let start = key_of(key.to_owned())?;
        let session = &self.session;
        let launched = self.guest.runtime.block_on(async {
            // Before the daemon reads it: a daemon that starts here reads it at once, and one
            // a restored guest runs at its initialization.
            let served = session
                .request(
                    metadata,
                    AgentRequest::ServeMetadata(ServeMetadataPayload {
                        document: document.to_owned(),
                    }),
                    deadline,
                )
                .await
                .map_err(classify)?;
            if !matches!(served.response, AgentResponse::MetadataServed) {
                return Err(unexpected(&served.response));
            }
            let (accepted, stream) = match session.execute(start, request.clone(), deadline).await {
                Ok(started) => started,
                // A retried start whose first answer named a daemon evicted since: it ended.
                Err(error) if not_found(&error) => return Ok(None),
                Err(error) => return Err(classify(error)),
            };
            if !again {
                return Ok(Some((accepted, stream)));
            }
            Ok(
                match attach_execution(session, attach, accepted.execution_id, deadline).await? {
                    Attached::Running(stream) => Some((accepted, stream)),
                    Attached::Ended => None,
                },
            )
        })?;
        Ok(match launched {
            Some((accepted, stream)) => {
                self.stream = Some(stream);
                self.said.clear();
                EnvdLaunch::Running {
                    execution: accepted.execution_id,
                    started: accepted.started,
                }
            }
            None => EnvdLaunch::Ended,
        })
    }

    fn attach(&mut self, execution: u64, bound: Duration) -> Result<bool, GuestError> {
        let deadline = tokio::time::Instant::now() + bound;
        let key = self.fresh_key("attach")?;
        let attached = self.guest.runtime.block_on(attach_execution(
            &self.session,
            key,
            execution,
            deadline,
        ))?;
        self.stream = match attached {
            Attached::Running(stream) => Some(stream),
            Attached::Ended => None,
        };
        Ok(self.stream.is_some())
    }

    fn environment(&mut self, bound: Duration) -> Result<GuestEnvironment, GuestError> {
        let deadline = tokio::time::Instant::now() + bound;
        let key = self.fresh_key("environment")?;
        let request = environment_request(&EnvironmentDelivery::read());
        let answer = self
            .guest
            .runtime
            .block_on(self.session.request(key, request, deadline))
            .map_err(classify)?;
        environment_of(answer.response)
    }

    fn initialize(
        &mut self,
        port: u16,
        body: &str,
        bound: Duration,
    ) -> Result<EnvdInit, GuestError> {
        let request = init_request(port, body);
        let answer = self.guest.ask_port(
            &self.target,
            port,
            &request,
            "initialization",
            EXCERPT_MAX,
            bound,
        );
        let (session, said) = (&self.session, &mut self.said);
        let Some(stream) = &mut self.stream else {
            return self.guest.runtime.block_on(answer).map(EnvdInit::Answered);
        };
        let answered = self.guest.runtime.block_on(async {
            tokio::select! {
                biased;
                end = follow(stream, session, said) => Err(end),
                answer = answer => Ok(answer),
            }
        });
        // An exit that came beside the answer: another program answered on the daemon's port.
        let answered = match answered {
            Ok(answer) => {
                let end = self.guest.runtime.block_on(async {
                    tokio::time::timeout(Duration::ZERO, follow(stream, session, said)).await
                });
                match end {
                    Ok(ended @ StreamEnd::Exited(_)) => Err(ended),
                    _ => Ok(answer),
                }
            }
            ended => ended,
        };
        match answered {
            Ok(answer) => answer.map(EnvdInit::Answered),
            Err(StreamEnd::Exited(_)) => Ok(EnvdInit::Ended(std::mem::take(&mut self.said))),
            Err(StreamEnd::Lost) => Ok(EnvdInit::Lost),
        }
    }

    fn watch(self: Box<Self>, ended: Box<dyn FnOnce(EnvdWatchEnd) + Send>) {
        // A task of the runtime holds the connection: its socket waits in the runtime's poller
        // beside every other, and no thread is held for it.
        let runtime = self.guest.runtime.clone();
        runtime.spawn(async move {
            let mut held = *self;
            let end = match &mut held.stream {
                Some(stream) => match follow(stream, &held.session, &mut held.said).await {
                    StreamEnd::Exited(result) => {
                        let sandbox = held.target.sandbox_id;
                        let killed = result.oom_killed == Some(true);
                        tracing::warn!(%sandbox, exit_code = result.exit_code, oom_killed = killed, said = held.said.trim(), "a sandbox's SDK daemon ended");
                        if killed {
                            EnvdWatchEnd::OomKilled
                        } else {
                            EnvdWatchEnd::Exited
                        }
                    }
                    StreamEnd::Lost => EnvdWatchEnd::Lost,
                },
                None => EnvdWatchEnd::Lost,
            };
            held.session.close();
            ended(end);
        });
    }
}

/// The most of an HTTP answer a daemon's initialization reads: its head and the start of its
/// body.
const HTTP_ANSWER_MAX: usize = 4096;

/// The longest excerpt of an answer's body an error carries.
const EXCERPT_MAX: usize = 256;

/// The longest body of a daemon's reading: a few numbers by name.
const READING_MAX: usize = 2048;

/// A request's idempotency key, refused where it is not one.
fn key_of(key: String) -> Result<IdempotencyKey, GuestError> {
    IdempotencyKey::try_from(key).map_err(|reason| GuestError::Unanswered {
        reason: format!("the request's key is refused: {reason}"),
    })
}

/// Whether the agent refused a request for naming what it does not hold.
fn not_found(error: &LinkError) -> bool {
    matches!(
        error,
        LinkError::Refused { refusal, .. }
            if refusal.code == agentrun_guest_wire::AgentErrorCode::NotFound
    )
}

/// What an attach to an execution found.
enum Attached {
    /// It runs: its stream, which reports its end.
    Running(agentrun_agent_link::ProcessStream),
    /// It ended, or the agent holds it no more.
    Ended,
}

/// Attaches the session to `execution`.
async fn attach_execution(
    session: &agentrun_agent_link::GuestSession,
    key: IdempotencyKey,
    execution: u64,
    deadline: tokio::time::Instant,
) -> Result<Attached, GuestError> {
    use agentrun_guest_wire::operations::{AttachRequest, ProcessKind};
    let answer = match session
        .request(
            key,
            AgentRequest::Attach(AttachRequest {
                kind: ProcessKind::Execution,
                id: execution,
                output: None,
            }),
            deadline,
        )
        .await
    {
        Ok(answer) => answer,
        Err(error) if not_found(&error) => return Ok(Attached::Ended),
        Err(error) => return Err(classify(error)),
    };
    match (answer.response, answer.stream) {
        (
            AgentResponse::Attached(attached),
            Some(agentrun_agent_link::OpenedStream::Process(stream)),
        ) => Ok(match attached.exit_code {
            None => Attached::Running(stream),
            Some(_) => Attached::Ended,
        }),
        (other, _) => Err(unexpected(&other)),
    }
}

/// Whether `bytes` hold an HTTP answer's head and as much of its body as an excerpt takes: a
/// daemon that keeps its connection open is not waited for past its answer.
fn answer_complete(bytes: &[u8], most: usize) -> bool {
    let Some(end) = bytes.windows(4).position(|window| window == b"\r\n\r\n") else {
        return false;
    };
    let head = String::from_utf8_lossy(&bytes[..end]);
    let body = bytes.len() - end - 4;
    if http_answer(&bytes[..end], most).is_some_and(|answer| answer.status == 204) {
        return true;
    }
    let length = head.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        if !name.trim().eq_ignore_ascii_case("content-length") {
            return None;
        }
        value.trim().parse::<usize>().ok()
    });
    match length {
        Some(length) => body >= length.min(most),
        None => body >= most,
    }
}

/// An HTTP answer's status and the start of its body; none where `bytes` hold no status line.
fn http_answer(bytes: &[u8], most: usize) -> Option<HttpAnswer> {
    let text = String::from_utf8_lossy(bytes);
    let mut words = text.split_ascii_whitespace();
    if !words.next()?.starts_with("HTTP/") {
        return None;
    }
    let status = words
        .next()
        .filter(|code| code.len() == 3)
        .and_then(|code| code.parse::<u16>().ok())?;
    let body = text
        .split_once("\r\n\r\n")
        .map(|(_, body)| body)
        .unwrap_or_default();
    let excerpt = body.chars().take(most).collect();
    Some(HttpAnswer { status, excerpt })
}

/// The guest wire's spelling of a cached mount's lookups.
fn nfs_lookups(
    lookups: agentrun_mounts::CacheLookups,
) -> agentrun_guest_wire::operations::NfsCacheLookups {
    use agentrun_guest_wire::operations::NfsCacheLookups;
    match lookups {
        agentrun_mounts::CacheLookups::All => NfsCacheLookups::All,
        agentrun_mounts::CacheLookups::Positive => NfsCacheLookups::Positive,
    }
}

/// The end of an execution's stream, where it reports one.
async fn exit_of(
    stream: &mut agentrun_agent_link::ProcessStream,
) -> Option<agentrun_guest_wire::operations::ExecResult> {
    ended_with(stream, &mut Tail::default()).await
}

/// The end of an execution, the last of its standard error kept in `stderr`.
async fn ended_with(
    stream: &mut agentrun_agent_link::ProcessStream,
    stderr: &mut Tail,
) -> Option<agentrun_guest_wire::operations::ExecResult> {
    use agentrun_agent_link::ProcessEvent;
    while let Some(event) = stream.next().await {
        match event {
            ProcessEvent::Exit(result) => return Some(result),
            ProcessEvent::Output {
                stream: agentrun_guest_wire::operations::OutputStream::Stderr,
                data,
                ..
            } => stderr.push(&data),
            _ => {}
        }
    }
    None
}

/// The last [`STDERR_KEPT`] bytes of what is pushed.
#[derive(Debug, Default)]
struct Tail(Vec<u8>);

impl Tail {
    fn push(&mut self, data: &[u8]) {
        let data = &data[data.len().saturating_sub(STDERR_KEPT)..];
        let over = (self.0.len() + data.len()).saturating_sub(STDERR_KEPT);
        self.0.drain(..over);
        self.0.extend_from_slice(data);
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0).trim().to_owned()
    }
}

/// The guest's view of live filesystems: each tag at its mount point.
fn virtio_fs_mounts(
    filesystems: &[agentrun_mounts::plane::GuestFilesystem],
) -> Vec<agentrun_guest_wire::operations::VirtioFsMount> {
    filesystems
        .iter()
        .map(|fs| agentrun_guest_wire::operations::VirtioFsMount {
            tag: fs.tag.clone(),
            mount_point: fs.guest_path.as_str().to_owned(),
            read_only: fs.read_only,
        })
        .collect()
}

/// How the wait that `connected` ended was spent: its handshake on the node's clock, the attempts
/// it took, and the agent's marks after its accept.
fn ready_parts(connected: &agentrun_agent_link::Connected) -> crate::subsystems::ReadyParts {
    let marks = connected.session.ready().exchange;
    crate::subsystems::ReadyParts {
        handshake: connected.exchange,
        attempts: connected.attempts,
        agent_hello: marks.map(|marks| Duration::from_micros(marks.hello_us)),
        agent_ready: marks.map(|marks| Duration::from_micros(marks.ready_us)),
    }
}

#[cfg(test)]
#[path = "link.test.rs"]
mod tests;
