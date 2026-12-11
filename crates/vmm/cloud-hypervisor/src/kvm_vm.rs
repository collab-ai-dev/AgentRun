//! A VMM's KVM VM, held by the node so the VMM's exit does not end it.
//!
//! The VMM's last thread ends its KVM VM where the VMM holds the VM's last descriptor, and the
//! VM's end (tens of milliseconds under a burst, since every VM's end on the host takes one RCU
//! barrier in turn) then lies between the `SIGKILL` and the reap. The node copies the VM's
//! descriptor through the VMM's pidfd, so the VMM exits in milliseconds, and closes the copy at
//! the release on a closer thread: no kill and no release waits for a VM's end, and the closes
//! that run together share the barrier. A copy that cannot be taken leaves the VM to end in the
//! exit, as without one.

use std::fs;
use std::io;
use std::os::fd::OwnedFd;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender};

use parking_lot::Mutex;

/// The threads that close held VMs.
const CLOSER_THREADS: usize = 32;
/// A closer thread's stack: it only closes descriptors.
const CLOSER_STACK: usize = 128 << 10;
/// The link of a KVM VM's descriptor.
const KVM_VM_LINK: &str = "anon_inode:kvm-vm";

/// Closes held KVM VMs off the releasing thread, on threads started at the first close.
#[derive(Debug, Default)]
pub(crate) struct VmCloser {
    queue: Mutex<Option<Sender<OwnedFd>>>,
}

impl VmCloser {
    /// Hands `vm` to a closer thread; closes it here where no closer thread runs.
    pub(crate) fn close(&self, vm: OwnedFd) {
        let mut queue = self.queue.lock();
        if queue.is_none() {
            *queue = start_closers();
        }
        let unsent = match queue.as_ref() {
            Some(sender) => sender.send(vm).err().map(|error| error.0),
            None => Some(vm),
        };
        drop(queue);
        drop(unsent);
    }
}

/// Starts the closer threads: the sender of their queue, none where no thread starts.
fn start_closers() -> Option<Sender<OwnedFd>> {
    let (sender, receiver) = std::sync::mpsc::channel();
    let receiver = Arc::new(Mutex::new(receiver));
    let mut started = 0;
    for _ in 0..CLOSER_THREADS {
        let receiver = Arc::clone(&receiver);
        let spawned = std::thread::Builder::new()
            .name("ch-vm-close".to_owned())
            .stack_size(CLOSER_STACK)
            .spawn(move || close_queued(&receiver));
        if spawned.is_ok() {
            started += 1;
        }
    }
    (started > 0).then_some(sender)
}

/// Closes what the queue hands, until every sender is gone.
fn close_queued(receiver: &Mutex<Receiver<OwnedFd>>) {
    loop {
        let next = receiver.lock().recv();
        match next {
            Ok(vm) => drop(vm),
            Err(_) => return,
        }
    }
}

/// The number of the one KVM VM descriptor among the links of `fd_dir` (a `/proc/<pid>/fd`):
/// none where there is none or several.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn find_vm_fd(fd_dir: &Path) -> io::Result<Option<i32>> {
    let mut found = None;
    for entry in fs::read_dir(fd_dir)? {
        let Ok(entry) = entry else {
            continue;
        };
        let Some(number) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse::<i32>().ok())
        else {
            continue;
        };
        let Ok(link) = fs::read_link(entry.path()) else {
            continue;
        };
        if link.as_os_str() == KVM_VM_LINK {
            if found.is_some() {
                return Ok(None);
            }
            found = Some(number);
        }
    }
    Ok(found)
}

/// A copy of the KVM VM descriptor of the process `pid` of `pidfd`: none where it holds none
/// or several, or where the number named another file by the time it was copied.
#[cfg(target_os = "linux")]
pub(crate) fn take(pid: u32, pidfd: std::os::fd::BorrowedFd<'_>) -> io::Result<Option<OwnedFd>> {
    let Some(number) = find_vm_fd(Path::new(&format!("/proc/{pid}/fd")))? else {
        return Ok(None);
    };
    let copy =
        rustix::process::pidfd_getfd(pidfd, number, rustix::process::PidfdGetfdFlags::empty())?;
    Ok(is_vm(&copy).then_some(copy))
}

/// Off Linux no VMM runs: nothing is held.
#[cfg(not(target_os = "linux"))]
pub(crate) fn take(pid: u32, pidfd: std::os::fd::BorrowedFd<'_>) -> io::Result<Option<OwnedFd>> {
    let _ = (pid, pidfd);
    Ok(None)
}

/// Whether `fd` is a KVM VM's descriptor.
#[cfg(target_os = "linux")]
fn is_vm(fd: &OwnedFd) -> bool {
    use std::os::fd::AsRawFd;
    fs::read_link(format!("/proc/self/fd/{}", fd.as_raw_fd()))
        .is_ok_and(|link| link.as_os_str() == KVM_VM_LINK)
}

#[cfg(test)]
#[path = "kvm_vm.test.rs"]
mod tests;
