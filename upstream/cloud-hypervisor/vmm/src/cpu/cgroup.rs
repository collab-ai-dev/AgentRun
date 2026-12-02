// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! vCPU threads that move themselves into a cgroup a manager lent.
//!
//! `PUT vm.vcpu-cgroup` lends, with no body, exactly one descriptor: the
//! `cgroup.threads` file of a threaded cgroup, open for writing. The HTTP
//! thread keeps it for the process's life; a second loan answers 400. Each
//! vCPU thread, after it set its CPU affinity and before its seccomp filter
//! (where it has one of its own to install) and its first `KVM_RUN`, writes
//! `0` to it, which moves the writing thread alone. A thread that moves
//! itself takes no lock that other processes' forks and exits wait on, as a
//! move by another process does. A failed move stops that vCPU before any
//! guest instruction and fails the boot, restore or resize that started it.

use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::FileExt;
use std::sync::{Mutex, OnceLock};

use crate::api::http::carried::{Accepted, Refused, descriptors, no_body};

static LENT: OnceLock<File> = OnceLock::new();
static FAILED: Mutex<Option<String>> = Mutex::new(None);

/// Moves the calling thread into the lent cgroup, where one was lent. The
/// write is positional: the vCPU filter allows `pwrite64`, not `write`, and
/// a thread made ahead already runs under it.
pub(super) fn enter() -> io::Result<()> {
    match LENT.get() {
        Some(threads) => threads.write_at(b"0", 0).map(drop),
        None => Ok(()),
    }
}

/// Records a vCPU that did not move, for the thread that started it.
pub(super) fn failed(vcpu_id: u32, error: &io::Error) {
    let mut failed = FAILED.lock().unwrap_or_else(|p| p.into_inner());
    failed.get_or_insert_with(|| format!("vCPU {vcpu_id} did not move into its cgroup: {error}"));
}

/// Fails where a vCPU just started did not move.
pub(super) fn check() -> io::Result<()> {
    match FAILED.lock().unwrap_or_else(|p| p.into_inner()).take() {
        Some(why) => Err(io::Error::other(why)),
        None => Ok(()),
    }
}

fn writable(file: &File) -> Result<(), Refused> {
    // SAFETY: F_GETFL on a descriptor this function borrows reads its flags
    // and takes no pointer.
    let flags = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETFL) };
    if flags < 0 {
        return Err(Refused::new(format!(
            "the descriptor's flags cannot be read: {}",
            io::Error::last_os_error()
        )));
    }
    if flags & libc::O_ACCMODE == libc::O_RDONLY {
        return Err(Refused::new("the descriptor is not open for writing"));
    }
    Ok(())
}

/// `vm.vcpu-cgroup`: served on the HTTP thread; it needs no VM.
pub(crate) fn accept(body: Option<&[u8]>, files: Vec<File>) -> Result<Accepted, Refused> {
    no_body(body)?;
    let mut files = descriptors(files, 1)?;
    let threads = files.remove(0);
    writable(&threads)?;
    LENT.set(threads)
        .map_err(|_| Refused::new("a vCPU cgroup was lent already"))?;
    Ok(Accepted::Answered(None))
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use super::*;

    // The loan is the process's: one test touches it.
    #[test]
    fn one_writable_descriptor_is_lent_once() {
        let dir = env::temp_dir().join(format!("vcpu-cgroup-{}", process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("cgroup.threads");
        fs::write(&path, b"").unwrap();

        accept(None, Vec::new()).err().unwrap();
        let read_only = File::open(&path).unwrap();
        accept(None, vec![read_only]).err().unwrap();
        let writable = File::options().write(true).open(&path).unwrap();
        accept(Some(b"{}"), vec![writable]).err().unwrap();

        let writable = File::options().write(true).open(&path).unwrap();
        assert!(matches!(
            accept(None, vec![writable]),
            Ok(Accepted::Answered(None))
        ));
        let again = File::options().write(true).open(&path).unwrap();
        accept(None, vec![again]).err().unwrap();

        enter().unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"0");
        check().unwrap();
        failed(3, &io::Error::other("refused"));
        check().unwrap_err();
        check().unwrap();
        fs::remove_dir_all(&dir).unwrap();
    }
}
