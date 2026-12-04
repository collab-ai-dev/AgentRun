//! Linux: the container's user namespace, made by a one-thread child whose maps the runtime
//! writes as root of the guest's namespace, or opened by its path and its own maps read through
//! a child that joins it. The runtime itself never enters it.

use std::fs::OpenOptions;
use std::io::{Read as _, Write as _};
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};

use rustix::fs::{Mode, OFlags};
use rustix::pipe::{PipeFlags, pipe_with};
use rustix::process::{Pid, WaitOptions};
use rustix::thread::{LinkNameSpaceType, UnshareFlags};

use crate::error::{Error, IoContext, refused};
use crate::host::UserNs;
use crate::idmap::{self, IdMap};
use crate::spec::UserNamespace;
use crate::sys::{self, Forked};

/// Makes or opens the namespace a spec asks.
pub fn user_namespace(plan: &UserNamespace) -> Result<Option<UserNs>, Error> {
    match plan {
        UserNamespace::None => Ok(None),
        UserNamespace::New { uid, gid } => Ok(Some(UserNs {
            fd: make(uid, gid)?,
            uid: uid.clone(),
            gid: gid.clone(),
        })),
        UserNamespace::Join { path, expect } => open(path, expect.as_ref()).map(Some),
    }
}

/// A child that the runtime waits for when it is done with it, whatever happens.
struct Child {
    pid: i32,
}

impl Drop for Child {
    fn drop(&mut self) {
        if let Some(pid) = Pid::from_raw(self.pid) {
            let _ = rustix::process::waitpid(Some(pid), WaitOptions::empty());
        }
    }
}

/// Makes a new user namespace with these maps: a child unshares one and waits, the runtime
/// writes its maps and opens its descriptor, then lets it end.
pub fn make(uid: &[IdMap], gid: &[IdMap]) -> Result<OwnedFd, Error> {
    let (ready_r, ready_w) = pipe_with(PipeFlags::CLOEXEC).io_context(|| "pipe".to_owned())?;
    let (go_r, go_w) = pipe_with(PipeFlags::CLOEXEC).io_context(|| "pipe".to_owned())?;
    match sys::fork().io_context(|| "fork".to_owned())? {
        Forked::Child => {
            drop(ready_r);
            drop(go_w);
            let ok = sys::unshare(UnshareFlags::NEWUSER).is_ok();
            let _ = rustix::io::write(&ready_w, &[u8::from(ok)]);
            let mut byte = [0u8; 1];
            let _ = rustix::io::read(&go_r, &mut byte);
            sys::exit_now(0)
        }
        Forked::Parent { child } => {
            let child = Child { pid: child };
            drop(ready_w);
            drop(go_r);
            let mut byte = [0u8; 1];
            let n = rustix::io::read(&ready_r, &mut byte).unwrap_or(0);
            if n != 1 || byte[0] != 1 {
                return Err(refused("a child could not unshare a user namespace"));
            }
            write_map(child.pid, "uid_map", uid)?;
            write_map(child.pid, "gid_map", gid)?;
            let path = format!("/proc/{}/ns/user", child.pid);
            let fd = rustix::fs::open(
                path.as_str(),
                OFlags::RDONLY | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .io_context(|| format!("open {path}"))?;
            drop(go_w);
            drop(child);
            Ok(fd)
        }
    }
}

/// Writes a map in one write of its lines.
fn write_map(pid: i32, file: &str, map: &[IdMap]) -> Result<(), Error> {
    let path = format!("/proc/{pid}/{file}");
    let text = idmap::format(map);
    let mut f = OpenOptions::new()
        .write(true)
        .open(&path)
        .io_context(|| format!("open {path}"))?;
    let n = f
        .write(text.as_bytes())
        .io_context(|| format!("write {path}"))?;
    if n != text.len() {
        return Err(refused(format!("write {path}: the map was cut")));
    }
    Ok(())
}

/// Opens the namespace at `path` and reads its own maps through a child that joins it.
pub fn open(path: &str, expect: Option<&(Vec<IdMap>, Vec<IdMap>)>) -> Result<UserNs, Error> {
    let fd = rustix::fs::open(path, OFlags::RDONLY | OFlags::CLOEXEC, Mode::empty())
        .io_context(|| format!("open {path}"))?;
    let unreadable = || refused("the maps of a user namespace could not be read");
    let text = read_through_child(fd.as_fd()).map_err(|_| unreadable())?;
    let mut parts = text.split(|b| *b == 0);
    let (Some(uid), Some(gid), Some(setgroups)) = (parts.next(), parts.next(), parts.next()) else {
        return Err(unreadable());
    };
    let as_text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    let uid = idmap::parse(&as_text(uid)).ok_or_else(unreadable)?;
    let gid = idmap::parse(&as_text(gid)).ok_or_else(unreadable)?;
    if let Some((want_uid, want_gid)) = expect
        && (idmap::sorted(&uid) != idmap::sorted(want_uid)
            || idmap::sorted(&gid) != idmap::sorted(want_gid))
    {
        return Err(refused(format!(
            "the user namespace {path} has other maps than linux.uidMappings and gidMappings"
        )));
    }
    if as_text(setgroups).trim() == "deny" {
        return Err(refused(format!(
            "the user namespace {path} denies setgroups, which the sentry needs"
        )));
    }
    idmap::check_sentry_id(&uid, &gid)?;
    Ok(UserNs { fd, uid, gid })
}

/// The bytes of `uid_map`, `gid_map` and `setgroups` of a namespace, each followed by a 0 byte,
/// as a child that joined it reads them.
fn read_through_child(ns: BorrowedFd<'_>) -> Result<Vec<u8>, ()> {
    let (r, w) = pipe_with(PipeFlags::CLOEXEC).map_err(|_| ())?;
    match sys::fork().map_err(|_| ())? {
        Forked::Child => {
            drop(r);
            if rustix::thread::move_into_link_name_space(ns, Some(LinkNameSpaceType::User)).is_err()
            {
                sys::exit_now(1);
            }
            for file in [
                "/proc/self/uid_map",
                "/proc/self/gid_map",
                "/proc/self/setgroups",
            ] {
                let Ok(f) = rustix::fs::open(file, OFlags::RDONLY | OFlags::CLOEXEC, Mode::empty())
                else {
                    sys::exit_now(1)
                };
                let mut buf = [0u8; 4096];
                loop {
                    match rustix::io::read(&f, &mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            if write_all_raw(w.as_fd(), &buf[..n]).is_err() {
                                sys::exit_now(1);
                            }
                        }
                        Err(rustix::io::Errno::INTR) => continue,
                        Err(_) => sys::exit_now(1),
                    }
                }
                if write_all_raw(w.as_fd(), &[0]).is_err() {
                    sys::exit_now(1);
                }
            }
            sys::exit_now(0)
        }
        Forked::Parent { child } => {
            drop(w);
            let mut out = Vec::new();
            let mut file = std::fs::File::from(r);
            let read = file.read_to_end(&mut out);
            let status = Pid::from_raw(child)
                .and_then(|pid| rustix::process::waitpid(Some(pid), WaitOptions::empty()).ok())
                .flatten()
                .and_then(|(_, s)| s.exit_status());
            if read.is_err() || status != Some(0) {
                return Err(());
            }
            Ok(out)
        }
    }
}

fn write_all_raw(fd: BorrowedFd<'_>, mut bytes: &[u8]) -> Result<(), rustix::io::Errno> {
    while !bytes.is_empty() {
        match rustix::io::write(fd, bytes) {
            Ok(n) => bytes = &bytes[n..],
            Err(rustix::io::Errno::INTR) => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// Enters a new network namespace that a child made after it joined `userns`, and sets nothing
/// else: the user namespace owns the network namespace.
pub fn enter_new_network(userns: BorrowedFd<'_>) -> Result<(), Error> {
    let (ready_r, ready_w) = pipe_with(PipeFlags::CLOEXEC).io_context(|| "pipe".to_owned())?;
    let (go_r, go_w) = pipe_with(PipeFlags::CLOEXEC).io_context(|| "pipe".to_owned())?;
    match sys::fork().io_context(|| "fork".to_owned())? {
        Forked::Child => {
            drop(ready_r);
            drop(go_w);
            let ok =
                rustix::thread::move_into_link_name_space(userns, Some(LinkNameSpaceType::User))
                    .is_ok()
                    && sys::unshare(UnshareFlags::NEWNET).is_ok();
            let _ = rustix::io::write(&ready_w, &[u8::from(ok)]);
            let mut byte = [0u8; 1];
            let _ = rustix::io::read(&go_r, &mut byte);
            sys::exit_now(0)
        }
        Forked::Parent { child } => {
            let child = Child { pid: child };
            drop(ready_w);
            drop(go_r);
            let mut byte = [0u8; 1];
            let n = rustix::io::read(&ready_r, &mut byte).unwrap_or(0);
            if n != 1 || byte[0] != 1 {
                return Err(refused(
                    "a child could not make a network namespace in the container's user namespace",
                ));
            }
            let path = format!("/proc/{}/ns/net", child.pid);
            let net = rustix::fs::open(
                path.as_str(),
                OFlags::RDONLY | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .io_context(|| format!("open {path}"))?;
            rustix::thread::move_into_link_name_space(
                net.as_fd(),
                Some(LinkNameSpaceType::Network),
            )
            .io_context(|| format!("enter {path}"))?;
            drop(go_w);
            drop(child);
            Ok(())
        }
    }
}
