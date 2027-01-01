//! The macOS platforms under the agent core: [`MacosGuest`] behind the agent port, and
//! [`ManagementPort`] behind the management port. Both share [`MacosCore`]: the readiness
//! evidence, the boot marks and the service's binding.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use agentrun_agent_core::{
    BoxFuture, DownloadSource, GuestPlatform, LaunchSpec, PlatformOperation, ReadyEvidence,
    SpawnError, SpawnedProcess, UploadOpen, UploadSink,
};
use agentrun_agent_state::SeedPlan;
use agentrun_guest_wire::operations::{
    AgentRequest, AgentResponse, BootMarks, FileStatRequest, FileStatResponse, RootfsState,
};
use agentrun_guest_wire::{AgentError, AgentErrorCode};

use crate::profile::{Port, ProfileAdmission};
use crate::service::Service;

/// What both ports share.
#[derive(Debug)]
pub struct MacosCore {
    /// The root's evidence, read at the start.
    pub rootfs: RootfsState,
    /// The uptime at the agent's start.
    pub agent_start_uptime_us: u64,
    /// The uptime at the listeners' bind, once bound.
    pub ready_uptime_us: AtomicU64,
    /// The service's binding.
    pub service: Arc<Service>,
}

impl MacosCore {
    /// A core over `service`, started at `agent_start_uptime_us`.
    pub fn new(
        rootfs: RootfsState,
        agent_start_uptime_us: u64,
        service: Arc<Service>,
    ) -> MacosCore {
        MacosCore {
            rootfs,
            agent_start_uptime_us,
            ready_uptime_us: AtomicU64::new(0),
            service,
        }
    }

    fn evidence(&self) -> ReadyEvidence {
        ReadyEvidence {
            boot: BootMarks {
                agent_start_uptime_us: self.agent_start_uptime_us,
                ready_uptime_us: self.ready_uptime_us.load(Ordering::Acquire),
            },
            rootfs: self.rootfs.clone(),
            vm_generation_device: false,
            hooks: None,
        }
    }
}

/// A seed would name a run beside the service's binding, whose sandbox, network and randomness
/// it does not carry.
fn no_seed() -> AgentError {
    agentrun_agent_core::unsupported(
        "a macOS guest takes no restore seed: the node binds its new run on the management port",
    )
}

/// The platform behind the agent port: exec, sessions without a PTY, files and the profile's
/// refusals.
#[derive(Debug)]
pub struct MacosGuest {
    core: Arc<MacosCore>,
    #[cfg(target_os = "macos")]
    launcher: crate::spawn::Launcher,
}

impl MacosGuest {
    /// The platform over `core`, whose starts hold `gate`. Must run on the runtime.
    #[cfg(target_os = "macos")]
    pub fn new(core: Arc<MacosCore>, gate: crate::spawn::SpawnGate) -> std::io::Result<MacosGuest> {
        let exits = crate::spawn::ExitWatcher::start(&gate)?;
        Ok(MacosGuest {
            core,
            launcher: crate::spawn::Launcher { gate, exits },
        })
    }

    /// The platform over `core`: off macOS it starts no process.
    #[cfg(not(target_os = "macos"))]
    pub fn new(
        core: Arc<MacosCore>,
        _gate: crate::spawn::SpawnGate,
    ) -> std::io::Result<MacosGuest> {
        Ok(MacosGuest { core })
    }

    /// The shared core.
    pub fn core(&self) -> &Arc<MacosCore> {
        &self.core
    }
}

impl GuestPlatform for MacosGuest {
    fn build(&self) -> String {
        crate::BUILD.to_string()
    }

    fn ready_evidence(&self) -> ReadyEvidence {
        self.core.evidence()
    }

    fn uptime_us(&self) -> u64 {
        crate::clock::uptime_us()
    }

    fn take_seed(&self, _plan: &SeedPlan) -> Result<(), AgentError> {
        Err(no_seed())
    }

    fn bound_restore_id(&self) -> Option<String> {
        self.core.service.restore_id()
    }

    fn spawn(&self, spec: LaunchSpec) -> BoxFuture<Result<SpawnedProcess, SpawnError>> {
        if let Err(refusal) = ProfileAdmission::check_launch(&spec) {
            return Box::pin(async move { Err(SpawnError::refused(refusal)) });
        }
        #[cfg(target_os = "macos")]
        {
            let launcher = self.launcher.clone();
            Box::pin(async move {
                // Every thread of the runtime is raised: a program starts from one that is not.
                // The pipes of the program are the runtime's to wake all the same.
                let runtime = tokio::runtime::Handle::current();
                let (done, result) = tokio::sync::oneshot::channel();
                std::thread::Builder::new()
                    .name("agentrun-start".to_owned())
                    .spawn(move || {
                        let _entered = runtime.enter();
                        let _ = done.send(launcher.start(spec));
                    })
                    .map_err(|error| {
                        SpawnError::refused(agentrun_agent_core::exhausted(format!(
                            "cannot start a thread for the command: {error}"
                        )))
                    })?;
                result.await.unwrap_or_else(|_| {
                    Err(SpawnError {
                        error: agentrun_agent_core::internal("the start stopped"),
                        indeterminate: true,
                    })
                })
            })
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = spec;
            Box::pin(async move {
                Err(SpawnError::refused(agentrun_agent_core::unsupported(
                    "this system is no macOS guest",
                )))
            })
        }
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
        let refusal = ProfileAdmission::refusal(operation.name(), Port::Agent);
        Box::pin(async move { Err(refusal) })
    }

    fn operate_blocking(&self, operation: PlatformOperation) -> Result<AgentResponse, AgentError> {
        Err(ProfileAdmission::refusal(operation.name(), Port::Agent))
    }

    fn note(&self, line: &str) {
        crate::log::line(line);
    }
}

/// The platform behind the management port: the service's binding and nothing else.
#[derive(Debug)]
pub struct ManagementPort {
    core: Arc<MacosCore>,
}

impl ManagementPort {
    /// The platform over `core`.
    pub fn new(core: Arc<MacosCore>) -> ManagementPort {
        ManagementPort { core }
    }
}

fn management_only() -> AgentError {
    agentrun_agent_core::refusal(
        AgentErrorCode::PermissionDenied,
        "the management port takes only the service's binding",
    )
}

impl GuestPlatform for ManagementPort {
    fn build(&self) -> String {
        crate::BUILD.to_string()
    }

    fn ready_evidence(&self) -> ReadyEvidence {
        self.core.evidence()
    }

    fn uptime_us(&self) -> u64 {
        crate::clock::uptime_us()
    }

    fn take_seed(&self, _plan: &SeedPlan) -> Result<(), AgentError> {
        Err(no_seed())
    }

    fn bound_restore_id(&self) -> Option<String> {
        self.core.service.restore_id()
    }

    fn spawn(&self, _spec: LaunchSpec) -> BoxFuture<Result<SpawnedProcess, SpawnError>> {
        Box::pin(async move { Err(SpawnError::refused(management_only())) })
    }

    fn open_upload(&self, _open: &UploadOpen) -> Result<Box<dyn UploadSink>, AgentError> {
        Err(management_only())
    }

    fn open_download(&self, _path: &str) -> Result<(Box<dyn DownloadSource>, u64), AgentError> {
        Err(management_only())
    }

    fn stat(&self, _request: &FileStatRequest) -> Result<FileStatResponse, AgentError> {
        Err(management_only())
    }

    fn operate(
        &self,
        operation: PlatformOperation,
    ) -> BoxFuture<Result<AgentResponse, AgentError>> {
        let service = Arc::clone(&self.core.service);
        match operation.request {
            AgentRequest::ServiceBootstrap(request) => Box::pin(async move {
                service
                    .bootstrap(request)
                    .await
                    .map(AgentResponse::ServiceBootstrapped)
            }),
            AgentRequest::ServiceResume(request) => Box::pin(async move {
                service
                    .resume(request)
                    .await
                    .map(AgentResponse::ServiceResumed)
            }),
            request => {
                let refusal = ProfileAdmission::refusal(request.operation(), Port::Management);
                Box::pin(async move { Err(refusal) })
            }
        }
    }

    fn operate_blocking(&self, operation: PlatformOperation) -> Result<AgentResponse, AgentError> {
        Err(ProfileAdmission::refusal(
            operation.name(),
            Port::Management,
        ))
    }

    fn note(&self, line: &str) {
        crate::log::line(line);
    }
}

#[cfg(test)]
#[path = "platform.test.rs"]
mod tests;
