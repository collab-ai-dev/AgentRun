//! The Linux platform under the agent core: processes on birth threads, files, the restore
//! seed, the readiness evidence, and the operations that are the Linux guest's own.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use agentrun_agent_core::{
    BoxFuture, DownloadSource, GuestPlatform, LaunchSpec, PlatformOperation, ReadyEvidence,
    SpawnError, SpawnedProcess, UploadOpen, UploadSink,
};
use agentrun_agent_state::SeedPlan;
use agentrun_guest_wire::AgentError;
use agentrun_guest_wire::operations::{
    AgentRequest, AgentResponse, BootMarks, FileStatRequest, FileStatResponse, IdleReclaim,
    RootfsState, WorkspaceDeleteResponse, WorkspaceDiffResponse,
};
use parking_lot::Mutex;

use crate::guard::GuardShared;
use crate::metadata::MetadataServer;
use crate::metrics::collect;
use crate::oom::OomRecord;
use crate::seed::SeedTaker;
use crate::spawn::{Births, Launcher};

/// Runs `work`, which blocks on files and sockets, on a thread of its own.
fn off_thread(
    name: &str,
    work: impl FnOnce() -> AgentResponse + Send + 'static,
) -> BoxFuture<Result<AgentResponse, AgentError>> {
    let (done, answer) = tokio::sync::oneshot::channel();
    let started = std::thread::Builder::new()
        .name(format!("agentrun-{name}"))
        .spawn(move || {
            let _ = done.send(work());
        });
    Box::pin(async move {
        started.map_err(|error| {
            agentrun_agent_core::internal(format!("the thread did not start: {error}"))
        })?;
        answer
            .await
            .map_err(|_| agentrun_agent_core::internal("the thread stopped"))
    })
}

/// The agent's build.
pub const BUILD: &str = concat!("agentrun-agent ", env!("CARGO_PKG_VERSION"));

/// The Linux guest.
pub struct LinuxGuest {
    /// The root's evidence, read at the start.
    pub rootfs: RootfsState,
    /// Whether the kernel binds a VM generation device.
    pub vm_generation_device: bool,
    /// The uptime at the agent's start.
    pub agent_start_uptime_us: u64,
    /// The uptime at the listeners' bind, once bound.
    pub ready_uptime_us: AtomicU64,
    /// The birth threads.
    pub births: Births,
    /// What a spawn needs beside its request.
    pub launcher: Launcher,
    /// The seed's steps.
    pub seed: SeedTaker,
    /// The guard's switch and counts.
    pub guard: Arc<GuardShared>,
    /// The OOM kills.
    pub oom: Arc<OomRecord>,
    /// The SDK daemon's metadata address.
    pub metadata: Arc<Metadata>,
    /// The clock `uptime_us` falls back to off Linux.
    pub started: Instant,
    /// The sandbox environment the agent holds and publishes.
    pub environment: Arc<crate::application::HeldEnvironment>,
    /// The template's application.
    pub application: Arc<crate::application::Application<crate::application::LinuxAppHost>>,
    /// Where a request's paths land: in a sentry guest, the tenant tree.
    pub places: crate::within::Places,
    /// The storage mounts the node asked for.
    pub storage: crate::storage::Storage,
    /// What a memory resize writes once the plugged memory is online.
    pub resize: crate::memory::Resize,
    /// The reclaim steps before a capture.
    pub reclaim: crate::reclaim::Reclaim,
    /// The CPUs' free lists, which a resting guest empties.
    pub free_lists: Arc<crate::free_lists::FreeLists>,
    /// The kernel's caches, which a resting guest gives back where it is told to.
    pub idle_caches: Arc<crate::idle_caches::IdleCaches>,
    /// The diagnostics recorder.
    pub diagnostics: crate::diagnostics::Recorder,
    /// The agent's own sentry, in a sentry guest: every execution and session runs in it.
    pub sentry: Option<crate::sentry::AgentSentry>,
    /// The workspaces of sandboxed commands; a sentry guest has none.
    pub workspaces: Option<Arc<crate::workspaces::Workspaces>>,
}

impl LinuxGuest {
    /// The kernel's mounts where this guest's paths land.
    fn mounts(&self) -> crate::storage::KernelMounts {
        crate::storage::KernelMounts::new(&self.places)
    }

    /// The answer of a request that changes mounts, once the sentry's view of the mounts has
    /// followed it, whether or not it succeeded. A view that did not follow fails a request that
    /// did, with a retryable error. A sentry that is held with the workload is told at the hold's
    /// end instead.
    fn mounted(
        &self,
        answer: Result<AgentResponse, AgentError>,
    ) -> Result<AgentResponse, AgentError> {
        let Some(sentry) = self.sentry.as_ref().filter(|_| !self.seed.hold.is_held()) else {
            return answer;
        };
        match (sentry.sync_view(), answer) {
            (Ok(()), answer) => answer,
            (Err(why), Err(error)) => {
                crate::log::line(&format!(
                    "the sentry's view of the mounts did not change: {why}"
                ));
                Err(error)
            }
            (Err(why), Ok(_)) => Err(AgentError {
                code: agentrun_guest_wire::AgentErrorCode::Internal,
                message: format!("the sentry's view of the mounts did not change: {why}"),
                retryable: true,
            }),
        }
    }
}

/// Runs `work`, which blocks on the disk, on a thread of its own.
fn on_disk<T: Send + 'static>(
    workspaces: &Option<Arc<crate::workspaces::Workspaces>>,
    work: impl FnOnce(&crate::workspaces::Workspaces) -> Result<T, AgentError> + Send + 'static,
) -> BoxFuture<Result<T, AgentError>> {
    let Some(workspaces) = workspaces.clone() else {
        return Box::pin(async {
            Err(agentrun_agent_core::unsupported(
                "a sentry guest has no workspaces",
            ))
        });
    };
    Box::pin(async move {
        // A commit that was begun runs to its end, whether or not somebody still waits for it.
        tokio::task::spawn_blocking(move || work(&workspaces))
            .await
            .map_err(|error| {
                agentrun_agent_core::internal(format!("the work on a workspace broke off: {error}"))
            })?
    })
}

/// Sends what is written to it before an answer, on a thread that may wait.
struct Before {
    data: agentrun_agent_core::AnswerData,
    runtime: tokio::runtime::Handle,
    held: Vec<u8>,
}

impl Before {
    fn send(&mut self) -> std::io::Result<()> {
        let held = bytes::Bytes::from(std::mem::take(&mut self.held));
        self.runtime.block_on(self.data.send(held))
    }
}

impl std::io::Write for Before {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let room = agentrun_agent_core::AnswerData::CHUNK - self.held.len();
        let taken = bytes.get(..room).unwrap_or(bytes);
        if self.held.capacity() == 0 {
            self.held
                .reserve_exact(agentrun_agent_core::AnswerData::CHUNK);
        }
        self.held.extend_from_slice(taken);
        if self.held.len() == agentrun_agent_core::AnswerData::CHUNK {
            self.send()?;
        }
        Ok(taken.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.send()
    }
}

impl std::fmt::Debug for LinuxGuest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LinuxGuest")
            .field("rootfs", &self.rootfs)
            .field("vm_generation_device", &self.vm_generation_device)
            .finish()
    }
}

/// Microseconds since boot.
pub fn uptime_us(started: Instant) -> u64 {
    #[cfg(target_os = "linux")]
    {
        let _ = started;
        let now = rustix::time::clock_gettime(rustix::time::ClockId::Boottime);
        u64::try_from(now.tv_sec)
            .unwrap_or(0)
            .saturating_mul(1_000_000)
            .saturating_add(u64::try_from(now.tv_nsec / 1000).unwrap_or(0))
    }
    #[cfg(not(target_os = "linux"))]
    {
        u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX)
    }
}

/// Whether the kernel binds a VM generation device: the vmgenid driver's directory holds a link
/// to a device, any entry other than `module`.
pub fn vm_generation_device(driver: &str) -> bool {
    std::fs::read_dir(driver).is_ok_and(|entries| {
        entries.filter_map(Result::ok).any(|entry| {
            let name = entry.file_name();
            name != "module"
                && name != "bind"
                && name != "unbind"
                && name != "uevent"
                && entry.file_type().is_ok_and(|kind| kind.is_symlink())
        })
    })
}

fn token() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut out = String::with_capacity(32);
    for index in 0..2u64 {
        let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
        hasher.write_u64(index);
        out.push_str(&format!("{:016x}", hasher.finish()));
    }
    out
}

/// The SDK daemon's metadata address: the server, once the node gave a document, and the
/// redirect to it.
#[derive(Debug, Default)]
pub struct Metadata {
    /// The server.
    pub server: tokio::sync::Mutex<Option<MetadataServer>>,
    /// Where the redirect is attached: the root of the guest's hierarchy, where there is one.
    pub cgroup: Option<String>,
    /// The redirects of IPv4 and of IPv6 sockets, while they are attached.
    pub redirect: Mutex<Option<[std::os::fd::OwnedFd; 2]>>,
}

impl Metadata {
    /// Serves `document`; the first document starts the server and its redirect.
    pub async fn serve(&self, document: String) -> Result<AgentResponse, AgentError> {
        #[cfg(target_os = "linux")]
        let attach = |cgroup: &str, port| crate::metadata::attach_redirect(cgroup, port);
        #[cfg(not(target_os = "linux"))]
        let attach = |_: &str, _| Err(std::io::ErrorKind::Unsupported.into());
        self.serve_with(document, attach).await
    }

    /// [`Metadata::serve`], its redirect attached by `attach`. A redirect that does not attach
    /// fails the call and keeps the server: the next call tries it again beside the same listener.
    async fn serve_with(
        &self,
        document: String,
        attach: impl Fn(&str, u16) -> std::io::Result<[std::os::fd::OwnedFd; 2]>,
    ) -> Result<AgentResponse, AgentError> {
        let mut server = self.server.lock().await;
        let port = match server.as_ref() {
            Some(server) => {
                server.replace(document);
                server.port()
            }
            None => {
                let started = MetadataServer::start(document, token())
                    .await
                    .map_err(|error| {
                        agentrun_agent_core::internal(format!("cannot serve the metadata: {error}"))
                    })?;
                server.insert(started).port()
            }
        };
        if let Some(cgroup) = &self.cgroup
            && self.redirect.lock().is_none()
        {
            let programs = attach(cgroup, port).map_err(|error| {
                agentrun_agent_core::internal(format!(
                    "cannot redirect the metadata address: {error}"
                ))
            })?;
            *self.redirect.lock() = Some(programs);
        }
        Ok(AgentResponse::MetadataServed)
    }
}

impl GuestPlatform for LinuxGuest {
    fn daemon_group(&self) -> Option<Box<dyn agentrun_agent_core::DaemonGroup>> {
        Some(Box::new(crate::sdk_group::SdkGroup::of_guest()))
    }

    fn build(&self) -> String {
        BUILD.to_string()
    }

    fn ready_evidence(&self) -> ReadyEvidence {
        ReadyEvidence {
            boot: BootMarks {
                agent_start_uptime_us: self.agent_start_uptime_us,
                ready_uptime_us: self.ready_uptime_us.load(Ordering::Acquire),
            },
            rootfs: self.rootfs.clone(),
            vm_generation_device: self.vm_generation_device,
            hooks: None,
        }
    }

    fn uptime_us(&self) -> u64 {
        uptime_us(self.started)
    }

    fn take_seed(&self, plan: &SeedPlan) -> Result<(), AgentError> {
        self.seed.take(plan)?;
        if plan.write_machine_id.is_some() {
            // Its live mounts are the captured run's: the servers of this one are others.
            self.storage.restored();
            // A new restore forgets the recording.
            self.diagnostics.forget();
        }
        Ok(())
    }

    fn trim_free_lists_every(&self, secs: u32) {
        self.free_lists.look_every(secs);
    }

    fn reclaim_idle_caches(&self, when: IdleReclaim) -> Result<(), AgentError> {
        self.idle_caches
            .tell(when)
            .map_err(agentrun_agent_core::unsupported)
    }

    fn spawn(&self, spec: LaunchSpec) -> BoxFuture<Result<SpawnedProcess, SpawnError>> {
        crate::spawn::start(&self.births, &self.launcher, self.sentry.as_ref(), spec)
    }

    fn open_upload(&self, open: &UploadOpen) -> Result<Box<dyn UploadSink>, AgentError> {
        crate::within::open_upload(&self.places, open)
    }

    fn open_download(&self, path: &str) -> Result<(Box<dyn DownloadSource>, u64), AgentError> {
        crate::within::open_download(&self.places, path)
    }

    fn stat(&self, request: &FileStatRequest) -> Result<FileStatResponse, AgentError> {
        crate::within::stat(&self.places, request)
    }

    // It needs inotify.
    #[cfg(target_os = "linux")]
    fn watch_files(
        &self,
        request: &agentrun_guest_wire::operations::FileWatchRequest,
    ) -> Result<Box<dyn agentrun_agent_core::FileWatcher>, AgentError> {
        crate::file_watch::watch(&self.places, request)
    }

    fn operate_streaming(
        &self,
        operation: PlatformOperation,
        data: agentrun_agent_core::AnswerData,
    ) -> BoxFuture<Result<AgentResponse, AgentError>> {
        let AgentRequest::DiffWorkspace(request) = operation.request else {
            return self.operate(operation);
        };
        let runtime = tokio::runtime::Handle::current();
        on_disk(&self.workspaces, move |workspaces| {
            let mut before = Before {
                data,
                runtime,
                held: Vec::new(),
            };
            let most = agentrun_guest_wire::MAX_STREAMED_ANSWER_BYTES as u64;
            let bytes = workspaces.diff(&request.workspace_id, &mut before, most)?;
            Ok(AgentResponse::WorkspaceDiff(WorkspaceDiffResponse {
                bytes,
                workspace_id: request.workspace_id,
            }))
        })
    }

    fn operate(
        &self,
        operation: PlatformOperation,
    ) -> BoxFuture<Result<AgentResponse, AgentError>> {
        let answer = match operation.request {
            AgentRequest::SetMemoryGuard(request) => {
                self.guard
                    .early_kill
                    .store(request.early_kill, Ordering::Release);
                if let Some(sentry) = &self.sentry {
                    sentry.set_memory_guard(request.early_kill);
                }
                Ok(AgentResponse::MemoryGuardSet)
            }
            AgentRequest::GetMetrics => {
                let mut metrics = collect(self.uptime_us(), &self.oom);
                metrics.supervised.extend(self.application.supervised());
                Ok(AgentResponse::Metrics(metrics))
            }
            AgentRequest::SetEnvironment(request) => {
                // Its file is written, on a thread that may wait for the disk; an update that was
                // begun runs to its end.
                let environment = Arc::clone(&self.environment);
                return Box::pin(async move {
                    tokio::task::spawn_blocking(move || environment.set(&request))
                        .await
                        .map_err(|error| {
                            agentrun_agent_core::internal(format!(
                                "the update of the environment broke off: {error}"
                            ))
                        })?
                        .map(AgentResponse::EnvironmentSet)
                });
            }
            AgentRequest::GetApplication => {
                Ok(AgentResponse::Application(self.application.status()))
            }
            AgentRequest::StartApplication(request) => {
                let application = Arc::clone(&self.application);
                return Box::pin(async move {
                    application
                        .start(request)
                        .await
                        .map(AgentResponse::Application)
                });
            }
            AgentRequest::RestartApplication(request) => {
                let application = Arc::clone(&self.application);
                let key = operation.idempotency_key.to_string();
                return Box::pin(async move {
                    application
                        .restart(&key, &request)
                        .await
                        .map(AgentResponse::Application)
                });
            }
            AgentRequest::CreateWorkspace(request) => {
                return on_disk(&self.workspaces, move |workspaces| {
                    (workspaces.create(&request)).map(AgentResponse::WorkspaceCreated)
                });
            }
            AgentRequest::CommitWorkspace(request) => {
                return on_disk(&self.workspaces, move |workspaces| {
                    (workspaces.commit(&request.workspace_id))
                        .map(AgentResponse::WorkspaceCommitted)
                });
            }
            AgentRequest::DeleteWorkspace(request) => {
                return on_disk(&self.workspaces, move |workspaces| {
                    let deleted = workspaces.delete(&request.workspace_id)?;
                    let answer = WorkspaceDeleteResponse { deleted };
                    Ok(AgentResponse::WorkspaceDeleted(answer))
                });
            }
            AgentRequest::GetDiagnostics(request) => {
                if let Err(error) = crate::diagnostics::check(&request) {
                    return Box::pin(async move { Err(error) });
                }
                let recorder = self.diagnostics.clone();
                return off_thread("diagnostics", move || {
                    AgentResponse::Diagnostics(recorder.answer(&request))
                });
            }
            AgentRequest::GetSentryDumps(request) => {
                if let Err(error) = crate::diagnostics::check_dumps(&request) {
                    return Box::pin(async move { Err(error) });
                }
                let recorder = self.diagnostics.clone();
                return off_thread("sentry-dumps", move || {
                    AgentResponse::SentryDumps(recorder.dumps(&request))
                });
            }
            AgentRequest::ServeMetadata(request) => {
                let metadata = Arc::clone(&self.metadata);
                return Box::pin(async move { metadata.serve(request.document).await });
            }
            request => Err(agentrun_agent_core::unsupported(format!(
                "this guest does not run `{}` yet",
                request.operation()
            ))),
        };
        Box::pin(async move { answer })
    }

    fn operate_blocking(&self, operation: PlatformOperation) -> Result<AgentResponse, AgentError> {
        match operation.request {
            AgentRequest::QuiesceGuest(_) => self
                .seed
                .freezer
                .quiesce()
                .map(AgentResponse::GuestQuiesced),
            AgentRequest::ThawGuest(_) => self.seed.freezer.thaw().map(AgentResponse::GuestThawed),
            AgentRequest::HoldWorkload(request) => self
                .seed
                .hold
                .hold(&request)
                .map(AgentResponse::WorkloadHeld),
            AgentRequest::ReleaseWorkload(_) => {
                let released = self
                    .seed
                    .hold
                    .release()
                    .map(AgentResponse::WorkloadReleased);
                match released {
                    Ok(released) => self.mounted(Ok(released)),
                    Err(error) => Err(error),
                }
            }
            AgentRequest::PlaceNfsPlaceholders(request) => self.mounted(
                self.storage
                    .place_placeholders(&self.mounts(), &request)
                    .map(AgentResponse::NfsPlaceholdersPlaced),
            ),
            AgentRequest::MountNfs(request) => {
                let mounted = self.storage.mount_nfs(&self.mounts(), &request);
                // What a capture stopped finds its mounts, and runs on.
                let running = mounted.and_then(|mounted| self.seed.hold.release().map(|_| mounted));
                self.mounted(running.map(AgentResponse::NfsMounted))
            }
            AgentRequest::UnmountNfs(request) => self.mounted(
                self.storage
                    .unmount_nfs(&self.mounts(), &request)
                    .map(AgentResponse::NfsUnmounted),
            ),
            AgentRequest::MountToolkits(request) => self.mounted(
                self.storage
                    .mount_toolkits(&self.mounts(), &request)
                    .map(AgentResponse::ToolkitsMounted),
            ),
            AgentRequest::MountExport(request) => self.mounted(
                self.storage
                    .mount_export(&self.mounts(), &request)
                    .map(AgentResponse::ExportMounted),
            ),
            AgentRequest::MountFilesystems(request) => self.mounted(
                self.storage
                    .mount_filesystems(&self.mounts(), &request)
                    .map(AgentResponse::FilesystemsMounted),
            ),
            AgentRequest::UnmountFilesystems(request) => self.mounted(
                self.storage
                    .unmount_filesystems(&self.mounts(), &request)
                    .map(AgentResponse::FilesystemsUnmounted),
            ),
            AgentRequest::MountBlock(request) => self.mounted(
                self.storage
                    .mount_block(&self.mounts(), &request)
                    .map(AgentResponse::BlockMounted),
            ),
            AgentRequest::UnmountBlock(request) => self.mounted(
                self.storage
                    .unmount_block(&self.mounts(), &request)
                    .map(AgentResponse::BlockUnmounted),
            ),
            AgentRequest::WriteBackBlock(request) => self
                .storage
                .write_back_block(&self.mounts(), &request)
                .map(AgentResponse::BlockWrittenBack),
            AgentRequest::ReclaimGuest(request) => Ok(AgentResponse::GuestReclaimed(
                self.reclaim.run(&request, &self.storage.scratch_devices()),
            )),
            AgentRequest::SetOnlineVcpus(request) => {
                crate::cpus::Cpus::new(crate::cpus::CPU_DIR, crate::cpus::WRITE_BOUND)
                    .set_online(&request)
                    .map(AgentResponse::OnlineVcpusSet)
            }
            AgentRequest::SetOnlineMemory(request) => crate::memory::OnlineMemory::new(
                crate::memory::IOMEM,
                crate::memory::POLL,
                crate::memory::WAIT_BOUND,
            )
            .with_blocks(crate::memory::MEMORY_BLOCKS)
            .wait(&request)
            .and_then(|mut answer| {
                let applied = self.resize.apply(&self.guard)?;
                answer.reclaim_ranges = applied.reclaim_ranges;
                Ok(answer)
            })
            .map(AgentResponse::OnlineMemorySet),
            request => Err(agentrun_agent_core::unsupported(format!(
                "this guest does not run `{}` yet",
                request.operation()
            ))),
        }
    }

    fn sandbox_environment(&self) -> Vec<(String, String)> {
        self.environment.get().entries.into_iter().collect()
    }

    fn check_holds(&self) -> agentrun_agent_core::CheckHolds {
        self.seed
            .freezer
            .check_holds()
            .and(self.seed.hold.check_holds())
    }

    fn note(&self, line: &str) {
        crate::log::line(line);
    }
}

#[cfg(test)]
#[path = "platform.test.rs"]
mod tests;
