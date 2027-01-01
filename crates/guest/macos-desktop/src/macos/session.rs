//! Whether the login session on the screen is locked.
//!
//! The root of the I/O registry lists the sessions, and answers a process outside them, as this one
//! is: the session's own calls do not.

use agentrun_macos_sys::io_kit::{
    IO_OBJECT_NULL, IOObjectRelease, IORegistryEntryCreateCFProperty, IORegistryGetRootEntry,
    kIOMainPortDefault,
};

use super::cf::{self, CfObject};

/// The root's list of sessions.
const SESSIONS: &str = "IOConsoleUsers";
/// Whether a session is the one on the screen.
const ON_CONSOLE: &str = "kCGSSessionOnConsoleKey";
/// Whether a session is locked; absent in one that never was.
const LOCKED: &str = "CGSSessionScreenIsLocked";

/// Whether the session on the screen is locked; no where the registry does not say.
pub(crate) fn on_screen_is_locked() -> bool {
    sessions().is_some_and(|sessions| any_locked(&sessions).unwrap_or(false))
}

/// The registry's list of sessions.
#[allow(unsafe_code)]
fn sessions() -> Option<CfObject> {
    let name = cf::string(SESSIONS).ok()?;
    let root = IORegistryGetRootEntry(kIOMainPortDefault);
    if root == IO_OBJECT_NULL {
        return None;
    }
    // SAFETY: the entry and the name are live, a null allocator is the default one, and the
    // property answered is null or owned under the Create rule.
    let sessions = unsafe {
        CfObject::take(IORegistryEntryCreateCFProperty(
            root,
            name.as_ptr().cast(),
            std::ptr::null(),
            0,
        ))
    };
    IOObjectRelease(root);
    sessions
}

/// Whether a session of the list is on the screen and locked.
fn any_locked(sessions: &CfObject) -> Option<bool> {
    let (on_console, locked) = (cf::string(ON_CONSOLE).ok()?, cf::string(LOCKED).ok()?);
    let is = |session: &CfObject, key: &CfObject| {
        cf::entry(session, key).and_then(|value| cf::boolean(&value)) == Some(true)
    };
    let sessions = cf::items(sessions)?;
    Some(
        sessions
            .iter()
            .any(|session| is(session, &on_console) && is(session, &locked)),
    )
}

#[cfg(test)]
#[path = "session.test.rs"]
mod tests;
