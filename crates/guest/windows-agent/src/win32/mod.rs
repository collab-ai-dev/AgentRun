//! The platform over Win32. Every unsafe call is in the smallest function around it, with its
//! `// SAFETY:` comment; the rules each call follows are the crate's pure modules.

mod net;
mod process;
pub mod service;
mod system;
pub mod vsock;

use std::io;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::path::Path;

use agentrun_guest_wire::AgentError;
use agentrun_guest_wire::operations::{FileStatRequest, FileStatResponse};
use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE};

use crate::binding::Generation;
use crate::network::NetworkPlan;
use crate::platform::{
    DownloadSource, LaunchSpec, Platform, Readiness, SpawnError, Spawned, UploadOpen, UploadSink,
};
use crate::{desktop, files, paths};

/// Takes ownership of a handle Windows just returned, refusing a null or invalid one.
#[allow(unsafe_code)]
pub(crate) fn owned(raw: HANDLE) -> io::Result<OwnedHandle> {
    if raw.is_null() || raw == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `raw` is a valid handle the caller just received from Windows and owns alone;
    // the returned value closes it once.
    Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
}

/// A line for a debugger's output: the service has no console.
#[allow(unsafe_code)]
pub(crate) fn note(line: &str) {
    let text = crate::command_line::wide(&format!("agentrun-agent-windows: {line}\n"));
    // SAFETY: `text` is a NUL-ended UTF-16 string that outlives the call.
    unsafe { windows_sys::Win32::System::Diagnostics::Debug::OutputDebugStringW(text.as_ptr()) };
}

/// The Windows platform.
#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsPlatform;

impl Platform for WindowsPlatform {
    fn build(&self) -> String {
        crate::build()
    }

    fn uptime_us(&self) -> u64 {
        system::uptime_us()
    }

    fn readiness(&self) -> Result<Readiness, AgentError> {
        system::readiness()
    }

    fn check_path(&self, path: &str) -> Result<(), AgentError> {
        paths::check_drive_path(path)
    }

    fn spawn(&self, spec: &LaunchSpec) -> Result<Spawned, SpawnError> {
        process::spawn(spec)
    }

    fn open_upload(&self, open: &UploadOpen) -> Result<Box<dyn UploadSink>, AgentError> {
        files::open_upload(open)
    }

    fn open_download(&self, path: &str) -> Result<(Box<dyn DownloadSource>, u64), AgentError> {
        files::open_download(path)
    }

    fn stat(&self, request: &FileStatRequest) -> Result<FileStatResponse, AgentError> {
        files::stat(request)
    }

    fn now_unix_nanos(&self) -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| {
                u64::try_from(since.as_nanos()).unwrap_or(u64::MAX)
            })
    }

    fn set_clock(&self, unix_nanos: u64) -> Result<(), AgentError> {
        system::set_clock(unix_nanos)
    }

    fn apply_network(&self, plan: &NetworkPlan) -> Result<(), AgentError> {
        net::apply(plan)
    }

    fn generation_counter(&self) -> Result<Generation, AgentError> {
        system::generation_counter()
    }

    fn has_desktop(&self) -> bool {
        desktop::has_desktop(Path::new(desktop::OWNERSHIP_RECORD))
    }

    fn revoke_desktop(&self, sandbox_id: &str) -> Result<(), AgentError> {
        let helper = agentrun_desktop_protocol::Helper::Windows.path();
        desktop::revoke(Path::new(helper), sandbox_id, desktop::HELPER_DEADLINE)
    }

    fn note(&self, line: &str) {
        note(line);
    }
}
