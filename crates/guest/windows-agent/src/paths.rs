//! The paths a Windows guest takes: absolute drive paths, `C:\dir\file` or `C:/dir/file`. A
//! relative path, a UNC or device path, and a colon past the drive (an alternate data stream or
//! a device name) are refused.

use agentrun_guest_wire::AgentError;

use crate::refusal::invalid;

/// Checks that `path` is an absolute drive path.
pub fn check_drive_path(path: &str) -> Result<(), AgentError> {
    let bytes = path.as_bytes();
    let drive = bytes.first().is_some_and(u8::is_ascii_alphabetic)
        && bytes.get(1) == Some(&b':')
        && matches!(bytes.get(2), Some(b'\\' | b'/'));
    if !drive {
        return Err(invalid(format!(
            "`{}` is not an absolute drive path such as C:\\dir\\file",
            path.escape_debug()
        )));
    }
    if path.contains('\0') || path[2..].contains(':') {
        return Err(invalid(format!(
            "`{}` names a stream or a device, not a file",
            path.escape_debug()
        )));
    }
    Ok(())
}

/// The directory part of a drive path, where an atomic upload writes its file before it
/// replaces the target: everything before the last separator.
pub fn parent_of(path: &str) -> Option<&str> {
    let cut = path.rfind(['\\', '/'])?;
    Some(&path[..cut])
}

#[cfg(test)]
#[path = "paths.test.rs"]
mod tests;
