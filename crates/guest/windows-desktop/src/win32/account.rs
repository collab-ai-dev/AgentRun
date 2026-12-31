//! The desktop's local account through the network management API: a member of Users and
//! Remote Desktop Users (named by their well-known SIDs, so any display language works), never an
//! administrator.

use std::ptr::{null, null_mut};

use agentrun_desktop_protocol::DesktopPassword;
use windows_sys::Win32::Foundation::ERROR_MEMBER_IN_ALIAS;
use windows_sys::Win32::NetworkManagement::NetManagement::{
    LOCALGROUP_MEMBERS_INFO_3, NERR_Success, NERR_UserNotFound, NetApiBufferFree,
    NetLocalGroupAddMembers, NetUserAdd, NetUserDel, NetUserGetInfo, NetUserSetInfo,
    UF_ACCOUNTDISABLE, UF_DONT_EXPIRE_PASSWD, UF_NORMAL_ACCOUNT, UF_SCRIPT, USER_INFO_1,
    USER_INFO_1003, USER_INFO_1007, USER_INFO_1008, USER_PRIV_USER,
};
use windows_sys::Win32::Security::{
    CreateWellKnownSid, LookupAccountSidW, SECURITY_MAX_SID_SIZE, SID_NAME_USE,
    WELL_KNOWN_SID_TYPE, WinBuiltinRemoteDesktopUsersSid, WinBuiltinUsersSid,
};

use super::{failed, from_wide, last_failed, wide};
use crate::error::Error;

/// The flags of an enabled desktop account.
const ENABLED: u32 = UF_NORMAL_ACCOUNT | UF_SCRIPT | UF_DONT_EXPIRE_PASSWD;

/// The local name of a built-in group.
#[allow(unsafe_code)]
fn group_name(group: WELL_KNOWN_SID_TYPE) -> Result<String, Error> {
    let mut sid = [0u8; SECURITY_MAX_SID_SIZE as usize];
    let mut size = SECURITY_MAX_SID_SIZE;
    // SAFETY: the buffer holds `size` bytes; a built-in group needs no domain.
    if unsafe { CreateWellKnownSid(group, null_mut(), sid.as_mut_ptr().cast(), &mut size) } == 0 {
        return Err(last_failed("name a built-in group"));
    }
    let mut name = [0u16; 256];
    let mut name_len = name.len() as u32;
    let mut domain = [0u16; 256];
    let mut domain_len = domain.len() as u32;
    let mut kind: SID_NAME_USE = 0;
    // SAFETY: the SID was written above; each buffer is passed with its length in units.
    let found = unsafe {
        LookupAccountSidW(
            null(),
            sid.as_mut_ptr().cast(),
            name.as_mut_ptr(),
            &mut name_len,
            domain.as_mut_ptr(),
            &mut domain_len,
            &mut kind,
        )
    };
    if found == 0 {
        return Err(last_failed("look up a built-in group"));
    }
    Ok(from_wide(&name))
}

#[allow(unsafe_code)]
fn set_flags(username: &str, flags: u32) -> Result<(), Error> {
    let name = wide(username);
    let info = USER_INFO_1008 {
        usri1008_flags: flags,
    };
    let mut bad = 0u32;
    // SAFETY: the name is NUL-ended; `info` is the structure level 1008 names.
    let status = unsafe {
        NetUserSetInfo(
            null(),
            name.as_ptr(),
            1008,
            (&raw const info).cast(),
            &mut bad,
        )
    };
    if status != NERR_Success {
        return Err(failed("set the account's flags", status));
    }
    Ok(())
}

/// Memory the network management API allocated, freed once.
struct NetMemory(*mut u8);

impl Drop for NetMemory {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        // SAFETY: the memory came from a network management call and is freed once.
        unsafe { NetApiBufferFree(self.0.cast()) };
    }
}

/// The comment of the account; empty for one without, `None` for a missing account.
#[allow(unsafe_code)]
pub fn mark(username: &str) -> Result<Option<String>, Error> {
    let name = wide(username);
    let mut buffer = null_mut();
    // SAFETY: the name is NUL-ended; the buffer the call allocates is freed by its guard.
    let status = unsafe { NetUserGetInfo(null(), name.as_ptr(), 1, &mut buffer) };
    if status == NERR_UserNotFound {
        return Ok(None);
    }
    if status != NERR_Success {
        return Err(failed("read the account", status));
    }
    let _guard = NetMemory(buffer);
    // SAFETY: level 1 answers one USER_INFO_1, whose comment is null or a NUL-ended string in
    // the same allocation.
    let comment = unsafe {
        let comment = (*buffer.cast::<USER_INFO_1>()).usri1_comment;
        if comment.is_null() {
            return Ok(Some(String::new()));
        }
        let mut length = 0usize;
        while *comment.add(length) != 0 {
            length += 1;
        }
        std::slice::from_raw_parts(comment, length)
    };
    Ok(Some(String::from_utf16_lossy(comment)))
}

/// Creates the account with its mark, disabled.
#[allow(unsafe_code)]
pub fn create(username: &str, mark: &str, password: &DesktopPassword) -> Result<(), Error> {
    let mut name = wide(username);
    let mut comment = wide(mark);
    let mut secret = wide(password.expose());
    let info = USER_INFO_1 {
        usri1_name: name.as_mut_ptr(),
        usri1_password: secret.as_mut_ptr(),
        usri1_password_age: 0,
        usri1_priv: USER_PRIV_USER,
        usri1_home_dir: null_mut(),
        usri1_comment: comment.as_mut_ptr(),
        usri1_flags: ENABLED | UF_ACCOUNTDISABLE,
        usri1_script_path: null_mut(),
    };
    let mut bad = 0u32;
    // SAFETY: `info` is the structure level 1 names; its strings outlive the call.
    let status = unsafe { NetUserAdd(null(), 1, (&raw const info).cast(), &mut bad) };
    // The password's copy is overwritten once Windows holds it.
    secret.fill(0);
    if status != NERR_Success {
        return Err(failed("create the account", status));
    }
    Ok(())
}

/// Replaces the account's comment.
#[allow(unsafe_code)]
pub fn set_mark(username: &str, mark: &str) -> Result<(), Error> {
    let name = wide(username);
    let mut comment = wide(mark);
    let info = USER_INFO_1007 {
        usri1007_comment: comment.as_mut_ptr(),
    };
    let mut bad = 0u32;
    // SAFETY: the name is NUL-ended; `info` is the structure level 1007 names, and its comment
    // outlives the call.
    let status = unsafe {
        NetUserSetInfo(
            null(),
            name.as_ptr(),
            1007,
            (&raw const info).cast(),
            &mut bad,
        )
    };
    if status != NERR_Success {
        return Err(failed("mark the account", status));
    }
    Ok(())
}

/// Sets the account's password.
#[allow(unsafe_code)]
pub fn set_password(username: &str, password: &DesktopPassword) -> Result<(), Error> {
    let name = wide(username);
    let mut secret = wide(password.expose());
    let info = USER_INFO_1003 {
        usri1003_password: secret.as_mut_ptr(),
    };
    let mut bad = 0u32;
    // SAFETY: the name is NUL-ended; `info` is the structure level 1003 names, and its password
    // outlives the call.
    let status = unsafe {
        NetUserSetInfo(
            null(),
            name.as_ptr(),
            1003,
            (&raw const info).cast(),
            &mut bad,
        )
    };
    secret.fill(0);
    if status != NERR_Success {
        return Err(failed("set the account's password", status));
    }
    Ok(())
}

/// Makes the account a member of Users and Remote Desktop Users.
#[allow(unsafe_code)]
pub fn join_groups(username: &str) -> Result<(), Error> {
    let mut name = wide(username);
    for group in [WinBuiltinUsersSid, WinBuiltinRemoteDesktopUsersSid] {
        let group = wide(&group_name(group)?);
        let member = LOCALGROUP_MEMBERS_INFO_3 {
            lgrmi3_domainandname: name.as_mut_ptr(),
        };
        // SAFETY: the group name is NUL-ended; `member` is the one entry level 3 names.
        let status = unsafe {
            NetLocalGroupAddMembers(null(), group.as_ptr(), 3, (&raw const member).cast(), 1)
        };
        if status != NERR_Success && status != ERROR_MEMBER_IN_ALIAS {
            return Err(failed("add the account to its groups", status));
        }
    }
    Ok(())
}

/// Enables the account.
pub fn enable(username: &str) -> Result<(), Error> {
    set_flags(username, ENABLED)
}

/// Disables the account.
pub fn disable(username: &str) -> Result<(), Error> {
    match set_flags(username, ENABLED | UF_ACCOUNTDISABLE) {
        Err(error) if is_missing(&error) => Ok(()),
        other => other,
    }
}

fn is_missing(error: &Error) -> bool {
    matches!(error, Error::System { error, .. } if error.raw_os_error() == Some(NERR_UserNotFound as i32))
}

/// Deletes the account; a missing one is deleted.
#[allow(unsafe_code)]
pub fn delete(username: &str) -> Result<(), Error> {
    let name = wide(username);
    // SAFETY: the name is NUL-ended.
    let status = unsafe { NetUserDel(null(), name.as_ptr()) };
    if status != NERR_Success && status != NERR_UserNotFound {
        return Err(failed("delete the account", status));
    }
    Ok(())
}
