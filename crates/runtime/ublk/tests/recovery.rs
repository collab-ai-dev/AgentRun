//! A device outlives the process that serves it: each test runs a copy of this binary as the
//! server, kills it, and has a second copy take the device over. The test itself is the guest.
//!
//! Linux only: the driver is the kernel's. The tests need it with its recovery, and root, and
//! pass without them, saying so.

#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::thread;
use std::time::{Duration, Instant};

use agentrun_ublk::{
    BackendSlot, BlockBacking, BlockFile, ControlCommands, DeviceMark, DiskShape, KernelNodes,
    MarkFile, MarkState, ObservedDevice, ServedDevice, SweepVerdict, SystemClock, delete_device,
    disk_identity, in_flight, probe_mark, reserve_block_slots, sweep_verdict,
};

use support::{
    BLOCK, Board, FileDisk, Host, SIZE, WAITS, direct, disk, pattern, read, within, write,
};

/// Set in a server: the directory that it shares with the test.
const SERVER: &str = "AGENTRUN_UBLK_TEST_SERVER";
/// Set in the server that takes a device over: the device.
const TAKES: &str = "AGENTRUN_UBLK_TEST_TAKES";
/// The bound of a state that the kernel reaches by itself.
const SOON: Duration = Duration::from_secs(10);
/// The bound of a process's end.
const END: Duration = Duration::from_secs(20);
/// The bound of a server's next word: a start, a take-over or a stop of its device.
const HEARD: Duration = Duration::from_secs(60);

/// What a copy of this binary is run for.
enum Role {
    /// The first server, and the directory that it shares with the test.
    First(PathBuf),
    /// The server that takes this device over.
    Next(PathBuf, u32),
}

/// None in the test itself.
fn role() -> Option<Role> {
    let dir = PathBuf::from(std::env::var_os(SERVER)?);
    Some(match std::env::var(TAKES) {
        Ok(device) => Role::Next(dir, device.parse().unwrap()),
        Err(_) => Role::First(dir),
    })
}

/// A server says `word` to the test.
fn say(word: impl std::fmt::Display) {
    // The test harness left its line open.
    println!("\nserver: {word}");
}

/// The first server: serves a device of `disk` over `backing` until it is killed.
fn serve(disk: DiskShape, backing: impl BlockBacking + 'static) -> ! {
    let host = Host::recovering().unwrap();
    let device = host.start(disk, backing);
    say(device.dev_id());
    sleep_on()
}

/// A server waits to be killed.
fn sleep_on() -> ! {
    loop {
        thread::sleep(Duration::from_secs(60));
    }
}

/// The second server: takes device `dev_id` of one that was killed over, with `backing`, and
/// serves it until the test asks for its stop.
fn take_over(dev_id: u32, disk: DiskShape, backing: impl BlockBacking + 'static) {
    let host = Host::recovering().unwrap();
    let begun = Instant::now();
    let info = host.control.info(dev_id).unwrap();
    let backend = Arc::new(BackendSlot::bound(Box::new(backing)));
    let (control, rings) = (&host.control, &host.rings);
    let (device, report) = ServedDevice::recover(
        control,
        &SystemClock,
        rings,
        &host.caps,
        info,
        disk,
        backend,
        || Ok(()),
    )
    .unwrap();
    eprintln!("device {dev_id} in {:?}: {report:?}", begun.elapsed());
    say(dev_id);
    std::io::stdin().read_line(&mut String::new()).unwrap();
    host.stop(device);
    say("stopped");
}

/// A copy of this binary that runs one test as a server.
struct Server {
    child: Child,
    /// What the server says, until its output ends.
    words: Receiver<String>,
    devices: Vec<u32>,
}

impl Server {
    /// The first server of `test`.
    fn start(test: &str, dir: &Path) -> Self {
        Server::run(test, dir, None)
    }

    /// The server that takes `device` over, once it has it.
    fn next(test: &str, dir: &Path, device: u32) -> Self {
        let mut server = Server::run(test, dir, Some(device));
        assert_eq!(server.device(), device);
        server
    }

    fn run(test: &str, dir: &Path, takes: Option<u32>) -> Self {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args(["--exact", test, "--nocapture", "--test-threads=1"])
            .env(SERVER, dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        if let Some(device) = takes {
            command.env(TAKES, device.to_string());
        }
        let mut child = command.spawn().unwrap();
        let lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let (said, words) = channel();
        // A thread of its own: a server that the kernel holds says nothing and does not end.
        thread::spawn(move || {
            for line in lines.map_while(Result::ok) {
                let word = line.trim().strip_prefix("server: ");
                if word.is_some_and(|word| said.send(word.to_owned()).is_err()) {
                    return;
                }
            }
        });
        Server {
            child,
            words,
            devices: Vec::new(),
        }
    }

    /// What the server says next.
    fn hear(&mut self) -> String {
        match self.words.recv_timeout(HEARD) {
            Ok(word) => word,
            Err(RecvTimeoutError::Disconnected) => panic!("the server ended"),
            Err(RecvTimeoutError::Timeout) => {
                panic!("the server says nothing:\n{}", self.stacks())
            }
        }
    }

    /// The device that the server says it has.
    fn device(&mut self) -> u32 {
        let device = self.hear().parse().unwrap();
        self.devices.push(device);
        device
    }

    fn kill(&mut self) {
        self.child.kill().unwrap();
    }

    fn ended(&mut self) -> bool {
        self.child.try_wait().unwrap().is_some()
    }

    /// Has the server take its device down, and end.
    fn stop(mut self) {
        let mut asks = self.child.stdin.take().unwrap();
        asks.write_all(b"stop\n").unwrap();
        assert_eq!(self.hear(), "stopped");
        assert!(within(END, || self.ended()));
    }

    /// Where the kernel has each thread of the server.
    fn stacks(&self) -> String {
        let tasks = std::fs::read_dir(format!("/proc/{}/task", self.child.id()));
        let tasks = tasks.into_iter().flatten().flatten();
        tasks
            .map(|task| {
                let stack = std::fs::read_to_string(task.path().join("stack"));
                format!("{:?}:\n{}", task.file_name(), stack.unwrap_or_default())
            })
            .collect()
    }
}

impl Drop for Server {
    /// A test that failed leaves neither the server nor a device, unless the kernel does not let
    /// the device go: the test ends all the same, and says so.
    fn drop(&mut self) {
        if !thread::panicking() {
            return;
        }
        let _ = self.child.kill();
        let devices = std::mem::take(&mut self.devices);
        let named = format!("{devices:?}");
        let removal = thread::spawn(move || {
            let Ok(control) = agentrun_ublk::ControlThread::spawn(None) else {
                return;
            };
            for device in devices {
                let _ = control.stop(device);
                let _ = delete_device(&control, device);
            }
        });
        if !within(END, || removal.is_finished()) {
            eprintln!("devices {named} stay: the kernel does not let them go");
        }
    }
}

/// A read of another process waits in the server as it is killed. The process that takes the
/// device over answers it; the disk is still the same one.
#[test]
fn a_read_that_waited_in_a_killed_server_is_answered_by_the_next() {
    const NAME: &str = "a_read_that_waited_in_a_killed_server_is_answered_by_the_next";

    match role() {
        Some(Role::First(_)) => serve(disk(2, true), Board::default()),
        Some(Role::Next(_, dev_id)) => return take_over(dev_id, disk(2, true), Board::open()),
        None => {}
    }
    if Host::recovering().is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut server = Server::start(NAME, dir.path());
    let dev_id = server.device();
    let path = format!("/dev/ublkb{dev_id}");
    let before = disk_identity(&KernelNodes, dev_id).unwrap().unwrap();
    let file = direct(&path, false).unwrap();
    let reader = thread::spawn(move || read(&direct(&path, false).unwrap(), WAITS, BLOCK));
    assert!(within(SOON, || in_flight(dev_id) == 1));

    server.kill();
    assert!(within(END, || server.ended()), "{}", server.stacks());
    assert!(!reader.is_finished(), "nobody answered the read yet");
    let next = Server::next(NAME, dir.path(), dev_id);
    assert!(within(SOON, || reader.is_finished()));
    assert!(reader.join().unwrap().unwrap() == pattern(WAITS, BLOCK));
    // An open of before the kill serves on, and is on the same disk.
    assert!(read(&file, 0, BLOCK).unwrap() == pattern(0, BLOCK));
    let after = disk_identity(&KernelNodes, dev_id).unwrap();
    assert_eq!(after, Some(before));
    drop(file);
    next.stop();
}

/// The server itself reads its own device as it is killed, as the remote process does for a
/// prefault, and nothing else has the device open. Its end waits for that read, but it lets the
/// device go first: another process takes it over, which ends the read and then the server.
#[test]
fn a_server_killed_in_a_read_of_its_own_device_gives_it_up() {
    const NAME: &str = "a_server_killed_in_a_read_of_its_own_device_gives_it_up";

    match role() {
        Some(Role::First(_)) => {
            // Before the first ring and the first device.
            reserve_block_slots(64).unwrap();
            let host = Host::recovering().unwrap();
            let device = host.start(disk(2, true), Board::default());
            let dev_id = device.dev_id();
            // Whoever looks at a new disk of the host is done with it.
            let _ = Command::new("udevadm")
                .args(["settle", "--timeout=5"])
                .status();
            let opened = std::fs::File::open(device.block_path()).unwrap();
            let block = BlockFile::hold(opened).read_through(dev_id);
            thread::spawn(move || {
                let _ = block.read_exact_at(&mut vec![0; 1 << 20], WAITS);
            });
            say(dev_id);
            sleep_on();
        }
        Some(Role::Next(_, dev_id)) => return take_over(dev_id, disk(2, true), Board::open()),
        None => {}
    }
    if Host::recovering().is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut server = Server::start(NAME, dir.path());
    let dev_id = server.device();
    assert!(within(SOON, || in_flight(dev_id) > 0));

    server.kill();
    // It is the case that the test is about: the last close of the block device waits.
    let closes = within(SOON, || server.stacks().contains("blkdev_"));
    assert!(closes, "{}", server.stacks());
    assert!(!server.ended());
    let next = Server::next(NAME, dir.path(), dev_id);
    assert!(within(END, || server.ended()), "{}", server.stacks());
    assert!(within(SOON, || in_flight(dev_id) == 0));
    let file = direct(&format!("/dev/ublkb{dev_id}"), false).unwrap();
    assert!(read(&file, WAITS, BLOCK).unwrap() == pattern(WAITS, BLOCK));
    drop(file);
    next.stop();
}

/// A guest writes on through the death of its server: it sees no error, and what was
/// acknowledged is there, whichever server took it.
#[test]
fn no_write_is_lost_as_a_server_is_killed() {
    const NAME: &str = "no_write_is_lost_as_a_server_is_killed";
    /// The blocks that both writers go round, each its half, until the next server has served them.
    const AREA: u64 = 600;

    fn stored(dir: &Path) -> FileDisk {
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        let file = options.open(dir.join("disk")).unwrap();
        file.set_len(SIZE).unwrap();
        FileDisk(file)
    }
    // Another content for each write of the same block.
    let block = |n: u64| vec![(n % 251) as u8 + 1; BLOCK];

    match role() {
        Some(Role::First(dir)) => serve(disk(2, false), stored(&dir)),
        Some(Role::Next(dir, dev_id)) => {
            return take_over(dev_id, disk(2, false), stored(&dir));
        }
        None => {}
    }
    if Host::recovering().is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut server = Server::start(NAME, dir.path());
    let dev_id = server.device();
    let path = format!("/dev/ublkb{dev_id}");
    let done = Arc::new(AtomicU64::new(0));
    let enough = Arc::new(AtomicBool::new(false));
    let writers: Vec<_> = (0..2u64)
        .map(|writer| {
            let (path, done) = (path.clone(), Arc::clone(&done));
            let enough = Arc::clone(&enough);
            thread::spawn(move || {
                let file = direct(&path, true).unwrap();
                let mut last = BTreeMap::new();
                let mut n = writer;
                while !enough.load(Ordering::Relaxed) {
                    write(&file, n % AREA * BLOCK as u64, &block(n)).unwrap();
                    last.insert(n % AREA, n);
                    done.fetch_add(1, Ordering::Relaxed);
                    n += 2;
                }
                last
            })
        })
        .collect();
    let written = || done.load(Ordering::Relaxed);
    assert!(within(SOON, || written() > AREA / 6));
    server.kill();
    assert!(within(END, || server.ended()), "{}", server.stacks());
    let at_the_kill = written();
    let next = Server::next(NAME, dir.path(), dev_id);
    // They write on until the next server has served them for a while, so the kill is never late.
    let went_on = within(HEARD, || written() > at_the_kill + AREA / 6);
    enough.store(true, Ordering::Relaxed);
    assert!(went_on, "{} writes after {at_the_kill}", written());
    let ended = within(HEARD, || writers.iter().all(|w| w.is_finished()));
    assert!(ended, "a writer waits after {} writes", written());
    let mut last = BTreeMap::new();
    for writer in writers {
        last.extend(writer.join().unwrap());
    }
    eprintln!(
        "{at_the_kill} of {} writes ended before the take-over",
        written()
    );
    let file = direct(&path, false).unwrap();
    for (at, n) in last {
        let found = read(&file, at * BLOCK as u64, BLOCK).unwrap();
        assert!(found == block(n), "write {n}");
    }
    drop(file);
    next.stop();
}

/// Devices that a server added and never started are its own while it lives. After its death
/// whoever takes the lock of its mark deletes them.
#[test]
fn devices_that_a_killed_server_never_started_are_swept() {
    if let Some(Role::First(dir)) = role() {
        let host = Host::recovering().unwrap();
        let mark = MarkFile::create(&dir, None).unwrap();
        say(mark.mark().value());
        for _ in 0..2 {
            say(host.add(disk(1, true), mark.mark()).dev_id);
        }
        sleep_on();
    }
    let Some(host) = Host::recovering() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let mut server = Server::start(
        "devices_that_a_killed_server_never_started_are_swept",
        dir.path(),
    );
    let mark = DeviceMark::new(server.hear().parse().unwrap()).unwrap();
    let devices = [server.device(), server.device()];
    let own = DeviceMark::mint().unwrap();
    let verdict = |dev_id: u32, state: &MarkState| {
        let info = host.control.info(dev_id).unwrap();
        let device = ObservedDevice {
            dev_id,
            state: info.state,
            ublksrv_pid: info.ublksrv_pid,
            mark: info.ublksrv_flags,
        };
        sweep_verdict(&device, own, |theirs| {
            assert_eq!(theirs, mark);
            state.view()
        })
    };
    for device in devices {
        let state = probe_mark(dir.path(), mark).unwrap();
        assert_eq!(verdict(device, &state), SweepVerdict::Held);
    }
    server.kill();
    assert!(within(END, || server.ended()), "{}", server.stacks());
    let state = probe_mark(dir.path(), mark).unwrap();
    for device in devices {
        assert_eq!(verdict(device, &state), SweepVerdict::Delete);
        delete_device(&host.control, device).unwrap();
        assert!(host.control.info(device).is_err());
    }
}
