use std::io::IoSliceMut;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::UnixListener;

use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags};

use super::*;

/// What a console socket's reader gets: the data and the descriptors.
pub(crate) fn receive(listener: &UnixListener) -> (Vec<u8>, Vec<OwnedFd>) {
    let (stream, _) = listener.accept().unwrap();
    let mut buf = [0u8; 64];
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(4))];
    let mut control = RecvAncillaryBuffer::new(&mut space);
    let got = rustix::net::recvmsg(
        &stream,
        &mut [IoSliceMut::new(&mut buf)],
        &mut control,
        RecvFlags::empty(),
    )
    .unwrap();
    let mut fds = Vec::new();
    for m in control.drain() {
        if let RecvAncillaryMessage::ScmRights(r) = m {
            fds.extend(r);
        }
    }
    (buf[..got.bytes].to_vec(), fds)
}

#[test]
fn the_master_rides_with_dev_ptmx() {
    let dir = tempfile::Builder::new().prefix("c").tempdir().unwrap();
    let path = dir.path().join("console.sock");
    let listener = UnixListener::bind(&path).unwrap();
    let (a, _b) = std::os::unix::net::UnixStream::pair().unwrap();
    send_master(&path, a.as_fd()).unwrap();
    let (data, fds) = receive(&listener);
    assert_eq!(data, b"/dev/ptmx");
    assert_eq!(fds.len(), 1);
}

#[test]
fn a_missing_socket_is_an_io_error() {
    let dir = tempfile::Builder::new().prefix("c").tempdir().unwrap();
    let (a, _b) = std::os::unix::net::UnixStream::pair().unwrap();
    let err = send_master(&dir.path().join("none.sock"), a.as_fd()).unwrap_err();
    assert!(err.to_string().starts_with("connect "), "{err}");
}
