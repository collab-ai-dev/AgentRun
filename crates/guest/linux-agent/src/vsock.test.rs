use super::*;

#[test]
fn a_failed_accept_is_retried_after_10_ms_doubled_up_to_1_s() {
    assert_eq!(accept_pause(1), Duration::from_millis(10));
    assert_eq!(accept_pause(2), Duration::from_millis(20));
    assert_eq!(accept_pause(5), Duration::from_millis(160));
    assert_eq!(accept_pause(8), Duration::from_millis(1000));
    assert_eq!(accept_pause(100), Duration::from_millis(1000));
    assert_eq!(accept_pause(0), Duration::from_millis(10));
}

#[test]
fn the_ports_and_the_host() {
    assert_eq!((AGENT_PORT, FORWARD_PORT, HOST_CID), (1024, 1025, 2));
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_listener_binds_where_the_kernel_has_vsock() {
    // Linux only: AF_VSOCK exists only there, and only with the transport loaded; a host
    // without it refuses the family, which is all this test can see there.
    match VsockListener::bind(54_321) {
        Ok(listener) => assert_eq!(listener.port(), 54_321),
        Err(error) => assert!(error.raw_os_error().is_some(), "{error}"),
    }
}

/// A blocking vsock stream to `cid`:`port`.
#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
fn connect(cid: u32, port: u32) -> std::io::Result<std::os::fd::OwnedFd> {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    // SAFETY: a plain system call; the descriptor it answers is owned at once below.
    let raw = unsafe { libc::socket(libc::AF_VSOCK, libc::SOCK_STREAM | libc::SOCK_CLOEXEC, 0) };
    if raw < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: `raw` is a descriptor this call opened and nothing else owns.
    let fd = unsafe { OwnedFd::from_raw_fd(raw) };
    // SAFETY: `sockaddr_vm` is plain data; all zeros is a valid value of it.
    let mut address: libc::sockaddr_vm = unsafe { std::mem::zeroed() };
    address.svm_family = libc::AF_VSOCK as libc::sa_family_t;
    address.svm_cid = cid;
    address.svm_port = port;
    // SAFETY: the address is a valid `sockaddr_vm` that outlives the call, its size passed.
    let connected = unsafe {
        libc::connect(
            fd.as_raw_fd(),
            (&raw const address).cast::<libc::sockaddr>(),
            std::mem::size_of::<libc::sockaddr_vm>() as libc::socklen_t,
        )
    };
    if connected < 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(fd)
}

/// Needs Linux and the vsock loopback transport (`vsock_loopback`): a peer on this machine
/// (CID 1) reaches the listener, which reports its CID; the accept loop closes it, since only
/// the host (CID 2) is served. Skipped, saying why, where the transport is missing.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_peer_other_than_the_host_is_accepted_and_closed() {
    use std::io::Read;

    const PORT: u32 = 54_323;
    let listener = match VsockListener::bind(PORT) {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("skipped: no vsock here: {error}");
            return;
        }
    };
    let client = tokio::task::spawn_blocking(|| connect(libc::VMADDR_CID_LOCAL, PORT));
    let accepted = tokio::time::timeout(Duration::from_secs(5), listener.accept()).await;
    let client = client.await.unwrap();
    let (stream, cid) = match (accepted, client) {
        (Ok(Ok(accepted)), Ok(_)) => accepted,
        (_, Err(error)) => {
            eprintln!("skipped: no vsock loopback transport (vsock_loopback): {error}");
            return;
        }
        (accepted, Ok(_)) => panic!("the listener accepted nothing: {accepted:?}"),
    };
    assert_eq!(cid, libc::VMADDR_CID_LOCAL);
    drop(stream);

    // Through the accept loop: the peer is closed, never served.
    let served = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let seen = std::sync::Arc::clone(&served);
    let looping = tokio::spawn(accept_loop(listener, move |_stream| {
        seen.store(true, std::sync::atomic::Ordering::SeqCst);
        async {}
    }));
    let read = tokio::task::spawn_blocking(|| {
        let fd = connect(libc::VMADDR_CID_LOCAL, PORT).unwrap();
        let mut file = std::fs::File::from(fd);
        let mut buf = [0u8; 8];
        file.read(&mut buf)
    });
    let read = tokio::time::timeout(Duration::from_secs(5), read)
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(read, Ok(0)) || read.is_err(), "{read:?}");
    assert!(!served.load(std::sync::atomic::Ordering::SeqCst));
    looping.abort();
}
