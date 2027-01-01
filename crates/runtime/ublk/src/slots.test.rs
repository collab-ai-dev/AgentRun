use std::cell::Cell;
use std::io::Write;
use std::os::unix::fs::MetadataExt;

use super::*;

static LOCAL: UblkMetrics = UblkMetrics::new();

/// What the descriptor `fd` is open on.
fn node(fd: &impl AsFd) -> (u64, u64) {
    let file = File::from(fd.as_fd().try_clone_to_owned().unwrap());
    let meta = file.metadata().unwrap();
    (meta.dev(), meta.ino())
}

/// Reserved numbers belong to the process, and tests run beside each other: this one test holds
/// all that is said of them.
#[test]
fn a_block_device_takes_a_reserved_number_and_gives_it_back() {
    let highest = File::open("/dev/null").unwrap().as_raw_fd();
    let below = u32::try_from(highest).unwrap() + 40;
    let slots = Arc::new(BlockSlots::reserve(below, &LOCAL).unwrap());
    let all = slots.free();
    assert!(all > 0, "a number below {below} was free");
    let is_low = |fd: &BlockFile| fd.as_fd().as_raw_fd() < i32::try_from(below).unwrap();

    let mut content = tempfile::tempfile().unwrap();
    content.write_all(b"0123456789").unwrap();
    let opened = OwnedFd::from(content.try_clone().unwrap());
    let held = BlockFile::hold_in(Some(&slots), opened);
    assert!(is_low(&held));
    assert_eq!(node(&held), node(&content));
    let flags = rustix::io::fcntl_getfd(&held).unwrap();
    assert!(flags.contains(rustix::io::FdFlags::CLOEXEC));
    let mut read = [0u8; 4];
    assert!(held.is_settled(), "no device is read through it");
    held.read_exact_at(&mut read, 3).unwrap();
    assert_eq!(&read, b"3456");
    let short = held.read_exact_at(&mut read, 8).unwrap_err();
    assert_eq!(short.kind(), io::ErrorKind::UnexpectedEof);
    assert_eq!(LOCAL.block_slots(), (1, 0));

    // The number names /dev/null again, and no file that is opened now gets it.
    let number = held.as_fd().as_raw_fd();
    drop(held);
    assert_eq!(slots.free(), all);
    assert_eq!(LOCAL.block_slots(), (0, 0));
    let null = node(&slots.null);
    let free = slots.free.lock();
    let given = free.iter().find(|slot| slot.as_raw_fd() == number).unwrap();
    assert_eq!(node(given), null);
    drop(free);

    // With none free a file stays where it was opened.
    let clone = || OwnedFd::from(content.try_clone().unwrap());
    let taken: Vec<BlockFile> = (0..all)
        .map(|_| BlockFile::hold_in(Some(&slots), clone()))
        .collect();
    assert!(taken.iter().all(is_low));
    let last = clone();
    let number = last.as_raw_fd();
    let last = BlockFile::hold_in(Some(&slots), last);
    assert_eq!(last.as_fd().as_raw_fd(), number);
    assert_eq!(LOCAL.block_slots(), (i64::try_from(all).unwrap(), 1));
    drop((last, taken));
    assert_eq!(slots.free(), all);
}

#[test]
fn a_close_waits_for_what_is_in_flight_and_not_for_ever() {
    let looks = Cell::new(0);
    let in_flight = || {
        looks.set(looks.get() + 1);
        3u64.saturating_sub(looks.get())
    };
    settle(in_flight, SETTLE_WAIT, Duration::ZERO);
    assert_eq!(looks.get(), 3);
    let begun = Instant::now();
    settle(|| 1, Duration::from_millis(20), Duration::from_millis(1));
    let took = begun.elapsed();
    assert!(took >= Duration::from_millis(20) && took < SETTLE_WAIT);
}
