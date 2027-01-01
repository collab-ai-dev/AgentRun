//! The guest's clock, uptime, VM generation counter and system volume, over Win32.

use std::io;
use std::os::windows::io::AsRawHandle;
use std::ptr::{null, null_mut};

use agentrun_guest_wire::AgentError;
use windows_sys::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, SYSTEMTIME};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, GetVolumeInformationW,
    GetVolumeNameForVolumeMountPointW, OPEN_EXISTING,
};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::SystemInformation::{GetTickCount64, SetSystemTime};

use super::owned;
use crate::binding::Generation;
use crate::command_line::wide;
use crate::platform::Readiness;
use crate::refusal::{internal, io as io_refusal};
use crate::system::{
    VM_GENERATION_BYTES, VM_GENERATION_DEVICE, VM_GENERATION_IOCTL, generation_of, system_volume,
    utc_of,
};

/// Microseconds since the guest booted.
#[allow(unsafe_code)]
pub fn uptime_us() -> u64 {
    // SAFETY: takes no arguments and reads a counter.
    unsafe { GetTickCount64() }.saturating_mul(1000)
}

/// Sets the guest's clock to `unix_nanos`, in UTC.
#[allow(unsafe_code)]
pub fn set_clock(unix_nanos: u64) -> Result<(), AgentError> {
    let utc = utc_of(unix_nanos);
    let time = SYSTEMTIME {
        wYear: utc.year,
        wMonth: utc.month,
        wDayOfWeek: utc.day_of_week,
        wDay: utc.day,
        wHour: utc.hour,
        wMinute: utc.minute,
        wSecond: utc.second,
        wMilliseconds: utc.milliseconds,
    };
    // SAFETY: `time` is a valid SYSTEMTIME that outlives the call; the call enables the
    // privilege it needs for its duration.
    if unsafe { SetSystemTime(&time) } == 0 {
        return Err(io_refusal("set the clock", &io::Error::last_os_error()));
    }
    Ok(())
}

/// Reads the VM generation counter: refused when its device is absent or it reads zero.
#[allow(unsafe_code)]
pub fn generation_counter() -> Result<Generation, AgentError> {
    let path = wide(VM_GENERATION_DEVICE);
    // SAFETY: `path` is NUL-ended; no security attributes and no template.
    let raw = unsafe {
        CreateFileW(
            path.as_ptr(),
            // The control code demands both of the handle.
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            null(),
            OPEN_EXISTING,
            0,
            null_mut(),
        )
    };
    let device = owned(raw).map_err(|error| {
        let refused = io_refusal("open the VM generation counter", &error);
        AgentError {
            // Its driver may start after the service.
            retryable: error.kind() == io::ErrorKind::NotFound,
            ..refused
        }
    })?;
    let mut counter = [0u8; VM_GENERATION_BYTES];
    let mut returned = 0u32;
    // SAFETY: the device is open; the output buffer holds the 16 bytes it is said to.
    let read = unsafe {
        DeviceIoControl(
            device.as_raw_handle(),
            VM_GENERATION_IOCTL,
            null(),
            0,
            counter.as_mut_ptr().cast(),
            VM_GENERATION_BYTES as u32,
            &mut returned,
            null_mut(),
        )
    };
    if read == 0 {
        return Err(io_refusal(
            "read the VM generation counter",
            &io::Error::last_os_error(),
        ));
    }
    generation_of(counter.get(..returned as usize).unwrap_or_default())
}

fn from_wide(units: &[u16]) -> String {
    let end = units
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

/// The readiness evidence: a writable NTFS system volume and its identity.
#[allow(unsafe_code)]
pub fn readiness() -> Result<Readiness, AgentError> {
    let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_string());
    let root = wide(&format!("{drive}\\"));
    let mut filesystem = [0u16; 64];
    let mut flags = 0u32;
    let mut serial = 0u32;
    let mut longest = 0u32;
    // SAFETY: `root` is NUL-ended; every buffer is passed with its length in units.
    let read = unsafe {
        GetVolumeInformationW(
            root.as_ptr(),
            null_mut(),
            0,
            &mut serial,
            &mut longest,
            &mut flags,
            filesystem.as_mut_ptr(),
            filesystem.len() as u32,
        )
    };
    if read == 0 {
        return Err(io_refusal(
            "read the system volume",
            &io::Error::last_os_error(),
        ));
    }
    let mut volume = [0u16; 64];
    // SAFETY: `root` is NUL-ended; the buffer is passed with its length in units.
    let named = unsafe {
        GetVolumeNameForVolumeMountPointW(root.as_ptr(), volume.as_mut_ptr(), volume.len() as u32)
    };
    if named == 0 {
        return Err(internal(format!(
            "cannot read the system volume's identity: {}",
            io::Error::last_os_error()
        )));
    }
    let rootfs = system_volume(&drive, &from_wide(&volume), &from_wide(&filesystem), flags)?;
    Ok(Readiness {
        rootfs,
        vm_generation_device: generation_counter().is_ok(),
    })
}
