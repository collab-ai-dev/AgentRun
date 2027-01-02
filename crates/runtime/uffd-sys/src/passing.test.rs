use std::io::Write;
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;

use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags};

use super::*;

#[test]
fn a_message_brings_its_descriptors() {
    let (a, b) = UnixStream::pair().unwrap();
    let file = tempfile::tempfile().unwrap();
    let fds = [file.as_fd()];
    let mut space = [MaybeUninit::<u8>::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut control = SendAncillaryBuffer::new(&mut space);
    assert!(control.push(SendAncillaryMessage::ScmRights(&fds)));
    let body = br#"[{"base_host_virt_addr":4096,"size":4096,"offset":0}]"#;
    rustix::net::sendmsg(
        &a,
        &[std::io::IoSlice::new(body)],
        &mut control,
        SendFlags::empty(),
    )
    .unwrap();
    let mut buf = vec![0u8; 65_536];
    let got = receive(&b, &mut buf).unwrap();
    assert_eq!(&buf[..got.bytes], body);
    assert_eq!(got.descriptors.len(), 1);
    assert!(!got.truncated);
    let flags = rustix::io::fcntl_getfd(&got.descriptors[0]).unwrap();
    assert!(flags.contains(rustix::io::FdFlags::CLOEXEC));
}

#[test]
fn a_plain_message_brings_none() {
    let (mut a, b) = UnixStream::pair().unwrap();
    a.write_all(b"hello").unwrap();
    let mut buf = [0u8; 16];
    let got = receive(&b, &mut buf).unwrap();
    assert_eq!(got.bytes, 5);
    assert!(got.descriptors.is_empty());
}

#[test]
fn the_peer_is_this_process() {
    let (a, _b) = UnixStream::pair().unwrap();
    let peer = peer_credentials(&a).unwrap();
    assert_eq!(peer.pid, i32::try_from(std::process::id()).unwrap());
    assert_eq!(peer.uid, rustix::process::getuid().as_raw());
}

#[test]
fn a_descriptor_is_found_by_its_link() {
    let dir = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink("anon_inode:[userfaultfd]", dir.path().join("7")).unwrap();
    std::os::unix::fs::symlink("/dev/null", dir.path().join("3")).unwrap();
    std::os::unix::fs::symlink("anon_inode:[eventfd]", dir.path().join("x")).unwrap();
    let path = dir.path().to_str().unwrap();
    assert_eq!(find_link(path, USERFAULTFD_LINK).unwrap(), 7);
    std::os::unix::fs::symlink("anon_inode:[userfaultfd]", dir.path().join("9")).unwrap();
    assert_eq!(
        find_link(path, USERFAULTFD_LINK).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
    assert_eq!(
        find_link(path, "anon_inode:[none]").unwrap_err().kind(),
        io::ErrorKind::NotFound
    );
}

#[test]
fn a_link_that_cannot_be_read_is_not_told_as_none() {
    let dir = tempfile::tempdir().unwrap();
    // No link: `read_link` refuses it, as the kernel does for a process that may not be traced.
    std::fs::write(dir.path().join("4"), "").unwrap();
    let path = dir.path().to_str().unwrap();
    let error = find_link(path, USERFAULTFD_LINK).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    std::os::unix::fs::symlink(USERFAULTFD_LINK, dir.path().join("7")).unwrap();
    assert_eq!(find_link(path, USERFAULTFD_LINK).unwrap(), 7);
}

#[test]
fn a_process_without_one_is_told_from_one_that_holds_a_userfaultfd() {
    // A child, for the other tests of this process open descriptors of their own meanwhile.
    let mut child = std::process::Command::new("cat")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let found = find_userfaultfd(i32::try_from(child.id()).unwrap());
    drop(child.stdin.take());
    child.wait().unwrap();
    assert_eq!(found.unwrap_err().kind(), io::ErrorKind::NotFound);
}
