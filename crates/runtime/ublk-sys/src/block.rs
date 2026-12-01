//! The block-layer calls a device's server makes on the device it serves.

use std::io;
use std::os::fd::{AsRawFd, BorrowedFd};

use crate::abi::io;

/// `BLKRASET`: sets the device's read-ahead, in 512-byte sectors.
const BLKRASET: u32 = io(0x12, 98);
/// `BLKRAGET`: reads the device's read-ahead, in 512-byte sectors.
const BLKRAGET: u32 = io(0x12, 99);

/// Sets the read-ahead of the block device `device` is open on to `sectors` 512-byte sectors.
/// Needs `CAP_SYS_ADMIN`; waits for nothing.
#[allow(unsafe_code)]
pub fn set_read_ahead(device: BorrowedFd<'_>, sectors: u64) -> io::Result<()> {
    let arg = libc::c_ulong::try_from(sectors)
        .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    // SAFETY: BLKRASET takes its argument by value and touches no user memory.
    let r = unsafe { libc::ioctl(device.as_raw_fd(), BLKRASET as libc::Ioctl, arg) };
    if r < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// The read-ahead of the block device `device` is open on, in 512-byte sectors.
#[allow(unsafe_code)]
pub fn read_ahead(device: BorrowedFd<'_>) -> io::Result<u64> {
    let mut value: libc::c_long = 0;
    // SAFETY: BLKRAGET writes one `long` into `value`, which outlives the call.
    let r = unsafe { libc::ioctl(device.as_raw_fd(), BLKRAGET as libc::Ioctl, &raw mut value) };
    if r < 0 {
        return Err(io::Error::last_os_error());
    }
    u64::try_from(value).map_err(|_| io::Error::from(io::ErrorKind::InvalidData))
}
