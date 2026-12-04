// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

//! The size of a file that backs guest memory, a pmem device or a drive.
//!
//! `fstat` reports a block device as 0 bytes, and a seek of a block device to its end takes the
//! device's inode lock exclusively, behind every buffered read of the device: guests of one
//! checkpoint that map one memory device would wait for each other's reads. A block device is
//! asked its size (`BLKGETSIZE64`); any other file is sought to its end.

use std::fs::File;
use std::io::{self, Seek, SeekFrom};
use std::os::fd::AsRawFd;
use std::os::unix::fs::FileTypeExt;

/// `BLKGETSIZE64`: the size of a block device in bytes.
#[allow(clippy::cast_possible_wrap)]
const BLKGETSIZE64: libc::Ioctl = 0x8008_1272_u32 as libc::Ioctl;

/// Whether `file` is a block device.
pub fn is_block_device(file: &File) -> io::Result<bool> {
    Ok(file.metadata()?.file_type().is_block_device())
}

/// The size of a block device.
pub fn block_device_size(file: &File) -> io::Result<u64> {
    let mut size: u64 = 0;
    // SAFETY: BLKGETSIZE64 writes one u64 into the pointer it is given.
    if unsafe { libc::ioctl(file.as_raw_fd(), BLKGETSIZE64, &mut size) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(size)
}

/// The size of a file that backs guest memory, a pmem device or a drive: `BLKGETSIZE64` for a
/// block device, `lseek(SEEK_END)` otherwise.
pub fn backing_size(file: &File) -> io::Result<u64> {
    if is_block_device(file)? {
        return block_device_size(file);
    }
    let mut file = file;
    file.seek(SeekFrom::End(0))
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use vmm_sys_util::tempfile::TempFile;

    use super::*;

    #[test]
    fn test_regular_file_is_sought() {
        let mut file = TempFile::new().unwrap().into_file();
        file.write_all(&[1; 5000]).unwrap();
        assert!(!is_block_device(&file).unwrap());
        assert_eq!(backing_size(&file).unwrap(), 5000);
    }

    #[test]
    fn test_block_device_query_of_a_regular_file_fails() {
        let file = TempFile::new().unwrap().into_file();
        block_device_size(&file).unwrap_err();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn test_loop_device_is_asked_its_size() {
        // Needs root to attach a loop device; skipped elsewhere.
        let backing = TempFile::new().unwrap();
        backing.as_file().set_len(2 << 20).unwrap();
        let Ok(out) = std::process::Command::new("losetup")
            .args(["--find", "--show"])
            .arg(backing.as_path())
            .output()
        else {
            return;
        };
        if !out.status.success() {
            return;
        }
        let device = String::from_utf8(out.stdout).unwrap().trim().to_string();
        let size = File::open(&device).and_then(|file| backing_size(&file));
        let _ = std::process::Command::new("losetup")
            .args(["-d", &device])
            .status();
        assert_eq!(size.unwrap(), 2 << 20);
    }
}
