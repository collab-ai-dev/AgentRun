use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use agentrun_error::BoxError;
use parking_lot::Mutex;

use super::*;
use crate::driver::{DevicePlane, PlaneDevice};

/// A block device's read-ahead in memory: when, on the paused clock, each set landed, and the
/// opens it keeps.
#[derive(Debug)]
struct Device {
    started: tokio::time::Instant,
    sets: Mutex<Vec<Duration>>,
    /// Whether an open is refused.
    refuse_hold: bool,
    /// The first `.0` sets land, the next `.1` are refused.
    refuse: Mutex<(usize, usize)>,
    opens: AtomicUsize,
}

impl Device {
    fn new() -> Arc<Self> {
        Device::refusing(false, 0, 0)
    }

    /// One that refuses its open, or `refused` sets once `landed` landed.
    fn refusing(hold: bool, landed: usize, refused: usize) -> Arc<Self> {
        Arc::new(Device {
            started: tokio::time::Instant::now(),
            sets: Mutex::new(Vec::new()),
            refuse_hold: hold,
            refuse: Mutex::new((landed, refused)),
            opens: AtomicUsize::new(0),
        })
    }

    fn set_now(&self) {
        self.sets.lock().push(self.started.elapsed());
    }

    fn sets(&self) -> Vec<Duration> {
        self.sets.lock().clone()
    }
}

fn refused() -> BoxError {
    BoxError::new(crate::error::RemoteError::refused(
        "BLKRASET refused",
        false,
    ))
}

/// The open a [`Device`] keeps.
#[derive(Debug)]
struct Open(Arc<Device>);

impl KeptReadAhead for Open {
    fn set(&self) -> Result<(), BoxError> {
        let mut refuse = self.0.refuse.lock();
        match &mut *refuse {
            (0, 0) => {}
            (0, left) => {
                *left -= 1;
                return Err(refused());
            }
            (landing, _) => *landing -= 1,
        }
        self.0.set_now();
        Ok(())
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        self.0.opens.fetch_sub(1, Ordering::SeqCst);
    }
}

impl ReadAheadSetter for Arc<Device> {
    fn hold(&self, _dev_id: u32, _sectors: u64) -> Result<Arc<dyn KeptReadAhead>, BoxError> {
        if self.refuse_hold {
            return Err(refused());
        }
        self.opens.fetch_add(1, Ordering::SeqCst);
        Ok(Arc::new(Open(Arc::clone(self))))
    }
}

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// Lets the paused clock run `for`, the runtime idle meanwhile.
async fn run_for(span: Duration) {
    tokio::time::sleep(span).await;
}

#[tokio::test(start_paused = true)]
async fn a_device_started_for_its_restore_is_set_now_and_again_at_25_100_400_and_1600_ms() {
    let device = Device::new();
    let given = give_with(
        &device,
        7,
        256,
        &agentrun_ublk::READ_AHEAD_AGAIN,
        &Handle::current(),
    )
    .unwrap();
    assert_eq!(device.sets(), vec![ms(0)], "set as it is presented");
    run_for(ms(5000)).await;
    assert_eq!(
        device.sets(),
        vec![ms(0), ms(25), ms(100), ms(400), ms(1600)]
    );
    assert_eq!(device.opens.load(Ordering::SeqCst), 1, "one open, kept");
    drop(given);
    assert_eq!(
        device.opens.load(Ordering::SeqCst),
        0,
        "closed with the device"
    );
}

#[tokio::test(start_paused = true)]
async fn a_device_given_no_repeat_is_set_once() {
    let device = Device::new();
    let given = give_with(&device, 7, 256, &[], &Handle::current()).unwrap();
    assert!(given.again.is_none(), "no task runs");
    run_for(ms(5000)).await;
    assert_eq!(device.sets(), vec![ms(0)]);
}

#[tokio::test(start_paused = true)]
async fn a_device_that_stops_is_set_no_more_and_its_open_closes() {
    let device = Device::new();
    let given = give_with(
        &device,
        7,
        256,
        &agentrun_ublk::READ_AHEAD_AGAIN,
        &Handle::current(),
    )
    .unwrap();
    run_for(ms(50)).await;
    assert_eq!(device.sets(), vec![ms(0), ms(25)]);
    drop(given);
    assert_eq!(device.opens.load(Ordering::SeqCst), 0);
    run_for(ms(5000)).await;
    assert_eq!(
        device.sets(),
        vec![ms(0), ms(25)],
        "nothing set after the stop"
    );
}

#[tokio::test(start_paused = true)]
async fn a_repeat_the_device_refuses_is_tried_again_at_the_next_time() {
    let device = Device::refusing(false, 1, 2);
    let _given = give_with(
        &device,
        7,
        256,
        &agentrun_ublk::READ_AHEAD_AGAIN,
        &Handle::current(),
    )
    .unwrap();
    run_for(ms(5000)).await;
    // The repeats at 25 ms and 100 ms were refused; the others landed.
    assert_eq!(device.sets(), vec![ms(0), ms(400), ms(1600)]);
}

#[tokio::test(start_paused = true)]
async fn a_device_that_refuses_its_read_ahead_stays_open_until_it_stops() {
    let device = Device::refusing(false, 0, usize::MAX);
    let again = &agentrun_ublk::READ_AHEAD_AGAIN;
    let given = give_with(&device, 7, 256, again, &Handle::current()).unwrap();
    run_for(ms(5000)).await;
    assert!(device.sets().is_empty());
    assert_eq!(
        device.opens.load(Ordering::SeqCst),
        1,
        "what was read ahead stays"
    );
    drop(given);
    assert_eq!(device.opens.load(Ordering::SeqCst), 0);
}

#[tokio::test(start_paused = true)]
async fn a_device_that_does_not_open_is_not_held() {
    let device = Device::refusing(true, 0, 0);
    assert!(
        give_with(
            &device,
            7,
            256,
            &agentrun_ublk::READ_AHEAD_AGAIN,
            &Handle::current()
        )
        .is_none()
    );
    run_for(ms(5000)).await;
    assert!(device.sets().is_empty());
    assert_eq!(device.opens.load(Ordering::SeqCst), 0);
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
        fn failure(&self) -> Option<String> {
            None
        }
        fn open_block(&self) -> crate::error::Result<agentrun_ublk::BlockFile> {
            Err(crate::error::RemoteError::refused("no block device", false))
        }
        fn take_down(&self) -> crate::error::Result<()> {
            Ok(())
        }
        fn leave(&self) {}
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
fn planes_are_object_safe(plane: &dyn DevicePlane) {
    plane.reopened();
}
