//! A route: the projection of one sandbox row the control process sends, and what a new
//! session meets at it.

use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;

use agentrun_identity::{ExecutionId, Run, SandboxId, Tenancy, Uuid};
use agentrun_node_channel::net::v1 as wire;
use http::HeaderValue;

pub use wire::{DataPlane, DesktopSystem, Lifecycle, ResumeMode};

use crate::desktop::DesktopPaths;
use crate::metrics::METRICS;

/// The credential of an SDK daemon, as the header that carries it.
#[derive(Clone, PartialEq, Eq)]
pub struct SdkCredential(HeaderValue);

impl SdkCredential {
    /// The credential `text`: 1 to 256 letters, digits, `.`, `_`, `~` and `-`. No request leaves
    /// without a daemon's credential, so what a header cannot carry is none.
    pub fn parse(text: &str) -> Option<SdkCredential> {
        let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"._~-".contains(&byte);
        if !(1..=256).contains(&text.len()) || !text.bytes().all(plain) {
            return None;
        }
        let mut value = HeaderValue::from_str(text).ok()?;
        value.set_sensitive(true);
        Some(SdkCredential(value))
    }

    /// The header's value.
    pub fn header(&self) -> &HeaderValue {
        &self.0
    }

    fn text(&self) -> String {
        self.0.to_str().unwrap_or_default().to_owned()
    }
}

impl std::fmt::Debug for SdkCredential {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SdkCredential(..)")
    }
}

/// The SDK daemon's route of a sandbox whose template runs one.
#[derive(Clone, PartialEq, Eq)]
pub struct SdkRoute {
    /// The daemon's port.
    pub port: u16,
    /// Which daemon: one more for each that replaced another.
    pub epoch: u64,
    /// The credential the daemon was initialized with; `None` while the route is closed.
    pub credential: Option<SdkCredential>,
}

impl SdkRoute {
    /// Whether the route is closed: the daemon starts, initializes or is replaced.
    pub fn is_closed(&self) -> bool {
        self.credential.is_none()
    }
}

impl std::fmt::Debug for SdkRoute {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The credential never prints.
        f.debug_struct("SdkRoute")
            .field("port", &self.port)
            .field("epoch", &self.epoch)
            .field("closed", &self.is_closed())
            .finish()
    }
}

/// One sandbox's route, as its row last committed it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    /// The sandbox.
    pub sandbox_id: SandboxId,
    /// The lifecycle state. A state this build does not know is `Unspecified`, which takes no
    /// session.
    pub state: Lifecycle,
    /// How a paused sandbox resumes.
    pub resume_mode: Option<ResumeMode>,
    /// Whether traffic may wake the sandbox while it is paused; `None` where the control
    /// process does not say, and the resume mode alone decides.
    pub auto_resume: Option<bool>,
    /// The hybrid vsock socket of the VMM serving the guest, while one does.
    pub vsock: Option<PathBuf>,
    /// The run the row is at; `None` for a row with none.
    pub run: Option<Run>,
    /// The SDK daemon's route.
    pub sdk: Option<SdkRoute>,
    /// Whether the control process lets a new session reach the guest.
    pub data_plane: DataPlane,
    /// The display and pointer devices of a desktop guest's VMM, while one serves it.
    pub desktop: Option<DesktopPaths>,
    /// Whose desktop the guest shows, in every state; `Unspecified` for none.
    pub desktop_system: DesktopSystem,
}

/// Why a projected route is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RouteRefusal {
    /// The sandbox ID does not parse.
    SandboxId,
    /// The execution ID is neither empty nor 16 bytes.
    ExecutionId,
    /// The SDK port is not 1 to 65535.
    SdkPort,
}

impl RouteRefusal {
    /// The refusal's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            RouteRefusal::SandboxId => "the sandbox ID does not parse",
            RouteRefusal::ExecutionId => "the execution ID is not 16 bytes",
            RouteRefusal::SdkPort => "the SDK port is not 1 to 65535",
        }
    }
}

impl Route {
    /// The route of a projected row.
    pub fn from_wire(route: wire::Route) -> Result<Route, RouteRefusal> {
        let sandbox_id =
            SandboxId::parse(&route.sandbox_id).map_err(|_| RouteRefusal::SandboxId)?;
        let state = Lifecycle::try_from(route.state).unwrap_or(Lifecycle::Unspecified);
        let resume_mode = route
            .resume_mode
            .and_then(|mode| ResumeMode::try_from(mode).ok())
            .filter(|mode| *mode != ResumeMode::Unspecified);
        let run = run_of(route.tenancy, &route.execution_id).ok_or(RouteRefusal::ExecutionId)?;
        let sdk = match route.sdk {
            None => None,
            Some(sdk) => Some(SdkRoute {
                port: u16::try_from(sdk.port)
                    .ok()
                    .filter(|port| *port != 0)
                    .ok_or(RouteRefusal::SdkPort)?,
                epoch: sdk.epoch,
                credential: sdk.credential.as_deref().and_then(SdkCredential::parse),
            }),
        };
        Ok(Route {
            sandbox_id,
            state,
            resume_mode,
            auto_resume: route.auto_resume,
            vsock: route.vsock.filter(|path| !path.is_empty()).map(path_of),
            run,
            sdk,
            data_plane: DataPlane::try_from(route.data_plane).unwrap_or(DataPlane::Unspecified),
            desktop: route.desktop.map(|desktop| DesktopPaths {
                framebuffer: path_of(desktop.framebuffer),
                tablet: path_of(desktop.tablet),
            }),
            desktop_system: DesktopSystem::try_from(route.desktop_system)
                .unwrap_or(DesktopSystem::Unspecified),
        })
    }

    /// The route that the control process states with `route`. One that this build cannot read is
    /// a closed one and not a missing one: the sandbox is on this node, and nobody who looks for
    /// it elsewhere finds it. None where it does not even name a sandbox.
    pub fn stated(route: wire::Route) -> Option<Route> {
        let sandbox_id = SandboxId::parse(&route.sandbox_id).ok();
        match Route::from_wire(route) {
            Ok(route) => Some(route),
            Err(refusal) => {
                METRICS.routes_unreadable_total.inc();
                let sandbox = sandbox_id.map(tracing::field::display);
                tracing::warn!(sandbox, reason = refusal.as_str(), "a route cannot be read");
                sandbox_id.map(Route::closed)
            }
        }
    }

    /// The route of a sandbox that takes no session.
    fn closed(sandbox_id: SandboxId) -> Route {
        Route {
            sandbox_id,
            state: Lifecycle::Unspecified,
            resume_mode: None,
            auto_resume: None,
            vsock: None,
            run: None,
            sdk: None,
            data_plane: DataPlane::Held,
            desktop: None,
            desktop_system: DesktopSystem::Unspecified,
        }
    }

    /// The route as the channel spells it.
    pub fn to_wire(&self) -> wire::Route {
        wire::Route {
            sandbox_id: self.sandbox_id.to_string(),
            state: self.state as i32,
            resume_mode: self.resume_mode.map(|mode| mode as i32),
            vsock: self.vsock.as_ref().map(|path| bytes_of(path)),
            tenancy: self.run.map_or(0, |run| run.tenancy.0),
            execution_id: self
                .run
                .map(|run| run.execution.as_bytes().to_vec())
                .unwrap_or_default(),
            sdk: self.sdk.as_ref().map(|sdk| wire::SdkRoute {
                port: u32::from(sdk.port),
                epoch: sdk.epoch,
                credential: sdk.credential.as_ref().map(SdkCredential::text),
            }),
            data_plane: self.data_plane as i32,
            auto_resume: self.auto_resume,
            desktop: self.desktop.as_ref().map(|desktop| wire::DesktopDevices {
                framebuffer: bytes_of(&desktop.framebuffer),
                tablet: bytes_of(&desktop.tablet),
            }),
            desktop_system: self.desktop_system as i32,
        }
    }

    /// What a new session meets at this route.
    pub fn meets(&self) -> Meets {
        match self.state {
            Lifecycle::Running | Lifecycle::Snapshotting | Lifecycle::Forking => {
                if self.data_plane == DataPlane::Open {
                    Meets::Reach
                } else {
                    Meets::Held
                }
            }
            // An archive in flight is settled by the resume first, on the node.
            Lifecycle::PausedLocalReady | Lifecycle::Archiving => {
                match (self.resume_mode, self.run) {
                    (Some(ResumeMode::MemoryRestore), Some(run))
                        if self.auto_resume != Some(false) =>
                    {
                        Meets::Wake(run)
                    }
                    _ => Meets::ExplicitResume,
                }
            }
            Lifecycle::Creating
            | Lifecycle::CreatingFromArtifact
            | Lifecycle::Resuming
            | Lifecycle::RollingBack => Meets::OnItsWay,
            Lifecycle::TerminalLocal => Meets::Ended,
            Lifecycle::Pausing => Meets::Pausing,
            Lifecycle::Killing | Lifecycle::Quarantined | Lifecycle::Unspecified => Meets::State,
        }
    }

    /// Whether the route is on its way to running: a request that meets it waits for the next.
    pub fn is_on_its_way(&self) -> bool {
        self.meets() == Meets::OnItsWay
    }
}

/// A path the channel carries as bytes.
fn path_of(bytes: Vec<u8>) -> PathBuf {
    PathBuf::from(OsString::from_vec(bytes))
}

/// A path as the channel carries it.
fn bytes_of(path: &std::path::Path) -> Vec<u8> {
    path.as_os_str().as_bytes().to_vec()
}

/// The run of a row's tenancy and execution ID, `None` inside where the row has none; `None`
/// outside where the execution ID is malformed.
fn run_of(tenancy: u64, execution: &[u8]) -> Option<Option<Run>> {
    if execution.is_empty() {
        return Some(None);
    }
    let bytes = <[u8; 16]>::try_from(execution).ok()?;
    Some(Some(Run {
        tenancy: Tenancy(tenancy),
        execution: ExecutionId::from_uuid(Uuid::from_bytes(bytes)),
    }))
}

/// The run a resume started, from its answer.
pub(crate) fn resumed_run(resumed: &wire::ResumedTo) -> Option<Run> {
    run_of(resumed.tenancy, &resumed.execution_id).flatten()
}

/// What a new session meets at a route.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Meets {
    /// The guest: running, snapshotting or forking with its data plane open.
    Reach,
    /// A paused sandbox that traffic wakes, on the run it paused on.
    Wake(Run),
    /// A paused sandbox that only an explicit resume resumes.
    ExplicitResume,
    /// A route on its way to running: the request waits for the next.
    OnItsWay,
    /// A pause that runs: the request waits for the next route, `paused`, which it may wake, or
    /// `running`.
    Pausing,
    /// A state that takes no session.
    State,
    /// A reachable state whose data plane the control process holds.
    Held,
    /// A terminal row: the node does not hold the sandbox.
    Ended,
}

#[cfg(test)]
#[path = "route.test.rs"]
mod tests;
