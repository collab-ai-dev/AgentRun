use super::*;
use crate::abi::{_UFFDIO_REGISTER, UFFD_USER_MODE_ONLY, offers};

fn descriptor() -> Option<Userfaultfd> {
    // A host whose `vm.unprivileged_userfaultfd` refuses this test's account has no descriptor
    // to test.
    Userfaultfd::open(UFFD_USER_MODE_ONLY).ok()
}

#[test]
fn the_handshake_reports_registration() {
    let Some(uffd) = descriptor() else { return };
    let api = uffd.api(0).unwrap();
    assert_eq!(api.api, UFFD_API);
    assert!(offers(api.ioctls, _UFFDIO_REGISTER));
    // One handshake a descriptor.
    assert!(uffd.api(0).is_err());
}

#[test]
fn an_empty_queue_would_block() {
    let Some(uffd) = descriptor() else { return };
    uffd.api(0).unwrap();
    uffd.set_nonblocking().unwrap();
    let mut out = Vec::new();
    let err = uffd.read_events(&mut out, 64).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::WouldBlock);
    assert!(out.is_empty());
}

#[test]
fn an_outcome_keeps_the_bytes_done() {
    assert_eq!(
        outcome(Ok(()), 8192),
        Install {
            done: 8192,
            errno: None
        }
    );
    assert!(outcome(Ok(()), 8192).is_whole(8192));
    let eagain = outcome(Err(io::Error::from_raw_os_error(libc::EAGAIN)), 4096);
    assert_eq!(eagain.done, 4096);
    assert_eq!(eagain.errno, Some(libc::EAGAIN));
    assert!(!eagain.is_whole(8192));
    assert_eq!(
        outcome(Err(io::Error::from_raw_os_error(libc::EEXIST)), -17).done,
        0
    );
}

#[tokio::test]
async fn a_descriptor_registers_with_the_reactor() {
    let Some(uffd) = descriptor() else { return };
    uffd.api(0).unwrap();
    let uffd = Arc::new(uffd);
    let registered = register_readable(&uffd).unwrap();
    assert_eq!(registered.get_ref().as_raw_fd(), uffd.as_raw_fd());
    assert!(Arc::ptr_eq(registered.get_ref().get(), &uffd));
}
