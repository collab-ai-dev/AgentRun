//! The RDP listener: the image's marker, the terminal server's settings (sessions allowed or
//! denied, network-level authentication, the TLS security layer, the instance certificate's
//! thumbprint) and its services. Inbound RDP stays blocked by the image's firewall: the ticketed
//! tunnel reaches the listener on the guest's loopback.

use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_SERVICE_ALREADY_RUNNING, ERROR_SERVICE_NOT_ACTIVE, NO_ERROR,
};
use windows_sys::Win32::System::Registry::{
    HKEY_LOCAL_MACHINE, REG_BINARY, REG_DWORD, RRF_RT_REG_DWORD, RegGetValueW, RegSetKeyValueW,
};
use windows_sys::Win32::System::Services::{
    ChangeServiceConfigW, CloseServiceHandle, ControlService, OpenSCManagerW, OpenServiceW,
    QueryServiceStatus, SC_HANDLE, SC_MANAGER_CONNECT, SERVICE_CHANGE_CONFIG, SERVICE_CONTROL_STOP,
    SERVICE_DEMAND_START, SERVICE_NO_CHANGE, SERVICE_QUERY_STATUS, SERVICE_START, SERVICE_STATUS,
    SERVICE_STOP, SERVICE_STOPPED, StartServiceW,
};

use super::{failed, last_failed, wide};
use crate::error::Error;
use crate::system::{IMAGE_MARKER_KEY, IMAGE_MARKER_VALUE};

const TERMINAL_SERVER: &str = r"SYSTEM\CurrentControlSet\Control\Terminal Server";
const RDP_TCP: &str = r"SYSTEM\CurrentControlSet\Control\Terminal Server\WinStations\RDP-Tcp";
/// The terminal service.
const TERMINAL_SERVICE: &str = "TermService";
/// The RDP device redirector, stopped before the terminal service.
const REDIRECTOR: &str = "UmRdpService";
/// How long a service may take to stop.
const STOP_WAIT: Duration = Duration::from_secs(30);

/// The image's desktop marker, if it carries one.
#[allow(unsafe_code)]
pub fn image_marker() -> Result<Option<u32>, Error> {
    let key = wide(IMAGE_MARKER_KEY);
    let value_name = wide(IMAGE_MARKER_VALUE);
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
        other => Err(failed("read the desktop image marker", other)),
    }
}

#[allow(unsafe_code)]
fn set_value(key: &str, name: &str, kind: u32, data: &[u8]) -> Result<(), Error> {
    let key = wide(key);
    let name = wide(name);
    // SAFETY: the names are NUL-ended; the data is passed with its size.
    let status = unsafe {
        RegSetKeyValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            name.as_ptr(),
            kind,
            data.as_ptr().cast(),
            data.len() as u32,
        )
    };
    if status != NO_ERROR {
        return Err(failed("write a terminal server setting", status));
    }
    Ok(())
}

fn set_dword(key: &str, name: &str, value: u32) -> Result<(), Error> {
    set_value(key, name, REG_DWORD, &value.to_le_bytes())
}

/// Names the instance certificate the listener presents, by its SHA-1 thumbprint.
pub fn bind_certificate(sha1: &[u8; 20]) -> Result<(), Error> {
    set_value(RDP_TCP, "SSLCertificateSHA1Hash", REG_BINARY, sha1)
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

#[allow(unsafe_code)]
fn open_service(name: &str) -> Result<Service, Error> {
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
        return Err(last_failed("open a terminal service"));
    }
    Ok(Service(service))
}

#[allow(unsafe_code)]
fn state(service: &Service) -> Result<u32, Error> {
    let mut status = SERVICE_STATUS::default();
    // SAFETY: the service is open and `status` a valid out pointer.
    if unsafe { QueryServiceStatus(service.0, &mut status) } == 0 {
        return Err(last_failed("read a service's state"));
    }
    Ok(status.dwCurrentState)
}

/// Starts a service, allowing it to be started on demand first.
#[allow(unsafe_code)]
fn start(name: &str) -> Result<(), Error> {
    let service = open_service(name)?;
    // SAFETY: the service is open; every other setting is left as it is.
    let changed = unsafe {
        ChangeServiceConfigW(
            service.0,
            SERVICE_NO_CHANGE,
            SERVICE_DEMAND_START,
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
        return Err(last_failed("allow the terminal service to start"));
    }
    // SAFETY: the service is open; no arguments.
    if unsafe { StartServiceW(service.0, 0, null()) } == 0 {
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() != Some(ERROR_SERVICE_ALREADY_RUNNING as i32) {
            return Err(crate::error::system("start the terminal service")(error));
        }
    }
    Ok(())
}

/// Stops a service and waits, boundedly, until it stopped.
#[allow(unsafe_code)]
fn stop_service(name: &str) -> Result<(), Error> {
    let service = open_service(name)?;
    let mut status = SERVICE_STATUS::default();
    // SAFETY: the service is open and `status` a valid out pointer.
    if unsafe { ControlService(service.0, SERVICE_CONTROL_STOP, &mut status) } == 0 {
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() == Some(ERROR_SERVICE_NOT_ACTIVE as i32) {
            return Ok(());
        }
        return Err(crate::error::system("stop a terminal service")(error));
    }
    let started = Instant::now();
    while state(&service)? != SERVICE_STOPPED {
        if started.elapsed() > STOP_WAIT {
            return Err(crate::error::refused(format!(
                "{name} did not stop within {} s",
                STOP_WAIT.as_secs()
            )));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

/// Opens the listener: network-level authentication over TLS, sessions allowed, the terminal
/// service running.
pub fn open() -> Result<(), Error> {
    set_dword(RDP_TCP, "UserAuthentication", 1)?;
    set_dword(RDP_TCP, "SecurityLayer", 2)?;
    set_dword(TERMINAL_SERVER, "fDenyTSConnections", 0)?;
    start(TERMINAL_SERVICE)
}

/// Denies new sessions.
pub fn deny() -> Result<(), Error> {
    set_dword(TERMINAL_SERVER, "fDenyTSConnections", 1)
}

/// Stops the RDP redirector, then the terminal service.
pub fn stop() -> Result<(), Error> {
    stop_service(REDIRECTOR)?;
    stop_service(TERMINAL_SERVICE)
}
