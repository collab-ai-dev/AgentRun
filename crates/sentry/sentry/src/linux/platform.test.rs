use std::os::fd::AsRawFd;

use super::*;

fn nonblocking(fd: i32) -> bool {
    sys::fcntl(fd, libc::F_GETFL, 0).unwrap() & libc::O_NONBLOCK as u64 != 0
}

#[test]
fn a_device_stays_blocking_unless_a_terminals_pump_takes_it() {
    let device = std::fs::File::options()
        .read(true)
        .write(true)
        .open("/dev/null")
        .unwrap();
    let fd = device.as_raw_fd();
    let (status, kind) = describe(fd, false);
    assert_eq!(kind, AttachedKind::File);
    assert_eq!(status & libc::O_ACCMODE as u32, libc::O_RDWR as u32);
    assert!(!nonblocking(fd));
    let (_, kind) = describe(fd, true);
    assert_eq!(kind, AttachedKind::File);
    assert!(nonblocking(fd));
}

#[test]
fn a_character_device_names_its_device_and_a_terminal_its_window() {
    let null = std::fs::File::open("/dev/null").unwrap();
    let expected = sys::fstat(null.as_raw_fd()).unwrap().st_rdev;
    assert_eq!(device_of(null.as_raw_fd()), Some(expected));
    assert_eq!(window_of(null.as_raw_fd()), None);
    let (read, _write) = std::io::pipe().unwrap();
    assert_eq!(device_of(read.as_raw_fd()), None);
    // A new terminal's window is 0 by 0, on either side.
    let master = std::fs::File::options()
        .read(true)
        .write(true)
        .open("/dev/ptmx")
        .unwrap();
    assert_eq!(window_of(master.as_raw_fd()), Some((0, 0)));
}

#[test]
fn a_pipe_is_made_non_blocking() {
    let (read, _write) = std::io::pipe().unwrap();
    let fd = read.as_raw_fd();
    assert!(!nonblocking(fd));
    assert_eq!(describe(fd, false).1, AttachedKind::Pipe);
    assert!(nonblocking(fd));
}
