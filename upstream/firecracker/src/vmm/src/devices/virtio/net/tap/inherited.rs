// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

//! A TAP the process inherited as a descriptor.
//!
//! `host_dev_name` of the form `fd:<N>` names descriptor `N` of the process: a TUN file its owner
//! already attached to its TAP, with the virtio header size and the offloads the device offers
//! already set. Every TUN command but three takes the host-wide `rtnl` lock, so the device sends
//! no `TUNSETIFF`, no `TUNSETVNETHDRSZ` of the size the owner set, and no `TUNSETOFFLOAD` of the
//! offloads the owner set. The device records the name `fd:` with no number, so a snapshot holds
//! no descriptor number and a restore names the descriptor again.

use std::collections::BTreeSet;
use std::fs::File;
use std::io::Error as IoError;
use std::os::raw::{c_int, c_uint};
use std::os::unix::io::{FromRawFd, RawFd};
use std::sync::Mutex;

use super::{IFACE_NAME_MAX_LEN, Tap, TapError, build_terminated_if_name};
use crate::devices::virtio::net::generated;

/// The prefix of a `host_dev_name` that names an inherited descriptor. A real interface name
/// cannot contain `:`.
pub const INHERITED_PREFIX: &str = "fd:";

/// The virtio header size the owner of an inherited TAP sets.
const OWNER_VNET_HDR_SIZE: c_int = 12;

/// The offloads the owner of an inherited TAP sets.
const OWNER_OFFLOADS: c_uint =
    generated::TUN_F_CSUM | generated::TUN_F_TSO4 | generated::TUN_F_TSO6 | generated::TUN_F_UFO;

/// `/dev/net/tun`: character device 10:200.
const TUN_MAJOR: u64 = 10;
const TUN_MINOR: u64 = 200;

/// The descriptors a device of this process took: a set that never shrinks, so no number is
/// taken twice, even after its device was dropped and the number reused by the process.
static TAKEN: Mutex<BTreeSet<RawFd>> = Mutex::new(BTreeSet::new());

fn major(rdev: u64) -> u64 {
    ((rdev >> 32) & 0xffff_f000) | ((rdev >> 8) & 0x0000_0fff)
}

fn minor(rdev: u64) -> u64 {
    ((rdev >> 12) & 0xffff_ff00) | (rdev & 0x0000_00ff)
}

/// Parses the descriptor number of `fd:<N>`: a decimal above 2.
fn parse_descriptor(number: &str) -> Result<RawFd, TapError> {
    let refuse = |reason: &str| TapError::InheritedDescriptor(format!("fd:{number}: {reason}"));
    if number.is_empty() {
        return Err(refuse("no descriptor number"));
    }
    if !number.bytes().all(|b| b.is_ascii_digit()) {
        return Err(refuse("not a descriptor number"));
    }
    let fd: RawFd = number
        .parse()
        .map_err(|_| refuse("not a descriptor number"))?;
    if fd <= 2 {
        return Err(refuse("a standard descriptor"));
    }
    Ok(fd)
}

impl Tap {
    /// Opens the TAP that `if_name` names: an inherited descriptor (`fd:<N>`), or an interface by
    /// its name.
    pub fn open(if_name: &str) -> Result<Tap, TapError> {
        match if_name.strip_prefix(INHERITED_PREFIX) {
            Some(number) => Self::open_inherited(number),
            None => Self::open_named(if_name),
        }
    }

    /// Takes descriptor `number` of the process: a TUN file attached to its TAP. The device owns
    /// it from then on and closes it when dropped.
    fn open_inherited(number: &str) -> Result<Tap, TapError> {
        let fd = parse_descriptor(number)?;
        let refuse = |reason: String| TapError::InheritedDescriptor(format!("fd:{fd}: {reason}"));

        let mut taken = TAKEN.lock().expect("Poisoned lock");
        if taken.contains(&fd) {
            return Err(refuse("already taken by this process".to_string()));
        }
        // SAFETY: fstat writes into the zeroed struct it is given; the descriptor is checked by
        // the call, which fails EBADF where the process has no such descriptor.
        let mut stat: libc::stat = unsafe { std::mem::zeroed() };
        // SAFETY: as above.
        if unsafe { libc::fstat(fd, &mut stat) } < 0 {
            return Err(refuse(format!("fstat: {}", IoError::last_os_error())));
        }
        let rdev = u64::from(stat.st_rdev);
        if stat.st_mode & libc::S_IFMT != libc::S_IFCHR
            || major(rdev) != TUN_MAJOR
            || minor(rdev) != TUN_MINOR
        {
            return Err(refuse("not /dev/net/tun".to_string()));
        }
        // The device reads and writes the TAP without blocking. This changes no TUN state and
        // takes no lock of the host.
        // SAFETY: F_GETFL and F_SETFL on a descriptor checked above.
        let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
        // SAFETY: as above.
        if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
            return Err(refuse(format!("fcntl: {}", IoError::last_os_error())));
        }
        taken.insert(fd);
        drop(taken);

        // SAFETY: the descriptor is open, is the TUN device, and no other part of the process
        // owns it: it is taken once.
        let tap_file = unsafe { File::from_raw_fd(fd) };
        Ok(Tap {
            tap_file,
            if_name: build_terminated_if_name(INHERITED_PREFIX)?,
        })
    }

    /// Whether the process inherited this TAP from its owner.
    pub fn is_inherited(&self) -> bool {
        self.if_name_as_str() == INHERITED_PREFIX
    }

    /// Sets the size of the virtio header, unless the owner of an inherited TAP set it already.
    pub fn set_vnet_hdr_size_unless_owned(&self, size: c_int) -> Result<(), TapError> {
        if self.is_inherited() && size == OWNER_VNET_HDR_SIZE {
            return Ok(());
        }
        self.set_vnet_hdr_size(size)
    }

    /// Sets the offloads, unless the owner of an inherited TAP set exactly these already.
    pub fn set_offload_unless_owned(&self, flags: c_uint) -> Result<(), TapError> {
        if self.is_inherited() && flags == OWNER_OFFLOADS {
            return Ok(());
        }
        self.set_offload(flags)
    }

    /// The raw descriptor, for tests.
    #[cfg(test)]
    pub(crate) fn raw(&self) -> RawFd {
        std::os::unix::io::AsRawFd::as_raw_fd(&self.tap_file)
    }
}

const _: () = assert!(INHERITED_PREFIX.len() < IFACE_NAME_MAX_LEN);

#[cfg(test)]
mod tests {
    use std::os::unix::io::{AsRawFd, IntoRawFd};

    use super::*;

    fn open_tun() -> RawFd {
        std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open("/dev/net/tun")
            .unwrap()
            .into_raw_fd()
    }

    #[test]
    fn test_parse_descriptor() {
        assert_eq!(parse_descriptor("3").unwrap(), 3);
        assert_eq!(parse_descriptor("34").unwrap(), 34);
        for bad in ["", "0", "1", "2", "-3", "+3", "3a", " 3", "99999999999"] {
            parse_descriptor(bad).unwrap_err();
        }
    }

    #[test]
    fn test_bare_prefix_is_refused() {
        let err = Tap::open("fd:").unwrap_err();
        assert!(matches!(err, TapError::InheritedDescriptor(_)), "{err}");
    }

    #[test]
    fn test_open_inherited_tun() {
        // An attached TAP needs CAP_NET_ADMIN; the descriptor checks need only the TUN device.
        let fd = open_tun();
        let tap = Tap::open(&format!("fd:{fd}")).unwrap();
        assert!(tap.is_inherited());
        assert_eq!(tap.if_name_as_str(), "fd:");
        assert_eq!(tap.raw(), fd);
        // SAFETY: the descriptor is the tap's.
        let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
        assert_ne!(flags & libc::O_NONBLOCK, 0);
        // The owner's header size is not sent again.
        tap.set_vnet_hdr_size_unless_owned(OWNER_VNET_HDR_SIZE)
            .unwrap();
        // A number is taken once, even after its device is dropped.
        drop(tap);
        let err = Tap::open(&format!("fd:{fd}")).unwrap_err();
        assert!(err.to_string().contains("already taken"), "{err}");
    }

    #[test]
    fn test_open_inherited_refuses_another_file() {
        let file = std::fs::File::open("/dev/null").unwrap();
        let fd = file.as_raw_fd();
        let err = Tap::open(&format!("fd:{fd}")).unwrap_err();
        assert!(err.to_string().contains("not /dev/net/tun"), "{err}");
        // The refused descriptor stays the caller's.
        drop(file);
    }

    #[test]
    fn test_open_inherited_refuses_a_closed_descriptor() {
        let err = Tap::open("fd:65000").unwrap_err();
        assert!(err.to_string().contains("fstat"), "{err}");
    }
}
