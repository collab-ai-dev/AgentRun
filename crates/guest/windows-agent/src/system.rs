//! The system facts the Windows platform reads and writes, as pure rules: the UTC time a node's
//! clock is set as, the VM generation counter's device and control code, and the readiness check
//! of the system volume.

use agentrun_guest_wire::AgentError;
use agentrun_guest_wire::operations::{RootfsState, RootfsTransport};

use crate::refusal::{conflict, internal};

/// The VM generation counter's device.
pub const VM_GENERATION_DEVICE: &str = r"\\.\VmGenerationCounter";

/// The control code that reads the counter: device type 0x32, read and write access, function 1,
/// buffered.
pub const VM_GENERATION_IOCTL: u32 = (0x32 << 16) | (3 << 14) | (1 << 2);

/// The counter's size.
pub const VM_GENERATION_BYTES: usize = 16;

/// A volume's flag: it is read-only.
pub const FILE_READ_ONLY_VOLUME: u32 = 0x0008_0000;

/// A UTC calendar time, as `SetSystemTime` takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UtcTime {
    pub year: u16,
    pub month: u16,
    /// 0 is Sunday.
    pub day_of_week: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
    pub milliseconds: u16,
}

/// The UTC calendar time of `unix_nanos`, nanoseconds since the Unix epoch.
pub fn utc_of(unix_nanos: u64) -> UtcTime {
    let seconds = unix_nanos / 1_000_000_000;
    let milliseconds = ((unix_nanos / 1_000_000) % 1000) as u16;
    let days = (seconds / 86_400) as i64;
    let of_day = seconds % 86_400;
    // Civil from days (proleptic Gregorian), the era-based algorithm.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    UtcTime {
        year: u16::try_from(year).unwrap_or(u16::MAX),
        month: month as u16,
        // 1970-01-01 was a Thursday.
        day_of_week: ((days + 4).rem_euclid(7)) as u16,
        day: day as u16,
        hour: (of_day / 3600) as u16,
        minute: (of_day / 60 % 60) as u16,
        second: (of_day % 60) as u16,
        milliseconds,
    }
}

/// Reads a counter's 16 bytes: refused when zero.
pub fn generation_of(bytes: &[u8]) -> Result<[u8; VM_GENERATION_BYTES], AgentError> {
    let counter: [u8; VM_GENERATION_BYTES] = bytes.try_into().map_err(|_| {
        internal(format!(
            "the VM generation counter answered {} bytes",
            bytes.len()
        ))
    })?;
    if counter == [0; VM_GENERATION_BYTES] {
        return Err(internal("the VM generation counter reads zero"));
    }
    Ok(counter)
}

/// The readiness evidence of the system volume `device` (`C:`) whose volume path is `source`:
/// it must be writable NTFS.
pub fn system_volume(
    device: &str,
    source: &str,
    filesystem: &str,
    flags: u32,
) -> Result<RootfsState, AgentError> {
    if !filesystem.eq_ignore_ascii_case("NTFS") {
        return Err(conflict(format!(
            "the system volume {device} is {filesystem}, not NTFS"
        )));
    }
    if flags & FILE_READ_ONLY_VOLUME != 0 {
        return Err(conflict(format!("the system volume {device} is read-only")));
    }
    if !source.starts_with(r"\\?\Volume{") {
        return Err(conflict(format!(
            "the system volume {device} has no volume identity"
        )));
    }
    Ok(RootfsState {
        transport: RootfsTransport::WholeDisk,
        device: device.to_string(),
        source: source.to_string(),
        filesystem: "NTFS".to_string(),
        read_only: false,
        dax: false,
        lower: None,
    })
}

#[cfg(test)]
#[path = "system.test.rs"]
mod tests;
