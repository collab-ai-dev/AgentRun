//! Linux: the runtime enters the container's namespaces before it starts the sentry, so the
//! sentry inherits them: the network namespace first, then IPC, then UTS; then the `net.*`
//! sysctls, the ping range of the sentry's group, and `oom_score_adj`.

use std::fs::OpenOptions;
use std::io::Write as _;
use std::os::fd::AsFd;

use rustix::fs::{Mode, OFlags};
use rustix::net::{AddressFamily, RecvFlags, SendFlags, SocketFlags, SocketType};
use rustix::thread::{LinkNameSpaceType, UnshareFlags};

use crate::error::{Error, IoContext, io, refused};
use crate::host::EnterRequest;
use crate::idmap::{self, SENTRY_ID};
use crate::spec::Ns;
use crate::sys;

/// The file of the ping range.
const PING_RANGE: &str = "/proc/sys/net/ipv4/ping_group_range";

/// Enters the namespaces and writes what the container's start needs.
pub fn enter(request: &EnterRequest<'_>) -> Result<(), Error> {
    let ns = request.namespaces;
    match &ns.network {
        Ns::New => {
            match request.userns {
                Some(u) => crate::userns::enter_new_network(u.fd.as_fd())?,
                None => sys::unshare(UnshareFlags::NEWNET)
                    .io_context(|| "unshare a network namespace".to_owned())?,
            }
            lo_up()?;
        }
        Ns::Path(p) => join(p, LinkNameSpaceType::Network)?,
        Ns::Absent => {}
    }
    match &ns.ipc {
        Ns::New if request.keeper => sys::unshare(UnshareFlags::NEWIPC)
            .io_context(|| "unshare an ipc namespace".to_owned())?,
        Ns::Path(p) => join(p, LinkNameSpaceType::InterProcessCommunication)?,
        Ns::New | Ns::Absent => {}
    }
    match &ns.uts {
        Ns::New => {
            sys::unshare(UnshareFlags::NEWUTS)
                .io_context(|| "unshare a uts namespace".to_owned())?;
            if let Some(h) = request.hostname {
                rustix::system::sethostname(h.as_bytes())
                    .io_context(|| format!("set the host name {h}"))?;
            }
            if let Some(d) = request.domainname {
                rustix::system::setdomainname(d.as_bytes())
                    .io_context(|| format!("set the domain name {d}"))?;
            }
        }
        Ns::Path(p) => join(p, LinkNameSpaceType::HostNameAndNISDomainName)?,
        Ns::Absent => {}
    }
    for (key, value) in request.sysctls {
        let path = format!("/proc/sys/{}", key.replace('.', "/"));
        write_file(&path, value)?;
    }
    if !request.keeper
        && let Some(u) = request.userns
    {
        // The guest's ID of the sentry's group must ping in the container's network namespace.
        let group = idmap::outside(&u.gid, SENTRY_ID).ok_or_else(|| {
            refused(format!(
                "the container's user namespace does not map {SENTRY_ID}, the id that the sentry runs as in it"
            ))
        })?;
        let text =
            std::fs::read_to_string(PING_RANGE).io_context(|| format!("read {PING_RANGE}"))?;
        let (low, high) = idmap::parse_ping_range(&text)
            .ok_or_else(|| refused(format!("{PING_RANGE} does not hold two numbers")))?;
        let (new_low, new_high) = idmap::ping_range(low, high, group);
        if (new_low, new_high) != (low, high) {
            write_file(PING_RANGE, &format!("{new_low} {new_high}"))?;
        }
    }
    if let Some(adj) = request.oom_score_adj {
        write_file("/proc/self/oom_score_adj", &adj.to_string())?;
    }
    Ok(())
}

fn join(path: &str, kind: LinkNameSpaceType) -> Result<(), Error> {
    let fd = rustix::fs::open(path, OFlags::RDONLY | OFlags::CLOEXEC, Mode::empty())
        .io_context(|| format!("open {path}"))?;
    rustix::thread::move_into_link_name_space(fd.as_fd(), Some(kind))
        .io_context(|| format!("enter {path}"))
}

fn write_file(path: &str, value: &str) -> Result<(), Error> {
    let mut f = OpenOptions::new()
        .write(true)
        .open(path)
        .io_context(|| format!("open {path}"))?;
    f.write_all(value.as_bytes())
        .io_context(|| format!("write {path}"))
}

/// `RTM_NEWLINK`.
const RTM_NEWLINK: u16 = 16;
/// `NLM_F_REQUEST | NLM_F_ACK`.
const REQUEST_ACK: u16 = 1 | 4;
/// `NLMSG_ERROR`.
const NLMSG_ERROR: u16 = 2;
/// `IFF_UP`.
const IFF_UP: u32 = 1;

/// The one raw route message that sets `lo` up: 32 bytes, `RTM_NEWLINK` with
/// `NLM_F_REQUEST | NLM_F_ACK`, sequence 1, index 1, flags and change `IFF_UP`.
pub fn lo_up_message() -> [u8; 32] {
    let mut m = [0u8; 32];
    m[0..4].copy_from_slice(&32u32.to_ne_bytes());
    m[4..6].copy_from_slice(&RTM_NEWLINK.to_ne_bytes());
    m[6..8].copy_from_slice(&REQUEST_ACK.to_ne_bytes());
    m[8..12].copy_from_slice(&1u32.to_ne_bytes());
    // ifinfomsg: family 0, pad, type 0, index 1, flags, change.
    m[20..24].copy_from_slice(&1i32.to_ne_bytes());
    m[24..28].copy_from_slice(&IFF_UP.to_ne_bytes());
    m[28..32].copy_from_slice(&IFF_UP.to_ne_bytes());
    m
}

/// Sets `lo` up in the current network namespace; the answer must be an `NLMSG_ERROR` with
/// errno 0.
fn lo_up() -> Result<(), Error> {
    let what = || "set lo up".to_owned();
    let sock = rustix::net::socket_with(
        AddressFamily::NETLINK,
        SocketType::RAW,
        SocketFlags::CLOEXEC,
        // NETLINK_ROUTE is protocol 0.
        None,
    )
    .io_context(what)?;
    let kernel = rustix::net::netlink::SocketAddrNetlink::new(0, 0);
    rustix::net::sendto(&sock, &lo_up_message(), SendFlags::empty(), &kernel).io_context(what)?;
    let mut answer = [0u8; 1024];
    let (_, n) = rustix::net::recv(&sock, &mut answer[..], RecvFlags::empty()).io_context(what)?;
    if n < 20 || u16::from_ne_bytes([answer[4], answer[5]]) != NLMSG_ERROR {
        return Err(refused(
            "set lo up: the kernel's answer is no acknowledgement",
        ));
    }
    let errno = i32::from_ne_bytes([answer[16], answer[17], answer[18], answer[19]]);
    if errno != 0 {
        return Err(io(what(), std::io::Error::from_raw_os_error(-errno)));
    }
    Ok(())
}
