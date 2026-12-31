//! The account's sessions through the terminal services API: disconnected for a clone, logged
//! off for a close with a bounded wait. A session that cannot be read or left is an error: one
//! that stayed connected would go on being used. Only one that ended meanwhile is passed over.

use std::ffi::c_void;
use std::io;
use std::time::Duration;

use windows_sys::Win32::Foundation::ERROR_CTX_WINSTATION_NOT_FOUND;
use windows_sys::Win32::System::RemoteDesktop::{
    WTS_CURRENT_SERVER_HANDLE, WTS_SESSION_INFOW, WTSDisconnectSession, WTSEnumerateSessionsW,
    WTSFreeMemory, WTSLogoffSession, WTSQuerySessionInformationW, WTSUserName,
};
use windows_sys::core::PWSTR;

use super::last_failed;
use crate::error::{Error, refused, system};
use crate::system::Clock;

/// How often the sessions are listed while they log off.
const POLL: Duration = Duration::from_millis(200);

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

/// The answer of a call on one session: `None` where the session ended before it.
fn on_session(answer: i32, action: &str) -> Result<Option<()>, Error> {
    if answer != 0 {
        return Ok(Some(()));
    }
    let error = io::Error::last_os_error();
    if error.raw_os_error() == Some(ERROR_CTX_WINSTATION_NOT_FOUND as i32) {
        return Ok(None);
    }
    Err(system(action)(error))
}

/// The user of session `id`; `None` where the session ended.
#[allow(unsafe_code)]
fn user_of(id: u32) -> Result<Option<String>, Error> {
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
    if on_session(found, "read a session's user")?.is_none() || buffer.is_null() {
        return Ok(None);
    }
    let _guard = WtsMemory(buffer.cast());
    // SAFETY: the call wrote `bytes` bytes of UTF-16 at `buffer`.
    let text = unsafe { std::slice::from_raw_parts(buffer, bytes as usize / 2) };
    Ok(Some(super::from_wide(text)))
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
    if count == 0 || list.is_null() {
        return Ok(Vec::new());
    }
    // SAFETY: the call wrote `count` entries at `list`.
    let entries = unsafe { std::slice::from_raw_parts(list, count as usize) };
    let mut owned = Vec::new();
    for entry in entries {
        if user_of(entry.SessionId)?.is_some_and(|user| user.eq_ignore_ascii_case(username)) {
            owned.push(entry.SessionId);
        }
    }
    Ok(owned)
}

/// Disconnects the account's sessions: their processes stay.
#[allow(unsafe_code)]
pub fn disconnect(username: &str) -> Result<(), Error> {
    for id in sessions_of(username)? {
        // SAFETY: a session ID the enumeration answered; the call does not wait.
        let left = unsafe { WTSDisconnectSession(WTS_CURRENT_SERVER_HANDLE, id, 0) };
        on_session(left, "disconnect a session")?;
    }
    Ok(())
}

/// Logs the account's sessions off and waits for them to end, at most `wait`.
#[allow(unsafe_code)]
pub fn log_off(username: &str, wait: Duration, clock: &dyn Clock) -> Result<(), Error> {
    for id in sessions_of(username)? {
        // SAFETY: a session ID the enumeration answered; the call does not wait.
        let left = unsafe { WTSLogoffSession(WTS_CURRENT_SERVER_HANDLE, id, 0) };
        on_session(left, "log a session off")?;
    }
    let asked = clock.elapsed();
    while !sessions_of(username)?.is_empty() {
        if clock.elapsed().saturating_sub(asked) >= wait {
            return Err(refused(format!(
                "the session of {username} did not log off within {} s",
                wait.as_secs()
            )));
        }
        clock.pause(POLL);
    }
    Ok(())
}
