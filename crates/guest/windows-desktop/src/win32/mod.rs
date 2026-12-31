//! The desktop's system calls over Win32. Every unsafe call is in the smallest function around
//! it, with its `// SAFETY:` comment.

mod account;
mod certificate;
mod listener;
mod sessions;

use std::os::windows::ffi::OsStrExt as _;
use std::path::Path;
use std::time::Duration;

use agentrun_desktop_protocol::{CertificatePin, DesktopPassword};
use windows_sys::Win32::Storage::FileSystem::{
    MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
};

use crate::error::{Error, system};
use crate::system::{Clock, DesktopSystem, SystemClock};

/// `text` as a NUL-ended UTF-16 string.
pub(crate) fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// The text of a NUL-ended UTF-16 buffer.
pub(crate) fn from_wide(units: &[u16]) -> String {
    let end = units
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

/// The error of a Win32 call that answered `status`.
pub(crate) fn failed(action: &str, status: u32) -> Error {
    system(action)(std::io::Error::from_raw_os_error(status as i32))
}

/// The error of a Win32 call whose thread error says why.
pub(crate) fn last_failed(action: &str) -> Error {
    system(action)(std::io::Error::last_os_error())
}

/// Moves `from` over `to`; with `is_durable`, the move is on disk when this returns.
#[allow(unsafe_code)]
pub(crate) fn replace_file(from: &Path, to: &Path, is_durable: bool) -> std::io::Result<()> {
    let path = |path: &Path| -> Vec<u16> {
        path.as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    };
    let (from, to) = (path(from), path(to));
    let flags = MOVEFILE_REPLACE_EXISTING
        | if is_durable {
            MOVEFILE_WRITE_THROUGH
        } else {
            0
        };
    // SAFETY: both paths are NUL-ended and outlive the call.
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), flags) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

/// The Windows desktop.
#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsDesktop {
    clock: SystemClock,
}

impl Clock for WindowsDesktop {
    fn elapsed(&self) -> Duration {
        self.clock.elapsed()
    }

    fn pause(&self, interval: Duration) {
        self.clock.pause(interval);
    }
}

impl DesktopSystem for WindowsDesktop {
    fn image_marker(&self) -> Result<Option<u32>, Error> {
        listener::image_marker()
    }

    fn account_mark(&self, username: &str) -> Result<Option<String>, Error> {
        account::mark(username)
    }

    fn create_account(
        &self,
        username: &str,
        mark: &str,
        password: &DesktopPassword,
    ) -> Result<(), Error> {
        account::create(username, mark, password)
    }

    fn mark_account(&self, username: &str, mark: &str) -> Result<(), Error> {
        account::set_mark(username, mark)
    }

    fn set_password(&self, username: &str, password: &DesktopPassword) -> Result<(), Error> {
        account::set_password(username, password)
    }

    fn join_groups(&self, username: &str) -> Result<(), Error> {
        account::join_groups(username)
    }

    fn enable_account(&self, username: &str) -> Result<(), Error> {
        account::enable(username)
    }

    fn disable_account(&self, username: &str) -> Result<(), Error> {
        account::disable(username)
    }

    fn delete_account(&self, username: &str) -> Result<(), Error> {
        account::delete(username)
    }

    fn deny_sessions(&self) -> Result<(), Error> {
        listener::deny()
    }

    fn stop_listener(&self) -> Result<(), Error> {
        listener::stop(&self.clock)
    }

    fn clear_certificates(&self) -> Result<(), Error> {
        certificate::clear()?;
        listener::name_no_certificate()
    }

    fn configure_listener(&self) -> Result<(), Error> {
        listener::configure()
    }

    fn start_listener(&self) -> Result<(), Error> {
        listener::start(&self.clock)
    }

    fn listener_pin(&self) -> Result<Option<CertificatePin>, Error> {
        if !listener::accepts()? {
            return Ok(None);
        }
        Ok(certificate::pin())
    }

    fn disconnect(&self, username: &str) -> Result<(), Error> {
        sessions::disconnect(username)
    }

    fn log_off(&self, username: &str, wait: Duration) -> Result<(), Error> {
        sessions::log_off(username, wait, &self.clock)
    }
}
