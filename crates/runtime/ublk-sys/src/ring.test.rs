use std::io::Write;
use std::os::fd::OwnedFd;
use std::sync::Arc;

use super::*;
use crate::abi::{UBLK_U_CMD_ADD_DEV, UBLK_U_IO_FETCH_REQ};

fn ring() -> Option<IoRing> {
    // A sandbox may refuse io_uring; the ring's checks are then not reachable.
    IoRing::new(8, 16).ok()
}

#[test]
fn an_io_ring_refuses_other_commands_and_buffers() {
    let Some(mut ring) = ring() else { return };
    let (reader, _writer) = std::io::pipe().unwrap();
    let fd = Arc::new(OwnedFd::from(reader));
    let cmd = UblkIoCommand::default();
    let other = ring.push_command(&fd, UBLK_U_CMD_ADD_DEV, &cmd, 1);
    assert_eq!(other.unwrap_err().kind(), io::ErrorKind::InvalidInput);
    let with_buffer = UblkIoCommand { addr: 4096, ..cmd };
    let refused = ring.push_command(&fd, UBLK_U_IO_FETCH_REQ, &with_buffer, 1);
    assert_eq!(refused.unwrap_err().kind(), io::ErrorKind::InvalidInput);
    assert_eq!(ring.room(), 8);
}

#[test]
fn a_ring_given_up_holds_no_file_and_is_entered_no_more() {
    let Some(mut ring) = ring() else { return };
    let (reader, _writer) = std::io::pipe().unwrap();
    let fd = Arc::new(OwnedFd::from(reader));
    ring.push_poll(&fd, 42).unwrap();
    assert_eq!(Arc::strong_count(&fd), 2);
    ring.forget_queued();
    assert_eq!(Arc::strong_count(&fd), 1);
    let entered = ring.submit_and_wait(0);
    assert_eq!(entered.unwrap_err().kind(), io::ErrorKind::NotConnected);
}

#[test]
fn a_poll_completes_when_its_descriptor_is_readable() {
    let Some(mut ring) = ring() else { return };
    let (reader, mut writer) = std::io::pipe().unwrap();
    let fd = Arc::new(OwnedFd::from(reader));
    ring.push_poll(&fd, 42).unwrap();
    ring.submit_and_wait(0).unwrap();
    writer.write_all(b"x").unwrap();
    ring.submit_and_wait(1).unwrap();
    let mut out = Vec::new();
    ring.reap(&mut out);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].user_data, 42);
    assert!(out[0].result > 0);
}
