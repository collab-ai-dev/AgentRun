//! What the desktop's setup asks of the system: the image's marker, the account, the listener's
//! certificate, the RDP listener and the sessions. The Windows implementation is the `win32`
//! module; elsewhere every call is refused.

use std::time::Duration;

use agentrun_desktop_protocol::{CertificatePin, DesktopPassword};

use crate::error::{Error, UnsupportedSnafu};

/// The registry marker a prepared desktop image carries.
pub const IMAGE_MARKER_KEY: &str = r"SOFTWARE\AgentRun";

/// The marker's value name.
pub const IMAGE_MARKER_VALUE: &str = "DesktopImageVersion";

/// The marker's value in an image this helper serves.
pub const IMAGE_MARKER: u32 = 1;

/// How long a close waits for the account's session to log off.
pub const LOGOFF_WAIT: Duration = Duration::from_secs(30);

/// A listener certificate: its SHA-256, which clients pin, and its SHA-1 thumbprint, which names
/// it to Windows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListenerCertificate {
    /// The pin.
    pub pin: CertificatePin,
    /// The thumbprint, in lowercase hex.
    pub thumbprint: String,
}

/// The system calls of a desktop's setup and teardown.
pub trait DesktopSystem {
    /// The image's desktop marker, if it carries one.
    fn image_marker(&self) -> Result<Option<u32>, Error>;

    /// Creates the account, or sets its password and enables it: a member of Users and Remote
    /// Desktop Users, never an administrator.
    fn ensure_account(&self, username: &str, password: &DesktopPassword) -> Result<(), Error>;

    /// Disables the account.
    fn disable_account(&self, username: &str) -> Result<(), Error>;

    /// Deletes the account; a missing one is deleted.
    fn delete_account(&self, username: &str) -> Result<(), Error>;

    /// Creates an instance certificate and its key, replacing `previous`, and binds it to the
    /// listener.
    fn create_certificate(&self, previous: Option<&str>) -> Result<ListenerCertificate, Error>;

    /// The pin of the certificate whose thumbprint is `thumbprint`, if the system holds it.
    fn certificate_pin(&self, thumbprint: &str) -> Result<Option<CertificatePin>, Error>;

    /// Deletes the certificate and its key; a missing one is deleted.
    fn delete_certificate(&self, thumbprint: &str) -> Result<(), Error>;

    /// Opens the listener: RDP with TLS and network-level authentication, sessions allowed, the
    /// terminal service running.
    fn open_listener(&self) -> Result<(), Error>;

    /// Denies new sessions.
    fn deny_sessions(&self) -> Result<(), Error>;

    /// Disconnects the account's sessions: a clone's copied transport.
    fn disconnect(&self, username: &str) -> Result<(), Error>;

    /// Logs the account's sessions off, waiting at most `wait`.
    fn log_off(&self, username: &str, wait: Duration) -> Result<(), Error>;

    /// Stops the RDP redirector, then the terminal service.
    fn stop_listener(&self) -> Result<(), Error>;
}

/// The system of a host that is no Windows guest: every call is refused.
#[derive(Clone, Copy, Debug, Default)]
pub struct Unsupported;

fn unsupported<T>(action: &str) -> Result<T, Error> {
    UnsupportedSnafu { action }.fail()
}

impl DesktopSystem for Unsupported {
    fn image_marker(&self) -> Result<Option<u32>, Error> {
        unsupported("read the desktop image marker")
    }

    fn ensure_account(&self, _username: &str, _password: &DesktopPassword) -> Result<(), Error> {
        unsupported("set up a desktop account")
    }

    fn disable_account(&self, _username: &str) -> Result<(), Error> {
        unsupported("disable a desktop account")
    }

    fn delete_account(&self, _username: &str) -> Result<(), Error> {
        unsupported("delete a desktop account")
    }

    fn create_certificate(&self, _previous: Option<&str>) -> Result<ListenerCertificate, Error> {
        unsupported("create a listener certificate")
    }

    fn certificate_pin(&self, _thumbprint: &str) -> Result<Option<CertificatePin>, Error> {
        unsupported("read a listener certificate")
    }

    fn delete_certificate(&self, _thumbprint: &str) -> Result<(), Error> {
        unsupported("delete a listener certificate")
    }

    fn open_listener(&self) -> Result<(), Error> {
        unsupported("open the RDP listener")
    }

    fn deny_sessions(&self) -> Result<(), Error> {
        unsupported("deny RDP sessions")
    }

    fn disconnect(&self, _username: &str) -> Result<(), Error> {
        unsupported("disconnect a session")
    }

    fn log_off(&self, _username: &str, _wait: Duration) -> Result<(), Error> {
        unsupported("log a session off")
    }

    fn stop_listener(&self) -> Result<(), Error> {
        unsupported("stop the RDP listener")
    }
}
