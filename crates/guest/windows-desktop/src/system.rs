//! What the desktop's setup asks of the system: the image's marker, the account, the RDP
//! listener with the certificate Windows makes for it, and the sessions. The Windows
//! implementation is the `win32` module; elsewhere every call is refused.

use std::time::{Duration, Instant};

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

/// The time a wait measures.
pub trait Clock {
    /// The time since the helper started.
    fn elapsed(&self) -> Duration;

    /// Waits for `interval`.
    fn pause(&self, interval: Duration);
}

/// The system's clock.
#[derive(Clone, Copy, Debug)]
pub struct SystemClock(Instant);

impl SystemClock {
    /// A clock that starts now.
    pub fn new() -> SystemClock {
        SystemClock(Instant::now())
    }
}

impl Default for SystemClock {
    fn default() -> SystemClock {
        SystemClock::new()
    }
}

impl Clock for SystemClock {
    fn elapsed(&self) -> Duration {
        self.0.elapsed()
    }

    fn pause(&self, interval: Duration) {
        std::thread::sleep(interval);
    }
}

/// The system calls of a desktop's setup and teardown. Each may be repeated: a call whose effect
/// is there already succeeds.
pub trait DesktopSystem: Clock {
    /// The image's desktop marker, if it carries one.
    fn image_marker(&self) -> Result<Option<u32>, Error>;

    /// The mark on the account, which says whose it is: empty for one that carries none, `None`
    /// where there is no such account.
    fn account_mark(&self, username: &str) -> Result<Option<String>, Error>;

    /// Creates the account with its mark, disabled.
    fn create_account(
        &self,
        username: &str,
        mark: &str,
        password: &DesktopPassword,
    ) -> Result<(), Error>;

    /// Replaces the account's mark.
    fn mark_account(&self, username: &str, mark: &str) -> Result<(), Error>;

    /// Sets the account's password.
    fn set_password(&self, username: &str, password: &DesktopPassword) -> Result<(), Error>;

    /// Makes the account a member of Users and Remote Desktop Users, never an administrator.
    fn join_groups(&self, username: &str) -> Result<(), Error>;

    /// Enables the account.
    fn enable_account(&self, username: &str) -> Result<(), Error>;

    /// Disables the account.
    fn disable_account(&self, username: &str) -> Result<(), Error>;

    /// Deletes the account.
    fn delete_account(&self, username: &str) -> Result<(), Error>;

    /// Denies new sessions.
    fn deny_sessions(&self) -> Result<(), Error>;

    /// Stops the RDP redirector, then the terminal service, and keeps it from being started. The
    /// sessions stay, without a connection.
    fn stop_listener(&self) -> Result<(), Error>;

    /// Deletes every certificate Windows made for the listener, each with its key, and the
    /// listener's setting that names one.
    fn clear_certificates(&self) -> Result<(), Error>;

    /// Sets the listener up, its services stopped: its port, TLS with network-level
    /// authentication, and sessions allowed.
    fn configure_listener(&self) -> Result<(), Error>;

    /// Starts the terminal service and waits until it runs. With no certificate left to present,
    /// it makes a new one.
    fn start_listener(&self) -> Result<(), Error>;

    /// The pin of the one certificate the listener has; `None` while it takes no connection or
    /// holds no single certificate.
    fn listener_pin(&self) -> Result<Option<CertificatePin>, Error>;

    /// Disconnects the account's sessions: their processes stay.
    fn disconnect(&self, username: &str) -> Result<(), Error>;

    /// Logs the account's sessions off, waiting at most `wait`.
    fn log_off(&self, username: &str, wait: Duration) -> Result<(), Error>;
}

/// The system of a host that is no Windows guest: every call is refused.
#[derive(Clone, Copy, Debug, Default)]
pub struct Unsupported(SystemClock);

fn unsupported<T>(action: &str) -> Result<T, Error> {
    UnsupportedSnafu { action }.fail()
}

impl Clock for Unsupported {
    fn elapsed(&self) -> Duration {
        self.0.elapsed()
    }

    fn pause(&self, interval: Duration) {
        self.0.pause(interval);
    }
}

impl DesktopSystem for Unsupported {
    fn image_marker(&self) -> Result<Option<u32>, Error> {
        unsupported("read the desktop image marker")
    }

    fn account_mark(&self, _username: &str) -> Result<Option<String>, Error> {
        unsupported("read a desktop account")
    }

    fn create_account(
        &self,
        _username: &str,
        _mark: &str,
        _password: &DesktopPassword,
    ) -> Result<(), Error> {
        unsupported("create a desktop account")
    }

    fn mark_account(&self, _username: &str, _mark: &str) -> Result<(), Error> {
        unsupported("mark a desktop account")
    }

    fn set_password(&self, _username: &str, _password: &DesktopPassword) -> Result<(), Error> {
        unsupported("set a desktop account's password")
    }

    fn join_groups(&self, _username: &str) -> Result<(), Error> {
        unsupported("add a desktop account to its groups")
    }

    fn enable_account(&self, _username: &str) -> Result<(), Error> {
        unsupported("enable a desktop account")
    }

    fn disable_account(&self, _username: &str) -> Result<(), Error> {
        unsupported("disable a desktop account")
    }

    fn delete_account(&self, _username: &str) -> Result<(), Error> {
        unsupported("delete a desktop account")
    }

    fn deny_sessions(&self) -> Result<(), Error> {
        unsupported("deny RDP sessions")
    }

    fn stop_listener(&self) -> Result<(), Error> {
        unsupported("stop the RDP listener")
    }

    fn clear_certificates(&self) -> Result<(), Error> {
        unsupported("delete the listener's certificates")
    }

    fn configure_listener(&self) -> Result<(), Error> {
        unsupported("set the RDP listener up")
    }

    fn start_listener(&self) -> Result<(), Error> {
        unsupported("start the RDP listener")
    }

    fn listener_pin(&self) -> Result<Option<CertificatePin>, Error> {
        unsupported("read the listener's certificate")
    }

    fn disconnect(&self, _username: &str) -> Result<(), Error> {
        unsupported("disconnect a session")
    }

    fn log_off(&self, _username: &str, _wait: Duration) -> Result<(), Error> {
        unsupported("log a session off")
    }
}
