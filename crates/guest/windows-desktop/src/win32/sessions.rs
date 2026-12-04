//! The account's sessions through the terminal services API: disconnected for a clone, logged
//! off for a close with a bounded wait.

use std::ffi::c_void;
use std::time::{Duration, Instant};

use windows_sys::Win32::System::RemoteDesktop::{
    WTS_CURRENT_SERVER_HANDLE, WTS_SESSION_INFOW, WTSDisconnectSession, WTSEnumerateSessionsW,
    WTSFreeMemory, WTSLogoffSession, WTSQuerySessionInformationW, WTSUserName,
};
use windows_sys::core::PWSTR;

use super::last_failed;
use crate::error::{Error, refused};

/// Memory the terminal services API allocated, freed once.
struct WtsMemory(*mut c_void);

impl Drop for WtsMemory {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the memory came from a terminal services call and is freed once.
            unsafe { WTSFreeMemory(self.0) };
        }
    }
}

/// The user of session `id`.
#[allow(unsafe_code)]
fn user_of(id: u32) -> Option<String> {
    let mut buffer: PWSTR = std::ptr::null_mut();
    let mut bytes = 0u32;
    // SAFETY: both out pointers are valid locals; the buffer is freed by its guard.
    let found = unsafe {
        WTSQuerySessionInformationW(
            WTS_CURRENT_SERVER_HANDLE,
            id,
            WTSUserName,
            &mut buffer,
            &mut bytes,
        )
    };
    if found == 0 || buffer.is_null() {
        return None;
    }
    let _guard = WtsMemory(buffer.cast());
    let units = bytes as usize / 2;
    // SAFETY: the call wrote `bytes` bytes of UTF-16 at `buffer`.
    let text = unsafe { std::slice::from_raw_parts(buffer, units) };
    Some(super::from_wide(text))
}

/// The sessions of `username`.
#[allow(unsafe_code)]
fn sessions_of(username: &str) -> Result<Vec<u32>, Error> {
    let mut list: *mut WTS_SESSION_INFOW = std::ptr::null_mut();
    let mut count = 0u32;
    // SAFETY: both out pointers are valid locals; the list is freed by its guard.
    let listed =
        unsafe { WTSEnumerateSessionsW(WTS_CURRENT_SERVER_HANDLE, 0, 1, &mut list, &mut count) };
    if listed == 0 {
        return Err(last_failed("list the sessions"));
    }
    let _guard = WtsMemory(list.cast());
    // SAFETY: the call wrote `count` entries at `list`.
    let entries = unsafe { std::slice::from_raw_parts(list, count as usize) };
    Ok(entries
        .iter()
        .map(|entry| entry.SessionId)
        .filter(|&id| user_of(id).is_some_and(|user| user.eq_ignore_ascii_case(username)))
        .collect())
}

/// Disconnects the account's sessions: its processes stay.
#[allow(unsafe_code)]
pub fn disconnect(username: &str) -> Result<(), Error> {
    for id in sessions_of(username)? {
        // SAFETY: a session ID the enumeration answered; the call does not wait.
        unsafe { WTSDisconnectSession(WTS_CURRENT_SERVER_HANDLE, id, 0) };
    }
    Ok(())
}

/// Logs the account's sessions off and waits for them to end, at most `wait`.
#[allow(unsafe_code)]
pub fn log_off(username: &str, wait: Duration) -> Result<(), Error> {
    for id in sessions_of(username)? {
        // SAFETY: a session ID the enumeration answered; the call does not wait.
        unsafe { WTSLogoffSession(WTS_CURRENT_SERVER_HANDLE, id, 0) };
    }
    let started = Instant::now();
    while !sessions_of(username)?.is_empty() {
        if started.elapsed() > wait {
            return Err(refused(format!(
                "the session of {username} did not log off within {} s",
                wait.as_secs()
            )));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Ok(())
}
