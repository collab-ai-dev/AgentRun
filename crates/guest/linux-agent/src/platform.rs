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
    AgentRequest, AgentResponse, BootMarks, FileStatRequest, FileStatResponse, RootfsState,
};
use parking_lot::Mutex;

use crate::guard::GuardShared;
use crate::metadata::MetadataServer;
use crate::metrics::collect;
use crate::oom::OomRecord;
use crate::seed::SeedTaker;
use crate::spawn::{Births, Launcher, drive, start_blocking};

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
    /// The sandbox environment the agent holds.
    pub environment: Mutex<crate::application::Environment>,
    /// Where the environment is published.
    pub environment_file: std::path::PathBuf,
    /// The template's application.
    pub application: Arc<crate::application::Application<crate::application::LinuxAppHost>>,
    /// The storage mounts the node asked for.
    pub storage: crate::storage::Storage,
    /// What a memory resize writes once the plugged memory is online.
    pub resize: crate::memory::Resize,
    /// The reclaim steps before a capture.
    pub reclaim: crate::reclaim::Reclaim,
    /// The diagnostics recorder.
    pub diagnostics: crate::diagnostics::Recorder,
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
    /// The redirect, while it is attached.
    pub redirect: Mutex<Option<std::os::fd::OwnedFd>>,
}

impl Metadata {
    /// Serves `document`; the first document starts the server and its redirect.
    pub async fn serve(&self, document: String) -> Result<AgentResponse, AgentError> {
        let mut server = self.server.lock().await;
        match server.as_ref() {
            Some(server) => server.replace(document),
            None => {
                let started = MetadataServer::start(document, token())
                    .await
                    .map_err(|error| {
                        agentrun_agent_core::internal(format!("cannot serve the metadata: {error}"))
                    })?;
                #[cfg(target_os = "linux")]
                if let Some(cgroup) = &self.cgroup {
                    match crate::metadata::attach_redirect(cgroup, started.port()) {
                        Ok(program) => *self.redirect.lock() = Some(program),
                        Err(error) => {
                            return Err(agentrun_agent_core::internal(format!(
                                "cannot redirect the metadata address: {error}"
                            )));
                        }
                    }
                }
                *server = Some(started);
            }
        }
        Ok(AgentResponse::MetadataServed)
    }
}

impl GuestPlatform for LinuxGuest {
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
            // A new restore forgets the recording.
            self.diagnostics.forget();
        }
        Ok(())
    }

    fn spawn(&self, spec: LaunchSpec) -> BoxFuture<Result<SpawnedProcess, SpawnError>> {
        let launcher = self.launcher.clone();
        let on_birth = launcher.clone();
        let started = self.births.run(move || start_blocking(&on_birth, spec));
        Box::pin(async move {
            match started.await {
                Some(Ok(started)) => drive(&launcher, started),
                Some(Err(error)) => Err(error),
                None => Err(SpawnError::refused(agentrun_agent_core::internal(
                    "the birth threads stopped",
                ))),
            }
        })
    }

    fn open_upload(&self, open: &UploadOpen) -> Result<Box<dyn UploadSink>, AgentError> {
        agentrun_agent_core::files::open_upload(open)
    }

    fn open_download(&self, path: &str) -> Result<(Box<dyn DownloadSource>, u64), AgentError> {
        agentrun_agent_core::files::open_download(path)
    }

    fn stat(&self, request: &FileStatRequest) -> Result<FileStatResponse, AgentError> {
        agentrun_agent_core::files::stat(request)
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
                Ok(AgentResponse::MemoryGuardSet)
            }
            AgentRequest::GetMetrics => {
                Ok(AgentResponse::Metrics(collect(self.uptime_us(), &self.oom)))
            }
            AgentRequest::SetEnvironment(request) => {
                let held = self.environment.lock().clone();
                match held.apply(&request) {
                    Ok(next) => {
                        // The file is published before the map is acknowledged.
                        match crate::env_file::publish(&self.environment_file, &next.file()) {
                            Ok(()) => {
                                let snapshot = next.snapshot();
                                *self.environment.lock() = next;
                                Ok(AgentResponse::EnvironmentSet(snapshot))
                            }
                            Err(error) => Err(agentrun_agent_core::internal(format!(
                                "cannot publish the environment: {error}"
                            ))),
                        }
                    }
                    Err(error) => Err(error),
                }
            }
            AgentRequest::GetApplication => {
                let environment = self.environment.lock().clone();
                Ok(AgentResponse::Application(
                    self.application.status(&environment),
                ))
            }
            AgentRequest::StartApplication(request) => {
                let application = Arc::clone(&self.application);
                let environment = self.environment.lock().clone();
                return Box::pin(async move {
                    application
                        .start(request, &environment)
                        .await
                        .map(AgentResponse::Application)
                });
            }
            AgentRequest::RestartApplication(request) => {
                let application = Arc::clone(&self.application);
                let environment = self.environment.lock().clone();
                let key = operation.idempotency_key.to_string();
                return Box::pin(async move {
                    application
                        .restart(&key, &request, &environment)
                        .await
                        .map(AgentResponse::Application)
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
            AgentRequest::PlaceNfsPlaceholders(request) => {
                std::fs::read_to_string("/proc/self/mountinfo")
                    .map_err(|error| {
                        agentrun_agent_core::internal(format!("cannot read the mounts: {error}"))
                    })
                    .and_then(|mountinfo| {
                        crate::placeholders::place_placeholders(&request, &mountinfo)
                            .map_err(agentrun_agent_core::invalid)
                    })
                    .map(AgentResponse::NfsPlaceholdersPlaced)
            }
            AgentRequest::MountNfs(request) => self
                .storage
                .mount_nfs(&crate::storage::KernelMounts, &request)
                .map(AgentResponse::NfsMounted),
            AgentRequest::UnmountNfs(request) => self
                .storage
                .unmount_nfs(&crate::storage::KernelMounts, &request)
                .map(AgentResponse::NfsUnmounted),
            AgentRequest::MountToolkits(request) => self
                .storage
                .mount_toolkits(&crate::storage::KernelMounts, &request)
                .map(AgentResponse::ToolkitsMounted),
            AgentRequest::MountExport(request) => self
                .storage
                .mount_export(&crate::storage::KernelMounts, &request)
                .map(AgentResponse::ExportMounted),
            AgentRequest::MountFilesystems(request) => self
                .storage
                .mount_filesystems(&crate::storage::KernelMounts, &request)
                .map(AgentResponse::FilesystemsMounted),
            AgentRequest::UnmountFilesystems(request) => self
                .storage
                .unmount_filesystems(&crate::storage::KernelMounts, &request)
                .map(AgentResponse::FilesystemsUnmounted),
            AgentRequest::MountBlock(request) => self
                .storage
                .mount_block(&crate::storage::KernelMounts, &request)
                .map(AgentResponse::BlockMounted),
            AgentRequest::UnmountBlock(request) => self
                .storage
                .unmount_block(&crate::storage::KernelMounts, &request)
                .map(AgentResponse::BlockUnmounted),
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
        self.environment
            .lock()
            .entries
            .iter()
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect()
    }

    fn checks_held(&self) -> bool {
        self.seed.freezer.holds()
    }

    fn note(&self, line: &str) {
        crate::log::line(line);
    }
}

#[cfg(test)]
#[path = "platform.test.rs"]
mod tests;
