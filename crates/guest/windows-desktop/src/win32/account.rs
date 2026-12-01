//! The desktop's local account through the network management API: a member of Users and
//! Remote Desktop Users (named by their well-known SIDs, so any display language works), never an
//! administrator.

use std::ptr::{null, null_mut};

use agentrun_desktop_protocol::DesktopPassword;
use windows_sys::Win32::Foundation::ERROR_MEMBER_IN_ALIAS;
use windows_sys::Win32::NetworkManagement::NetManagement::{
    LOCALGROUP_MEMBERS_INFO_3, NERR_Success, NERR_UserExists, NERR_UserNotFound,
    NetLocalGroupAddMembers, NetUserAdd, NetUserDel, NetUserSetInfo, UF_ACCOUNTDISABLE,
    UF_DONT_EXPIRE_PASSWD, UF_SCRIPT, USER_INFO_1, USER_INFO_1003, USER_INFO_1008, USER_PRIV_USER,
};
use windows_sys::Win32::Security::{
    CreateWellKnownSid, LookupAccountSidW, SECURITY_MAX_SID_SIZE, SID_NAME_USE,
    WELL_KNOWN_SID_TYPE, WinBuiltinRemoteDesktopUsersSid, WinBuiltinUsersSid,
};

use super::{failed, from_wide, last_failed, wide};
use crate::error::Error;

/// The flags of an enabled desktop account.
const ENABLED: u32 = UF_SCRIPT | UF_DONT_EXPIRE_PASSWD;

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

/// Creates the account, or sets its password and enables it; then its groups.
#[allow(unsafe_code)]
pub fn ensure(username: &str, password: &DesktopPassword) -> Result<(), Error> {
    let mut name = wide(username);
    let mut secret = wide(password.expose());
    let info = USER_INFO_1 {
        usri1_name: name.as_mut_ptr(),
        usri1_password: secret.as_mut_ptr(),
        usri1_password_age: 0,
        usri1_priv: USER_PRIV_USER,
        usri1_home_dir: null_mut(),
        usri1_comment: null_mut(),
        usri1_flags: ENABLED,
        usri1_script_path: null_mut(),
    };
    let mut bad = 0u32;
    // SAFETY: `info` is the structure level 1 names; its strings outlive the call.
    let status = unsafe { NetUserAdd(null(), 1, (&raw const info).cast(), &mut bad) };
    let outcome = if status == NERR_Success {
        Ok(())
    } else if status == NERR_UserExists {
        let change = USER_INFO_1003 {
            usri1003_password: secret.as_mut_ptr(),
        };
        // SAFETY: the name is NUL-ended; `change` is the structure level 1003 names.
        let status = unsafe {
            NetUserSetInfo(
                null(),
                name.as_ptr(),
                1003,
                (&raw const change).cast(),
                &mut bad,
            )
        };
        if status == NERR_Success {
            set_flags(username, ENABLED)
        } else {
            Err(failed("set the account's password", status))
        }
    } else {
        Err(failed("create the account", status))
    };
    // The password's copy is overwritten once Windows holds it.
    secret.fill(0);
    outcome?;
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
