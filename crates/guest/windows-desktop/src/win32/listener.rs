//! The RDP listener: the image's marker, the terminal server's settings (its port, sessions
//! allowed or denied, network-level authentication, the TLS security layer) and its services.
//! Inbound RDP stays blocked by the image's firewall: the ticketed tunnel reaches the listener on
//! the guest's loopback.

use std::ffi::c_void;
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::ptr::{null, null_mut};
use std::time::Duration;

use agentrun_desktop_protocol::RDP_PORT;
use windows_sys::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_SERVICE_ALREADY_RUNNING, ERROR_SERVICE_CANNOT_ACCEPT_CTRL,
    ERROR_SERVICE_DOES_NOT_EXIST, ERROR_SERVICE_NOT_ACTIVE, NO_ERROR,
};
use windows_sys::Win32::System::Registry::{
    HKEY_LOCAL_MACHINE, REG_DWORD, RRF_RT_REG_DWORD, RegDeleteKeyValueW, RegGetValueW,
    RegSetKeyValueW,
};
use windows_sys::Win32::System::Services::{
    ChangeServiceConfigW, CloseServiceHandle, ControlService, OpenSCManagerW, OpenServiceW,
    QueryServiceStatus, SC_HANDLE, SC_MANAGER_CONNECT, SERVICE_CHANGE_CONFIG, SERVICE_CONTROL_STOP,
    SERVICE_DEMAND_START, SERVICE_DISABLED, SERVICE_NO_CHANGE, SERVICE_QUERY_STATUS,
    SERVICE_RUNNING, SERVICE_START, SERVICE_START_TYPE, SERVICE_STATUS, SERVICE_STOP,
    SERVICE_STOPPED, StartServiceW,
};

use super::{failed, last_failed, wide};
use crate::error::{Error, refused, system};
use crate::services::{ServiceControl, ServiceState, reach};
use crate::system::{Clock, IMAGE_MARKER_KEY, IMAGE_MARKER_VALUE};

const TERMINAL_SERVER: &str = r"SYSTEM\CurrentControlSet\Control\Terminal Server";
const RDP_TCP: &str = r"SYSTEM\CurrentControlSet\Control\Terminal Server\WinStations\RDP-Tcp";
/// The terminal service.
const TERMINAL_SERVICE: &str = "TermService";
/// The RDP device redirector, stopped before the terminal service.
const REDIRECTOR: &str = "UmRdpService";
/// The setting that denies new sessions.
const DENY_SESSIONS: &str = "fDenyTSConnections";
/// How long one connection to the listener may take.
const CONNECT_WAIT: Duration = Duration::from_secs(1);

/// The image's desktop marker, if it carries one.
pub fn image_marker() -> Result<Option<u32>, Error> {
    read_dword(IMAGE_MARKER_KEY, IMAGE_MARKER_VALUE)
}

/// A number of the machine's registry; `None` where it is not there.
#[allow(unsafe_code)]
fn read_dword(key: &str, name: &str) -> Result<Option<u32>, Error> {
    let key = wide(key);
    let value_name = wide(name);
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: the names are NUL-ended; the out buffer is a DWORD passed with its size.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            value_name.as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&raw mut value).cast::<c_void>(),
            &mut size,
        )
    };
    match status {
        NO_ERROR => Ok(Some(value)),
        ERROR_FILE_NOT_FOUND => Ok(None),
        other => Err(failed("read a desktop setting", other)),
    }
}

#[allow(unsafe_code)]
fn set_dword(key: &str, name: &str, value: u32) -> Result<(), Error> {
    let data = value.to_le_bytes();
    let key = wide(key);
    let name = wide(name);
    // SAFETY: the names are NUL-ended; the data is passed with its size.
    let status = unsafe {
        RegSetKeyValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            name.as_ptr(),
            REG_DWORD,
            data.as_ptr().cast(),
            data.len() as u32,
        )
    };
    if status != NO_ERROR {
        return Err(failed("write a terminal server setting", status));
    }
    Ok(())
}

/// Takes back the setting that names a certificate for the listener: with none named, the
/// terminal service presents the one it makes itself.
#[allow(unsafe_code)]
pub fn name_no_certificate() -> Result<(), Error> {
    let key = wide(RDP_TCP);
    let name = wide("SSLCertificateSHA1Hash");
    // SAFETY: both names are NUL-ended.
    let status = unsafe { RegDeleteKeyValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), name.as_ptr()) };
    match status {
        NO_ERROR | ERROR_FILE_NOT_FOUND => Ok(()),
        other => Err(failed("take back the listener's certificate", other)),
    }
}

/// A service handle, closed once.
struct Service(SC_HANDLE);

impl Drop for Service {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        // SAFETY: the handle came from the manager and is closed once.
        unsafe { CloseServiceHandle(self.0) };
    }
}

/// Opens a service; `None` where the system has none of that name.
#[allow(unsafe_code)]
fn open_service(name: &str) -> Result<Option<Service>, Error> {
    // SAFETY: the local manager's active database.
    let manager = unsafe { OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT) };
    if manager.is_null() {
        return Err(last_failed("open the service manager"));
    }
    let manager = Service(manager);
    let name = wide(name);
    let access = SERVICE_START | SERVICE_STOP | SERVICE_QUERY_STATUS | SERVICE_CHANGE_CONFIG;
    // SAFETY: the manager is open and the name NUL-ended.
    let service = unsafe { OpenServiceW(manager.0, name.as_ptr(), access) };
    if service.is_null() {
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() == Some(ERROR_SERVICE_DOES_NOT_EXIST as i32) {
            return Ok(None);
        }
        return Err(system("open a terminal service")(error));
    }
    Ok(Some(Service(service)))
}

/// Whether the thread's last error is one of `expected`; any other is the error of `action`.
fn expect_last(expected: &[u32], action: &str) -> Result<(), Error> {
    let error = std::io::Error::last_os_error();
    let is_expected = error
        .raw_os_error()
        .is_some_and(|code| expected.contains(&(code as u32)));
    if is_expected {
        return Ok(());
    }
    Err(system(action)(error))
}

impl Service {
    /// Says how the service may be started.
    #[allow(unsafe_code)]
    fn set_start(&self, start: SERVICE_START_TYPE) -> Result<(), Error> {
        // SAFETY: the service is open; every other setting is left as it is.
        let changed = unsafe {
            ChangeServiceConfigW(
                self.0,
                SERVICE_NO_CHANGE,
                start,
                SERVICE_NO_CHANGE,
                null(),
                null(),
                null_mut(),
                null(),
                null(),
                null(),
                null(),
            )
        };
        if changed == 0 {
            return Err(last_failed("say how the terminal service starts"));
        }
        Ok(())
    }
}

impl ServiceControl for Service {
    #[allow(unsafe_code)]
    fn state(&self) -> Result<ServiceState, Error> {
        let mut status = SERVICE_STATUS::default();
        // SAFETY: the service is open and `status` a valid out pointer.
        if unsafe { QueryServiceStatus(self.0, &mut status) } == 0 {
            return Err(last_failed("read a service's state"));
        }
        Ok(match status.dwCurrentState {
            SERVICE_STOPPED => ServiceState::Stopped,
            SERVICE_RUNNING => ServiceState::Running,
            _ => ServiceState::Pending,
        })
    }

    #[allow(unsafe_code)]
    fn start(&self) -> Result<(), Error> {
        // SAFETY: the service is open; no arguments.
        if unsafe { StartServiceW(self.0, 0, null()) } == 0 {
            expect_last(
                &[ERROR_SERVICE_ALREADY_RUNNING],
                "start the terminal service",
            )?;
        }
        Ok(())
    }

    #[allow(unsafe_code)]
    fn stop(&self) -> Result<(), Error> {
        let mut status = SERVICE_STATUS::default();
        // SAFETY: the service is open and `status` a valid out pointer.
        if unsafe { ControlService(self.0, SERVICE_CONTROL_STOP, &mut status) } == 0 {
            expect_last(
                &[ERROR_SERVICE_NOT_ACTIVE, ERROR_SERVICE_CANNOT_ACCEPT_CTRL],
                "stop a terminal service",
            )?;
        }
        Ok(())
    }
}

/// Sets the listener up: its port, network-level authentication over TLS, sessions allowed. An
/// image can carry another port.
pub fn configure() -> Result<(), Error> {
    set_dword(RDP_TCP, "UserAuthentication", 1)?;
    set_dword(RDP_TCP, "SecurityLayer", 2)?;
    set_dword(RDP_TCP, "PortNumber", u32::from(RDP_PORT))?;
    set_dword(TERMINAL_SERVER, DENY_SESSIONS, 0)
}

/// Denies new sessions.
pub fn deny() -> Result<(), Error> {
    set_dword(TERMINAL_SERVER, DENY_SESSIONS, 1)
}

/// Starts the terminal service and waits until it runs.
pub fn start(clock: &dyn Clock) -> Result<(), Error> {
    let service =
        open_service(TERMINAL_SERVICE)?.ok_or_else(|| refused("the image has no RDP service"))?;
    service.set_start(SERVICE_DEMAND_START)?;
    reach(TERMINAL_SERVICE, &service, ServiceState::Running, clock)
}

/// Stops the RDP redirector, which depends on the terminal service, then that service, which
/// nothing starts again before the next open. The redirector keeps its start type: Windows starts
/// it at a log-on.
pub fn stop(clock: &dyn Clock) -> Result<(), Error> {
    if let Some(redirector) = open_service(REDIRECTOR)? {
        reach(REDIRECTOR, &redirector, ServiceState::Stopped, clock)?;
    }
    let Some(service) = open_service(TERMINAL_SERVICE)? else {
        return Ok(());
    };
    service.set_start(SERVICE_DISABLED)?;
    reach(TERMINAL_SERVICE, &service, ServiceState::Stopped, clock)
}

/// Whether sessions are allowed and the listener takes a connection. The connection closes at
/// once, before any log-on.
pub fn accepts() -> Result<bool, Error> {
    if read_dword(TERMINAL_SERVER, DENY_SESSIONS)? != Some(0) {
        return Ok(false);
    }
    let listener = SocketAddr::from((Ipv4Addr::LOCALHOST, RDP_PORT));
    Ok(TcpStream::connect_timeout(&listener, CONNECT_WAIT).is_ok())
}
