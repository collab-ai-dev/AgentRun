//! The TAP queues a Cloud Hypervisor VMM holds. They reached it over its API socket, so no
//! descriptor number is recorded for them: they are found among its descriptors linked to the
//! TUN device, and a copy is kept only where the kernel reports it attached to the TAP asked
//! for, not merely the lowest TUN descriptor.

use std::io;
use std::os::fd::{BorrowedFd, OwnedFd};
use std::path::Path;

/// What a descriptor of the TUN device links to.
const TUN_LINK: &str = "/dev/net/tun";

/// The numbers of the descriptors under `fd_dir` (a process's `/proc/<pid>/fd`) linked to the
/// TUN device, lowest first. A descriptor closed while the directory is read is skipped.
pub fn find_tun_fds(fd_dir: &Path) -> io::Result<Vec<i32>> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(fd_dir)? {
        let entry = entry?;
        let Some(number) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse::<i32>().ok())
        else {
            continue;
        };
        match std::fs::read_link(entry.path()) {
            Ok(target) if target == Path::new(TUN_LINK) => found.push(number),
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    found.sort_unstable();
    Ok(found)
}

/// The TAP a TUN descriptor is attached to, read from its fdinfo text (its `iff:` line); none
/// where it is attached to no TAP.
pub fn attached_tap(fdinfo: &str) -> Option<&str> {
    fdinfo
        .lines()
        .find_map(|line| line.strip_prefix("iff:"))
        .map(str::trim)
        .filter(|name| !name.is_empty())
}

/// Copies of every TUN descriptor process `pid` holds, taken through its pidfd, lowest first. A
/// descriptor the process closed meanwhile is skipped.
#[cfg(target_os = "linux")]
pub fn take(pid: u32, pidfd: BorrowedFd<'_>) -> io::Result<Vec<OwnedFd>> {
    let numbers = find_tun_fds(&Path::new("/proc").join(pid.to_string()).join("fd"))?;
    let mut copies = Vec::with_capacity(numbers.len());
    for number in numbers {
        match rustix::process::pidfd_getfd(pidfd, number, rustix::process::PidfdGetfdFlags::empty())
        {
            Ok(copy) => copies.push(copy),
            Err(rustix::io::Errno::BADF) => {}
            Err(errno) => return Err(io::Error::from(errno)),
        }
    }
    Ok(copies)
}

/// Copies of a process's TUN descriptors: this system has no pidfd.
#[cfg(not(target_os = "linux"))]
pub fn take(pid: u32, pidfd: BorrowedFd<'_>) -> io::Result<Vec<OwnedFd>> {
    let _ = (pid, pidfd);
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "taking a process's descriptors needs a pidfd",
    ))
}

/// The copy of the queue of `tap` that process `pid` holds: of its TUN descriptors, the one the
/// kernel reports attached to `tap`, read from the copy's own fdinfo. None where it holds none.
pub fn take_attached(pid: u32, pidfd: BorrowedFd<'_>, tap: &str) -> io::Result<Option<OwnedFd>> {
    for copy in take(pid, pidfd)? {
        if attached_to(&copy)?.as_deref() == Some(tap) {
            return Ok(Some(copy));
        }
    }
    Ok(None)
}

/// The TAP our copy `fd` of a TUN descriptor is attached to.
fn attached_to(fd: &OwnedFd) -> io::Result<Option<String>> {
    use std::os::fd::AsRawFd;
    let fdinfo = std::fs::read_to_string(format!("/proc/self/fdinfo/{}", fd.as_raw_fd()))?;
    Ok(attached_tap(&fdinfo).map(str::to_owned))
}

#[cfg(test)]
#[path = "tun_fds.test.rs"]
mod tests;
