use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use parking_lot::Mutex;

use super::*;
use crate::driver::{DevicePlane, PlaneDevice};

/// A device that counts the read-ahead it is given and the times it is set again.
#[derive(Debug, Default)]
struct Counting {
    given: Mutex<Vec<u64>>,
    again: AtomicUsize,
}

impl Counting {
    /// Stands in for a plane device's hold: the task sets it again while the hold lives.
    fn hold(
        self: &Arc<Self>,
        sectors: u64,
        again: &'static [Duration],
        runtime: &Handle,
    ) -> Arc<()> {
        self.given.lock().push(sectors);
        let hold = Arc::new(());
        let weak = Arc::downgrade(&hold);
        let counted = Arc::clone(self);
        runtime.spawn(async move {
            let mut before = Duration::ZERO;
            for at in again {
                tokio::time::sleep(at.saturating_sub(before)).await;
                before = *at;
                if weak.upgrade().is_none() {
                    return;
                }
                counted.again.fetch_add(1, Ordering::SeqCst);
            }
        });
        hold
    }
}

/// Waits, on a paused clock that auto-advances while the runtime idles, until `ready`.
async fn until(ready: impl Fn() -> bool) {
    for _ in 0..200 {
        if ready() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("it never happened");
}

#[tokio::test(start_paused = true)]
async fn the_repeat_schedule_sets_it_again_while_the_open_lives() {
    let device = Arc::new(Counting::default());
    let hold = device.hold(256, &agentrun_ublk::READ_AHEAD_AGAIN, &Handle::current());
    assert_eq!(*device.given.lock(), vec![256]);
    // Four repeats, the last 1.6 s after the device was presented.
    until(|| device.again.load(Ordering::SeqCst) == agentrun_ublk::READ_AHEAD_AGAIN.len()).await;
    drop(hold);

    // Once the open is closed, nothing is set again.
    let closed = Arc::new(Counting::default());
    drop(closed.hold(256, &agentrun_ublk::READ_AHEAD_AGAIN, &Handle::current()));
    for _ in 0..50 {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(closed.again.load(Ordering::SeqCst), 0);
}

#[test]
fn a_device_a_plane_does_not_set_keeps_the_hosts_read_ahead() {
    /// A plane device of no block device.
    #[derive(Debug)]
    struct Bare;
    impl PlaneDevice for Bare {
        fn dev_id(&self) -> u32 {
            7
        }
        fn block_path(&self) -> std::path::PathBuf {
            std::path::PathBuf::new()
        }
        fn failed(&self) -> bool {
            false
        }
        fn in_flight(&self) -> u64 {
            0
        }
        fn open_block(&self) -> crate::error::Result<std::os::fd::OwnedFd> {
            Err(crate::error::RemoteError::refused("no block device", false))
        }
        fn take_down(self: Box<Self>) -> crate::error::Result<()> {
            Ok(())
        }
        fn leave(self: Box<Self>) {}
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    assert!(!Bare.give_read_ahead(256, &[], runtime.handle()));
    // A plane is not asked twice: the device serves with the host's read-ahead.
    assert!(!Bare.give_read_ahead(256, &agentrun_ublk::READ_AHEAD_AGAIN, runtime.handle()));
}

#[allow(dead_code)]
fn planes_are_object_safe(plane: &dyn DevicePlane) -> u64 {
    plane.mark()
}
