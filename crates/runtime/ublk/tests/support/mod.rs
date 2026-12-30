//! What the tests over the kernel's driver share: the driver with one ring thread and two pool
//! threads, so that a wait on the ring thread or a queue that is starved shows as a hang, and a
//! disk with places where a request waits, panics or never ends.

// Each test binary uses a part of it.
#![allow(dead_code)]

use std::fs::{File, OpenOptions};
use std::io;
use std::os::unix::fs::{FileExt, OpenOptionsExt};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_error::BoxError;
use agentrun_ublk::{
    BackendSlot, BlockBacking, ControlCommands, ControlThread, Detached, DeviceCapabilities,
    DeviceMark, DeviceShape, DeviceTurns, DiskShape, Handed, QueueThread, ReadPool, RingThreads,
    ServedDevice, SystemClock, TeardownReport, add_device, delete_device,
};
use agentrun_ublk_sys::abi::{
    UBLK_F_UPDATE_SIZE, UBLK_F_USER_COPY, UBLK_F_USER_RECOVERY, UBLK_F_USER_RECOVERY_REISSUE,
    UblkDeviceInfo,
};
use parking_lot::{Condvar, Mutex};

pub const BLOCK: usize = 4096;
pub const SIZE: u64 = 64 << 20;
/// Reads from here on wait and hold no thread, until they are let go.
pub const WAITS: u64 = 32 << 20;
/// Reads from here on hold the thread that serves them, until they are let go.
pub const BLOCKS: u64 = 40 << 20;
/// Reads from here on panic.
pub const PANICS: u64 = 48 << 20;
/// From here on the disk is as any other place again.
pub const AFTER: u64 = 56 << 20;

/// The driver, as a process uses it.
pub struct Host {
    pub control: ControlThread,
    pub caps: DeviceCapabilities,
    pub rings: RingThreads,
    pub turns: Arc<DeviceTurns>,
    added: Mutex<Vec<u32>>,
}

impl Drop for Host {
    /// A test that failed leaves no device: each is deleted beside the test, for a request that
    /// is never answered may hold its stop up.
    fn drop(&mut self) {
        let added = std::mem::take(&mut *self.added.lock());
        if !std::thread::panicking() || added.is_empty() {
            return;
        }
        let deleting = std::thread::spawn(move || {
            let Ok(control) = ControlThread::spawn(None) else {
                return;
            };
            for dev_id in added {
                let _ = control.stop(dev_id);
                let _ = delete_device(&control, dev_id);
            }
        });
        within(Duration::from_secs(5), || deleting.is_finished());
    }
}

impl Host {
    /// None where the driver is missing or cannot be commanded, which it prints. A device of it
    /// goes with this process, however that ends.
    pub fn open() -> Option<Host> {
        Host::with(false)
    }

    /// A host whose devices outlive their server, where the driver can keep one.
    pub fn recovering() -> Option<Host> {
        let host = Host::with(true)?;
        if !host.caps.worker_recovery {
            eprintln!("skipped: the ublk driver recovers no device");
            return None;
        }
        Some(host)
    }

    fn with(recovery: bool) -> Option<Host> {
        let mut options = OpenOptions::new();
        if (options.read(true).write(true))
            .open("/dev/ublk-control")
            .is_err()
        {
            eprintln!(
                "skipped: /dev/ublk-control does not open (the ublk driver and root are needed)"
            );
            return None;
        }
        let control = ControlThread::spawn(None).unwrap();
        let features = control.features().unwrap();
        if features & UBLK_F_USER_COPY == 0 {
            eprintln!("skipped: the ublk driver offers no user copy");
            return None;
        }
        let recovers = UBLK_F_USER_RECOVERY | UBLK_F_USER_RECOVERY_REISSUE;
        let pool = ReadPool::start(2).unwrap();
        let rings = RingThreads::start(1, move |n| {
            QueueThread::spawn(format!("ublk-ring-{n}"), Arc::clone(&pool))
        });
        Some(Host {
            control,
            caps: DeviceCapabilities {
                features,
                worker_recovery: recovery && features & recovers == recovers,
                user_copy: true,
                update_size: features & UBLK_F_UPDATE_SIZE != 0,
                cachestat: false,
            },
            rings: rings.unwrap(),
            turns: DeviceTurns::new(),
            added: Mutex::new(Vec::new()),
        })
    }

    /// Adds a device of `disk` with `mark`.
    pub fn add(&self, disk: DiskShape, mark: DeviceMark) -> UblkDeviceInfo {
        let info = add_device(&self.control, disk.device, self.caps.add_flags(), mark).unwrap();
        self.added.lock().push(info.dev_id);
        info
    }

    /// Adds and starts a device of `disk` over `backing`.
    pub fn start(&self, disk: DiskShape, backing: impl BlockBacking + 'static) -> ServedDevice {
        let info = self.add(disk, DeviceMark::mint().unwrap());
        let backend = Arc::new(BackendSlot::bound(Box::new(backing)));
        let (control, turns, rings) = (&self.control, &self.turns, &self.rings);
        ServedDevice::bring_up(
            control,
            &SystemClock,
            turns,
            rings,
            &self.caps,
            info,
            disk,
            backend,
        )
        .unwrap()
        .0
    }

    /// Takes `device` down, after which it is gone.
    pub fn stop(&self, device: ServedDevice) -> TeardownReport {
        let dev_id = device.dev_id();
        let report = device
            .take_down(&self.control, &SystemClock, &self.turns, || ())
            .unwrap();
        assert!(
            self.control.info(dev_id).is_err(),
            "device {dev_id} is deleted"
        );
        self.added.lock().retain(|added| *added != dev_id);
        report
    }
}

/// A disk of `SIZE` bytes with `queues` queues.
pub fn disk(queues: u16, read_only: bool) -> DiskShape {
    DiskShape {
        device: DeviceShape {
            queues,
            queue_depth: 16,
            max_io_bytes: 128 << 10,
        },
        size: SIZE,
        block_size: BLOCK as u32,
        read_only,
        discard: false,
    }
}

/// What the disk holds at `offset` before anything is written.
pub fn pattern(offset: u64, len: usize) -> Vec<u8> {
    (offset..offset + len as u64)
        .map(|at| (at % 251) as u8 ^ (at >> 12) as u8)
        .collect()
}

#[derive(Default)]
struct State {
    /// No read waits any more.
    open: bool,
    /// Reads wait wherever they are.
    everywhere: bool,
    waiting: Vec<(u64, usize, Detached)>,
    holding: usize,
}

/// A read-only disk with the places above.
#[derive(Clone, Default)]
pub struct Board(Arc<(Mutex<State>, Condvar)>);

impl Board {
    /// A disk without these places.
    pub fn open() -> Self {
        let board = Board::default();
        board.let_go();
        board
    }

    /// A disk on which every read waits.
    pub fn closed() -> Self {
        let board = Board::default();
        board.0.0.lock().everywhere = true;
        board
    }

    /// The reads that wait.
    pub fn waiting(&self) -> usize {
        self.0.0.lock().waiting.len()
    }

    /// The reads that hold a thread.
    pub fn holding(&self) -> usize {
        self.0.0.lock().holding
    }

    /// Lets every read go, those to come too.
    pub fn let_go(&self) {
        let waiting = {
            let mut state = self.0.0.lock();
            state.open = true;
            state.everywhere = false;
            std::mem::take(&mut state.waiting)
        };
        self.0.1.notify_all();
        for (offset, length, done) in waiting {
            let mut buf = done.buffer(length);
            buf.copy_from_slice(&pattern(offset, length));
            done.finish(buf, Ok(()));
        }
    }

    /// Holds the thread of a read at `offset` where the place says so.
    fn hold(&self, offset: u64) {
        let mut state = self.0.0.lock();
        if state.open || !(BLOCKS..PANICS).contains(&offset) {
            return;
        }
        state.holding += 1;
        while !state.open {
            self.0.1.wait(&mut state);
        }
        state.holding -= 1;
    }
}

impl BlockBacking for Board {
    fn size(&self) -> u64 {
        SIZE
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), BoxError> {
        self.hold(offset);
        let panics = (PANICS..AFTER).contains(&offset) && !self.0.0.lock().open;
        assert!(!panics, "a read that a test wants to panic");
        buf.copy_from_slice(&pattern(offset, buf.len()));
        Ok(())
    }

    fn read_detached(&self, offset: u64, length: usize, done: Detached) -> Handed {
        let mut state = self.0.0.lock();
        let waits = state.everywhere || !state.open && (WAITS..BLOCKS).contains(&offset);
        if !waits {
            return Handed::NotStarted(done);
        }
        state.waiting.push((offset, length, done));
        Handed::Started
    }
}

/// A disk in a file, which outlives the process that serves it.
pub struct FileDisk(pub File);

impl BlockBacking for FileDisk {
    fn size(&self) -> u64 {
        SIZE
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), BoxError> {
        self.0.read_exact_at(buf, offset).unwrap();
        Ok(())
    }

    fn write_at(&self, offset: u64, data: &[u8]) -> Result<(), BoxError> {
        self.0.write_all_at(data, offset).unwrap();
        Ok(())
    }
}

/// `path`, open past the page cache: for a process that serves no device of its own.
pub fn direct(path: &str, write: bool) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(write)
        .custom_flags(rustix::fs::OFlags::DIRECT.bits() as i32)
        .open(path)
}

/// A buffer of `len` bytes at a block's alignment: the whole of it, and where the part begins.
fn aligned(len: usize) -> (Vec<u8>, usize) {
    let buf = vec![0; len + BLOCK];
    let from = buf.as_ptr().align_offset(BLOCK);
    (buf, from)
}

/// Reads `len` bytes at `offset` of a file that [`direct`] opened.
pub fn read(file: &File, offset: u64, len: usize) -> io::Result<Vec<u8>> {
    let (mut buf, from) = aligned(len);
    file.read_exact_at(&mut buf[from..from + len], offset)?;
    Ok(buf[from..from + len].to_vec())
}

/// Writes `data` at `offset` of a file that [`direct`] opened.
pub fn write(file: &File, offset: u64, data: &[u8]) -> io::Result<()> {
    let (mut buf, from) = aligned(data.len());
    buf[from..from + data.len()].copy_from_slice(data);
    file.write_all_at(&buf[from..from + data.len()], offset)
}

/// Another process that reads a device past the page cache.
///
/// The process that serves a device never does so itself. A thread that waits in direct I/O
/// cannot be killed. It would keep the files of its killed process open, the device's ring among
/// them, and as long as that is open the kernel gives up no request: neither the process nor the
/// device would end before the host does.
pub struct Guest(Child);

impl Guest {
    /// Reads `count` parts of `len` bytes from `offset` on, on `processor` where one is given.
    pub fn reads(
        path: &str,
        offset: u64,
        len: usize,
        count: usize,
        processor: Option<usize>,
    ) -> Self {
        let mut command = Command::new(if processor.is_some() { "taskset" } else { "dd" });
        if let Some(processor) = processor {
            command.args(["-c", &processor.to_string(), "dd"]);
        }
        command
            .args(["iflag=direct,fullblock,skip_bytes", "status=none"])
            .arg(format!("if={path}"))
            .arg(format!("bs={len}"))
            .arg(format!("count={count}"))
            .arg(format!("skip={offset}"));
        Guest::spawn(command)
    }

    /// Has the device open, and reads its first block once it is told to.
    pub fn holds(path: &str) -> Self {
        let script =
            r#"exec 3<"$0"; read go; exec dd iflag=direct status=none bs=4096 count=1 <&3"#;
        let mut command = Command::new("sh");
        command.args(["-c", script, path]);
        let guest = Guest::spawn(command);
        let held = format!("/proc/{}/fd/3", guest.0.id());
        let opened = || std::fs::read_link(&held).is_ok_and(|on| on == Path::new(path));
        assert!(within(Duration::from_secs(5), opened), "the guest opens");
        guest
    }

    fn spawn(mut command: Command) -> Self {
        command
            .env("LC_ALL", "C")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        Guest(command.spawn().unwrap())
    }

    /// Whether it still runs.
    pub fn waits(&mut self) -> bool {
        self.0.try_wait().unwrap().is_none()
    }

    /// Tells it to go on, and answers what it read once it ended; its complaint where it failed.
    pub fn bytes(mut self) -> Result<Vec<u8>, String> {
        drop(self.0.stdin.take());
        let output = self.0.wait_with_output().unwrap();
        if output.status.success() {
            return Ok(output.stdout);
        }
        Err(String::from_utf8_lossy(&output.stderr).into_owned())
    }
}

/// Waits until `done` answers true, at most `most`; answers whether it did.
pub fn within(most: Duration, mut done: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + most;
    while !done() {
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    true
}
