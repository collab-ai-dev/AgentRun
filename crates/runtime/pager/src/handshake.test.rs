use std::io::IoSlice;
use std::mem::MaybeUninit;
use std::os::fd::AsFd;

use agentrun_uffd_sys::UFFD_USER_MODE_ONLY;
use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags};

use super::*;

fn me() -> PeerIdentity {
    let pid = std::process::id() as i32;
    PeerIdentity {
        pid,
        start_time: read_start_time(pid).unwrap(),
        uid: rustix::process::getuid().as_raw(),
    }
}

/// Sends `body` with `fds` over `stream`, as a VMM's handshake does.
fn send(stream: &std::os::unix::net::UnixStream, body: &[u8], fds: &[std::os::fd::BorrowedFd<'_>]) {
    let mut space = [MaybeUninit::<u8>::uninit(); rustix::cmsg_space!(ScmRights(2))];
    let mut control = SendAncillaryBuffer::new(&mut space);
    if !fds.is_empty() {
        assert!(control.push(SendAncillaryMessage::ScmRights(fds)));
    }
    rustix::net::sendmsg(
        stream,
        &[IoSlice::new(body)],
        &mut control,
        SendFlags::empty(),
    )
    .unwrap();
}

#[tokio::test]
async fn a_handshake_brings_one_descriptor_and_the_regions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("pager.sock");
    let socket = HandshakeSocket::bind(&path, me()).unwrap();
    assert!(path.exists());
    assert!(!dir.path().join("pager.soc~").exists());
    let client = std::os::unix::net::UnixStream::connect(&path).unwrap();
    let (reader, _writer) = std::io::pipe().unwrap();
    let body = br#"[{"base_host_virt_addr":1048576,"size":8192,"offset":0,"page_size_kib":4096}]"#;
    send(&client, body, &[reader.as_fd()]);
    let armed = socket.accept(8192).await.unwrap();
    assert_eq!(armed.regions.regions().len(), 1);
    assert!(!path.exists());
}

#[tokio::test]
async fn a_handshake_of_two_descriptors_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("pager.sock");
    let socket = HandshakeSocket::bind(&path, me()).unwrap();
    let client = std::os::unix::net::UnixStream::connect(&path).unwrap();
    let (a, b) = std::io::pipe().unwrap();
    let body = br#"[{"base_host_virt_addr":1048576,"size":8192,"offset":0}]"#;
    send(&client, body, &[a.as_fd(), b.as_fd()]);
    assert!(socket.accept(8192).await.is_err());
}

#[tokio::test]
async fn another_peer_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("pager.sock");
    let stranger = PeerIdentity {
        start_time: me().start_time + 1,
        ..me()
    };
    let socket = HandshakeSocket::bind(&path, stranger).unwrap();
    let _client = std::os::unix::net::UnixStream::connect(&path).unwrap();
    assert!(socket.accept(8192).await.is_err());
}

/// A process of its own: another test of this one may hold a `userfaultfd` meanwhile. The kernel
/// closes what a program does not inherit after it let the spawn return, so the child answers once
/// before it is looked at.
#[test]
fn a_process_without_a_userfaultfd_is_not_taken_over() {
    use std::io::{Read, Write};
    let mut child = std::process::Command::new("cat")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.as_mut().unwrap().write_all(b"x").unwrap();
    let mut answer = [0u8; 1];
    child
        .stdout
        .as_mut()
        .unwrap()
        .read_exact(&mut answer)
        .unwrap();
    let pid = child.id() as i32;
    let taken = take_over(pid, read_start_time(pid).unwrap());
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(taken.unwrap_err().to_string().contains("userfaultfd"));
}

#[tokio::test]
async fn a_watch_ends_with_the_process_it_was_made_for() {
    let mut child = std::process::Command::new("sleep")
        .arg("60")
        .spawn()
        .unwrap();
    let pid = child.id() as i32;
    let vmm = PeerIdentity {
        pid,
        start_time: read_start_time(pid).unwrap(),
        uid: me().uid,
    };
    let watch = VmmWatch::of(&vmm).unwrap();
    let early = tokio::time::timeout(std::time::Duration::from_millis(50), watch.ended());
    assert!(early.await.is_err(), "the process runs");
    child.kill().unwrap();
    let ended = tokio::time::timeout(std::time::Duration::from_secs(5), watch.ended());
    ended.await.unwrap();
    child.wait().unwrap();
    assert!(VmmWatch::of(&vmm).is_err(), "a process that is gone");
    let later = PeerIdentity {
        start_time: me().start_time + 1,
        ..me()
    };
    let error = VmmWatch::of(&later).unwrap_err();
    assert!(error.to_string().contains("started at"), "{error}");
}

/// A process with a `userfaultfd` that took the number of the VMM asked for is not that VMM. A host
/// that gives this user no `userfaultfd` says so.
#[test]
fn a_process_that_started_later_is_not_taken_over() {
    let _own = match Userfaultfd::open(UFFD_USER_MODE_ONLY) {
        Ok(own) => own,
        Err(error) => {
            eprintln!("skipped: the kernel gives this process no userfaultfd: {error}");
            return;
        }
    };
    let error = take_over(me().pid, me().start_time + 1).unwrap_err();
    assert!(error.to_string().contains("started at"), "{error}");
}
