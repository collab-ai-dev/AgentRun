//! The desktop's system calls over Win32. Every unsafe call is in the smallest function around
//! it, with its `// SAFETY:` comment.

mod account;
mod certificate;
mod listener;
mod sessions;

use std::time::Duration;

use agentrun_desktop_protocol::{CertificatePin, DesktopPassword};

use crate::error::{Error, system};
use crate::system::{DesktopSystem, ListenerCertificate};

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

/// The Windows desktop.
#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsDesktop;

impl DesktopSystem for WindowsDesktop {
    fn image_marker(&self) -> Result<Option<u32>, Error> {
        listener::image_marker()
    }

    fn ensure_account(&self, username: &str, password: &DesktopPassword) -> Result<(), Error> {
        account::ensure(username, password)
    }

    fn disable_account(&self, username: &str) -> Result<(), Error> {
        account::disable(username)
    }

    fn delete_account(&self, username: &str) -> Result<(), Error> {
        account::delete(username)
    }

    fn create_certificate(&self, previous: Option<&str>) -> Result<ListenerCertificate, Error> {
        if let Some(previous) = previous {
            certificate::delete(previous)?;
        }
        let created = certificate::create()?;
        listener::bind_certificate(&created.sha1)?;
        Ok(ListenerCertificate {
            pin: created.pin,
            thumbprint: crate::record::hex(&created.sha1),
        })
    }

    fn certificate_pin(&self, thumbprint: &str) -> Result<Option<CertificatePin>, Error> {
        certificate::pin(thumbprint)
    }

    fn delete_certificate(&self, thumbprint: &str) -> Result<(), Error> {
        certificate::delete(thumbprint)
    }

    fn open_listener(&self) -> Result<(), Error> {
        listener::open()
    }

    fn deny_sessions(&self) -> Result<(), Error> {
        listener::deny()
    }

    fn disconnect(&self, username: &str) -> Result<(), Error> {
        sessions::disconnect(username)
    }

    fn log_off(&self, username: &str, wait: Duration) -> Result<(), Error> {
        sessions::log_off(username, wait)
    }

    fn stop_listener(&self) -> Result<(), Error> {
        listener::stop()
    }
}
