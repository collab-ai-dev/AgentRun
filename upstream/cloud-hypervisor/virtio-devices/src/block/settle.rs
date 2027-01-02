// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! Drives whose workers take no new request while the active ones end.
//!
//! A pause of the VM stops the vCPUs first and then waits for the active
//! requests of each drive. Drives that settled before it have none, so a
//! request that hangs in the host's disk holds no stopped guest. New requests
//! wait in the available ring meanwhile: what a guest was told of is on its
//! drive, and what comes after that is on none.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::anyhow;
use log::error;
use vm_migration::Pausable;

use super::Block;

impl Block {
    /// Has the workers take no new request. The drive's resume lets them take
    /// requests again, and wakes them for those that came meanwhile.
    pub(super) fn take_no_request(&self) {
        self.draining_active_requests.store(true, Ordering::SeqCst);
    }

    /// Waits for the active requests, for `settle` from `started`.
    pub(super) fn await_active(&self, started: Instant, settle: Duration) -> anyhow::Result<()> {
        while self.active_request_count.load(Ordering::SeqCst) > 0 {
            if started.elapsed() >= settle {
                return Err(anyhow!(
                    "the drive {} still has requests after {settle:?}",
                    self.id
                ));
            }
            thread::yield_now();
        }
        Ok(())
    }
}

/// Has the workers of `drives` take no new request, and waits for the active
/// ones of all, for `settle` together. Where one is left the drives serve their
/// guest again. Otherwise they stay as they are until they pause, or until
/// [`serve_again`].
pub fn settle_drives(drives: &[Arc<Mutex<Block>>], settle: Duration) -> anyhow::Result<()> {
    let poisoned = || anyhow!("a drive is poisoned");
    let started = Instant::now();
    let settled = (|| {
        for drive in drives {
            drive.lock().map_err(|_| poisoned())?.take_no_request();
        }
        for drive in drives {
            let drive = drive.lock().map_err(|_| poisoned())?;
            drive.await_active(started, settle)?;
        }
        Ok(())
    })();
    if settled.is_err() {
        serve_again(drives);
    }
    settled
}

/// Has the workers of `drives` take requests again, those first that came
/// meanwhile.
pub fn serve_again(drives: &[Arc<Mutex<Block>>]) {
    for drive in drives {
        match drive.lock() {
            Ok(mut drive) => {
                if let Err(e) = Pausable::resume(&mut *drive) {
                    error!("Error resuming the drive {}: {e:?}", drive.id);
                }
            }
            Err(_) => error!("A drive is poisoned: it stays as it is"),
        }
    }
}

#[cfg(test)]
mod tests {
    use vmm_sys_util::tempdir::TempDir;

    use super::super::local_cow::tests::make_block;
    use super::*;

    fn draining(drive: &Mutex<Block>) -> bool {
        let drive = drive.lock().unwrap();
        drive.draining_active_requests.load(Ordering::SeqCst)
    }

    #[test]
    fn drives_settle_together_or_serve_their_guest_again() {
        let dir = TempDir::new_with_prefix("/dev/shm/ch-settle").unwrap();
        let drive = |name| {
            let dir = dir.as_path().join(name);
            std::fs::create_dir(&dir).unwrap();
            Arc::new(Mutex::new(make_block(&dir)))
        };
        let drives = [drive("root"), drive("data")];
        let active = Arc::clone(&drives[1].lock().unwrap().active_request_count);

        // A request that hangs in the second: both serve their guest again once
        // the bound is over, and neither was paused.
        active.store(1, Ordering::SeqCst);
        let bound = Duration::from_millis(50);
        let started = Instant::now();
        let refused = settle_drives(&drives, bound).unwrap_err();
        let waited = started.elapsed();
        assert!(
            waited >= bound && waited < Duration::from_secs(20),
            "{waited:?}"
        );
        assert!(refused.to_string().contains("still has requests"));
        for drive in &drives {
            assert!(!draining(drive));
            assert!(!drive.lock().unwrap().common.paused.load(Ordering::SeqCst));
        }

        // It ends meanwhile: both are settled, and take nothing until they paused.
        let ends = Arc::clone(&active);
        let late = thread::spawn(move || {
            thread::sleep(Duration::from_millis(20));
            ends.store(0, Ordering::SeqCst);
        });
        settle_drives(&drives, Duration::from_secs(20)).unwrap();
        late.join().unwrap();
        for drive in &drives {
            assert!(draining(drive));
            let mut drive = drive.lock().unwrap();
            Pausable::pause(&mut *drive).unwrap();
            assert!(drive.common.paused.load(Ordering::SeqCst));
        }

        // Without a pause they are told to go on.
        serve_again(&drives);
        settle_drives(&drives, Duration::ZERO).unwrap();
        serve_again(&drives);
        for drive in &drives {
            assert!(!draining(drive));
            assert!(!drive.lock().unwrap().common.paused.load(Ordering::SeqCst));
        }
    }
}
