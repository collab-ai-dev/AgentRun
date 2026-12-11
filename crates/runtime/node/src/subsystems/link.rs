//! The guest seam over the agent link: each call dials the guest's agent through the VMM's
//! hybrid vsock socket, runs the handshake, and asks its one request. The engine's calls are
//! synchronous and run on blocking threads of the process's runtime; this adapter waits for the
//! link's futures on that runtime, so it must never be called from an async task.

use std::fmt;
use std::time::{Duration, Instant};

use agentrun_agent_link::{AgentLink, Connected, Error as LinkError, LinkConfig, VsockTarget};
use agentrun_guest_wire::operations::{
    AgentRequest, AgentResponse, ApplicationStatus, EnvironmentApplyMode, ExpiryHookAbort,
    HookFailure, HookOutcome as WireOutcome, HookPoint as WirePoint, HookReason,
    QuiesceGuestRequest, RestartApplicationRequest, RunHookRequest, SetEnvironmentRequest,
    SetMemoryGuardRequest, SetOnlineMemoryRequest, SetOnlineVcpusRequest, ThawGuestRequest,
};
use agentrun_guest_wire::{Hello, HelloAck, IdempotencyKey, ReclaimGuestRequest, ReclaimStep};
use tokio::runtime::Handle;

use crate::subsystems::{
    ApplicationRestart, CancelFlag, CommandEnd, EnvironmentDelivery, EnvironmentMode, GuestAgent,
    GuestApplication, GuestEnvironment, GuestError, GuestTarget, HookOutcome, HookPoint,
    RestoreHello,
};

/// How often a readiness wait looks at its cancel flag.
const CANCEL_POLL: Duration = Duration::from_millis(10);

/// How long a command ended past its bound has to report its end.
const COMMAND_END_WAIT: Duration = Duration::from_secs(1);

/// The longest step budget of a guest reclaim the agent wire takes.
const STEP_BUDGET_MAX_MS: u32 = 60_000;

/// The shed of a guest's memory before a capture: a `sync`, then the drop of its clean page
/// cache where asked, each step within `step_budget`, which the wire bounds to 1 ms to 60 s.
fn reclaim_request(
    generation: u64,
    drop_page_cache: bool,
    step_budget: Duration,
) -> ReclaimGuestRequest {
    let mut steps = vec![ReclaimStep::Sync];
    if drop_page_cache {
        steps.push(ReclaimStep::DropCaches);
    }
    let step_budget_ms = u32::try_from(step_budget.as_millis())
        .unwrap_or(u32::MAX)
        .clamp(1, STEP_BUDGET_MAX_MS);
    ReclaimGuestRequest {
        generation,
        steps,
        step_budget_ms,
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
        AgentLink::new(
            VsockTarget::Hybrid {
                socket: target.vsock.clone(),
            },
            self.config,
        )
    }

    /// Dials and handshakes once, within `bound`.
    fn connect(&self, target: &GuestTarget, bound: Duration) -> Result<Connected, GuestError> {
        let link = self.link(target);
        let deadline = tokio::time::Instant::now() + bound;
        self.runtime
            .block_on(async move { link.wait_ready(&Hello::fresh(), deadline).await })
            .map_err(classify)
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

/// A link's error as the engine judges it: an answer that disqualifies the guest, or a guest
/// that has not answered.
fn classify(error: LinkError) -> GuestError {
    if error.disqualifies() {
        GuestError::Disqualified {
            reason: error.to_string(),
        }
    } else {
        GuestError::Unanswered {
            reason: error.to_string(),
        }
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

/// The hello of a readiness wait: a fresh boot's, or a restore's with its seed and the reclaim
/// age a restored best-effort guest takes.
fn hello_of(restore: Option<RestoreHello<'_>>) -> Hello {
    match restore {
        Some(restore) => Hello::restore(restore.seed.clone(), restore.reclaim_min_age_ms),
        None => Hello::fresh(),
    }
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

impl GuestAgent for LinkedGuest {
    fn mount_live(
        &self,
        target: &GuestTarget,
        mounts: &[agentrun_mounts::live::GuestLiveMount],
        deadline: Instant,
    ) -> Result<(), GuestError> {
        use agentrun_guest_wire::operations::{MountNfsRequest, NfsMount};
        let Some(first) = mounts.first() else {
            return Ok(());
        };
        let server = gateway_of(target)?.to_string();
        let generation = first.generation.wire();
        let request = MountNfsRequest {
            generation,
            mounts: mounts
                .iter()
                .map(|mount| NfsMount {
                    name: mount.name.to_string(),
                    guest_path: mount.guest_path.as_str().to_owned(),
                    server: server.clone(),
                    port: u32::from(mount.gateway_port),
                    read_only: mount.read_only,
                    cache: mount.cached,
                })
                .collect(),
        };
        let key = mount_key(target, &format!("mount-nfs:{generation}"));
        let bound = deadline.saturating_duration_since(Instant::now());
        match self.ask(target, &key, AgentRequest::MountNfs(request), bound)? {
            AgentResponse::NfsMounted(_) => Ok(()),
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
        let bound = deadline.saturating_duration_since(Instant::now());
        match self.ask(target, &key, AgentRequest::MountToolkits(request), bound)? {
            AgentResponse::ToolkitsMounted(_) => Ok(()),
            other => Err(unexpected(&other)),
        }
    }

    fn mount_export(
        &self,
        target: &GuestTarget,
        port: u16,
        path: &str,
        name: &str,
        deadline: Instant,
    ) -> Result<(), GuestError> {
        use agentrun_guest_wire::operations::MountExportRequest;
        let request = MountExportRequest {
            server: gateway_of(target)?.to_string(),
            port: u32::from(port),
            path: path.to_owned(),
            name: name.to_owned(),
        };
        let key = mount_key(target, &format!("mount-export:{name}"));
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
        let bound = deadline.saturating_duration_since(Instant::now());
        let request = UnmountNfsRequest {
            generation,
            names: names.to_vec(),
        };
        match self.ask(target, &key, AgentRequest::UnmountNfs(request), bound)? {
            AgentResponse::NfsUnmounted(_) => Ok(()),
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

    fn mount_again(
        &self,
        target: &GuestTarget,
        key: &str,
        live: &[agentrun_mounts::live::GuestLiveMount],
        blocks: &[agentrun_guest_wire::operations::MountBlockRequest],
        deadline: Instant,
    ) -> Result<(), GuestError> {
        use agentrun_guest_wire::operations::{MountNfsRequest, NfsMount};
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
        let server = gateway_of(target)?.to_string();
        let request = MountNfsRequest {
            generation: first.generation.wire(),
            mounts: live
                .iter()
                .map(|mount| NfsMount {
                    name: mount.name.to_string(),
                    guest_path: mount.guest_path.as_str().to_owned(),
                    server: server.clone(),
                    port: u32::from(mount.gateway_port),
                    read_only: mount.read_only,
                    cache: mount.cached,
                })
                .collect(),
        };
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
        restore: Option<RestoreHello<'_>>,
        expected: &agentrun_guest_wire::ReadyExpectation,
        deadline: Instant,
        cancel: &CancelFlag,
    ) -> Result<HelloAck, GuestError> {
        self.wait_ready_timed(target, restore, expected, deadline, cancel)
            .map(|(ack, _)| ack)
    }

    fn wait_ready_timed(
        &self,
        target: &GuestTarget,
        restore: Option<RestoreHello<'_>>,
        expected: &agentrun_guest_wire::ReadyExpectation,
        deadline: Instant,
        cancel: &CancelFlag,
    ) -> Result<(HelloAck, crate::subsystems::ReadyParts), GuestError> {
        let link = self.link(target).expecting(expected.clone());
        let hello = hello_of(restore);
        let deadline = tokio::time::Instant::from_std(deadline);
        let cancel = cancel.clone();
        let waited = self.runtime.block_on(async move {
            let cancelled = async {
                while !cancel.is_cancelled() {
                    tokio::time::sleep(CANCEL_POLL).await;
                }
            };
            tokio::select! {
                connected = link.wait_ready(&hello, deadline) => Some(connected),
                () = cancelled => None,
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

    fn probe(&self, target: &GuestTarget, bound: Duration) -> Result<(), GuestError> {
        let connected = self.connect(target, bound)?;
        connected.session.close();
        Ok(())
    }

    fn run_hook(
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

    fn prepare_capture(
        &self,
        target: &GuestTarget,
        drop_page_cache: bool,
        step_budget: Duration,
    ) -> Result<(), GuestError> {
        let request = reclaim_request(target.generation.0, drop_page_cache, step_budget);
        // Every step within its budget, and one budget more for the exchange itself.
        let steps = u32::try_from(request.steps.len()).unwrap_or(u32::MAX);
        let bound = Duration::from_millis(u64::from(request.step_budget_ms))
            .saturating_mul(steps.saturating_add(1));
        let key = format!("{}:{}:reclaim", target.sandbox_id, target.generation.0);
        self.ask(target, &key, AgentRequest::ReclaimGuest(request), bound)
            .map(|_| ())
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

    fn run_command(
        &self,
        target: &GuestTarget,
        key: &str,
        argv: &[String],
        bound: Duration,
    ) -> Result<CommandEnd, GuestError> {
        use agentrun_guest_wire::operations::{ExecRequest, RunAs, RunAsRoot};
        let key =
            IdempotencyKey::try_from(key.to_owned()).map_err(|reason| GuestError::Unanswered {
                reason: format!("the command's key is refused: {reason}"),
            })?;
        let started = Instant::now();
        let connected = self.connect(target, bound)?;
        let session = connected.session;
        let deadline = tokio::time::Instant::now() + bound.saturating_sub(started.elapsed());
        let exec = ExecRequest {
            argv: argv.to_vec(),
            cwd: None,
            env: None,
            run_as: Some(RunAs::Root(RunAsRoot {})),
            confinement: None,
            name: None,
            supervision: None,
            oom_score_adj: None,
        };
        let end = self.runtime.block_on(async {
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
            match tokio::time::timeout_at(deadline, exit_of(&mut stream)).await {
                Ok(Some(result)) => match result.setup_error {
                    Some(reason) => CommandEnd::Refused { reason },
                    None => CommandEnd::Exited {
                        exit_code: result.exit_code,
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
        let mode = match delivery.mode {
            EnvironmentMode::Read => EnvironmentApplyMode::Inherit,
            EnvironmentMode::Merge => EnvironmentApplyMode::Merge,
            EnvironmentMode::Replace => EnvironmentApplyMode::Replace,
        };
        let request = AgentRequest::SetEnvironment(SetEnvironmentRequest {
            env: delivery.entries.clone(),
            mode,
            epoch: delivery.epoch.clone(),
            revision: delivery.revision,
            reader_gid: delivery.reader_gid,
        });
        let bound = deadline.saturating_duration_since(Instant::now());
        match self.ask(target, key, request, bound)? {
            AgentResponse::EnvironmentSet(snapshot) => Ok(GuestEnvironment {
                epoch: snapshot.epoch,
                revision: snapshot.revision,
                entries: snapshot.env,
                reader_gid: snapshot.reader_gid,
            }),
            other => Err(unexpected(&other)),
        }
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
        probe: &agentrun_guest_wire::operations::ApplicationProbe,
        bound: Duration,
    ) -> Result<bool, GuestError> {
        use agentrun_guest_wire::operations::ApplicationProbe;
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let link = self.link(target);
        match probe {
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
                    cwd: None,
                    env: None,
                    run_as: None,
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
}

/// The end of an execution's stream, where it reports one.
async fn exit_of(
    stream: &mut agentrun_agent_link::ProcessStream,
) -> Option<agentrun_guest_wire::operations::ExecResult> {
    while let Some(event) = stream.next().await {
        if let agentrun_agent_link::ProcessEvent::Exit(result) = event {
            return Some(result);
        }
    }
    None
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
