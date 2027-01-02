//! The guests that an earlier process paged, as the next one finds them at its start.

use std::path::PathBuf;

#[cfg(target_os = "linux")]
use agentrun_uffd_sys::Userfaultfd;

/// The VMMs' descriptors whose pagers are gone, taken all at once: a process takes them before it
/// gives up what reaching into another one needs, the right to trace and the reach out of a
/// ruleset. Each goes to the pager that goes on with its guest.
#[derive(Debug, Default)]
pub struct LeftGuests {
    /// By the VMM's pid and start time; what could not be taken says why to the pager that asks.
    #[cfg(target_os = "linux")]
    taken: parking_lot::Mutex<std::collections::BTreeMap<(i32, u64), Taken>>,
}

#[cfg(target_os = "linux")]
type Taken = crate::error::Result<Userfaultfd>;

// `userfaultfd` is Linux's alone: no other system has guests to take over.
#[cfg(not(target_os = "linux"))]
impl LeftGuests {
    /// Takes nothing.
    pub fn of(_dirs: impl IntoIterator<Item = PathBuf>) -> Self {
        LeftGuests::default()
    }

    /// Lets go of nothing.
    pub fn clear(&self) {}
}

#[cfg(target_os = "linux")]
impl LeftGuests {
    /// Takes the descriptor of every guest whose pager left its records in one of `dirs`. A
    /// directory that holds none is passed over.
    pub fn of(dirs: impl IntoIterator<Item = PathBuf>) -> Self {
        let taken = (dirs.into_iter())
            .filter_map(|dir| crate::Records::in_dir(&dir).vmm().ok())
            .map(|vmm| {
                let descriptor = crate::take_over(vmm.pid, vmm.start_time);
                ((vmm.pid, vmm.start_time), descriptor)
            })
            .collect();
        LeftGuests {
            taken: parking_lot::Mutex::new(taken),
        }
    }

    /// The descriptor of `vmm`: the one that was taken, else the one that it holds now.
    pub fn take(&self, vmm: &crate::PeerIdentity) -> Taken {
        let taken = self.taken.lock().remove(&(vmm.pid, vmm.start_time));
        taken.unwrap_or_else(|| crate::take_over(vmm.pid, vmm.start_time))
    }

    /// Lets go of every descriptor that no pager asked for.
    pub fn clear(&self) {
        self.taken.lock().clear();
    }
}
