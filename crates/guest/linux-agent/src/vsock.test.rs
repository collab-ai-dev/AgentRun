use std::os::fd::OwnedFd;

use tokio::io::unix::AsyncFd;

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
    assert_eq!(MANAGEMENT_PORT, 1026);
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
    let looping = tokio::spawn(accept_loop(PORT, listener, move |_stream| {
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

/// Connections stood in for by Unix socket pairs: the test hands each over with the peer CID it
/// came from, or an accept's failure.
struct FakeListener(tokio::sync::Mutex<tokio::sync::mpsc::UnboundedReceiver<Accepted>>);

type Accepted = std::io::Result<(std::os::unix::net::UnixStream, u32)>;

impl Accept for FakeListener {
    async fn accept(&self) -> std::io::Result<(crate::spawn::FdStream, u32)> {
        let Some(next) = self.0.lock().await.recv().await else {
            return std::future::pending().await;
        };
        let (stream, cid) = next?;
        Ok((
            crate::spawn::FdStream::new(std::os::fd::OwnedFd::from(stream), true)?,
            cid,
        ))
    }
}

#[tokio::test]
async fn only_the_hosts_connections_are_served_and_a_failed_accept_is_retried() {
    use std::io::Read;

    let (connections, waiting) = tokio::sync::mpsc::unbounded_channel();
    let (served, mut seen) = tokio::sync::mpsc::unbounded_channel();
    let listener = FakeListener(tokio::sync::Mutex::new(waiting));
    let looping = tokio::spawn(accept_loop(
        AGENT_PORT,
        listener,
        move |stream: crate::spawn::FdStream| {
            let served = served.clone();
            async move {
                let _ = served.send(stream);
            }
        },
    ));

    // A guest process through the loopback transport: closed, never served.
    let (stranger, theirs) = std::os::unix::net::UnixStream::pair().unwrap();
    connections.send(Ok((theirs, 3))).unwrap();
    // Two failed accepts, then the host.
    let started = std::time::Instant::now();
    for _ in 0..2 {
        let full = std::io::ErrorKind::OutOfMemory;
        connections.send(Err(full.into())).unwrap();
    }
    let (_host, ours) = std::os::unix::net::UnixStream::pair().unwrap();
    connections.send(Ok((ours, HOST_CID))).unwrap();
    let stream = tokio::time::timeout(Duration::from_secs(5), seen.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(started.elapsed() >= accept_pause(1) + accept_pause(2));
    drop(stream);
    // A peer that went before it was accepted costs no pause: many of them would take 10 s.
    let started = std::time::Instant::now();
    for _ in 0..16 {
        let gone = std::io::ErrorKind::ConnectionAborted;
        connections.send(Err(gone.into())).unwrap();
    }
    let (_host, ours) = std::os::unix::net::UnixStream::pair().unwrap();
    connections.send(Ok((ours, HOST_CID))).unwrap();
    let stream = tokio::time::timeout(Duration::from_secs(5), seen.recv()).await;
    assert!(stream.unwrap().is_some());
    assert!(started.elapsed() < Duration::from_secs(2));
    // The stranger's connection was closed: its peer reads the end.
    let mut stranger = stranger;
    let mut byte = [0u8; 1];
    assert_eq!(stranger.read(&mut byte).unwrap(), 0);
    assert!(seen.try_recv().is_err(), "nothing else was served");
    looping.abort();
}

/// A non-blocking Unix listener on the runtime: a stand-in for vsock that every platform has.
fn unix_listener(dir: &std::path::Path) -> (AsyncFd<OwnedFd>, std::path::PathBuf) {
    let path = dir.join("listener.sock");
    let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
    listener.set_nonblocking(true).unwrap();
    let fd = OwnedFd::from(listener);
    (
        crate::spawn::register(fd, tokio::io::Interest::READABLE).unwrap(),
        path,
    )
}

fn unix_accept(listener: &OwnedFd) -> std::io::Result<OwnedFd> {
    rustix::net::accept(listener).map_err(Into::into)
}

#[tokio::test]
async fn a_poll_shows_whether_a_connection_waits() {
    let dir = tempfile::tempdir().unwrap();
    let (listener, path) = unix_listener(dir.path());
    assert!(!connection_waiting(listener.get_ref()).unwrap());
    let _client = std::os::unix::net::UnixStream::connect(&path).unwrap();
    assert!(connection_waiting(listener.get_ref()).unwrap());
    let _taken = unix_accept(listener.get_ref()).unwrap();
    assert!(!connection_waiting(listener.get_ref()).unwrap());
}

#[tokio::test]
async fn an_empty_listener_is_never_asked_to_accept() {
    let dir = tempfile::tempdir().unwrap();
    let (listener, path) = unix_listener(dir.path());
    let calls = std::sync::atomic::AtomicU32::new(0);
    let counted = |fd: &OwnedFd| {
        calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        unix_accept(fd)
    };
    let _first = std::os::unix::net::UnixStream::connect(&path).unwrap();
    let _taken = accept_waiting(&listener, counted).await.unwrap();
    assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 1);
    // The readiness the first connection set is still held: the wait must not accept.
    let idle = tokio::time::timeout(
        Duration::from_millis(50),
        accept_waiting(&listener, counted),
    )
    .await;
    assert!(idle.is_err());
    assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 1);
    let _second = std::os::unix::net::UnixStream::connect(&path).unwrap();
    let _taken = accept_waiting(&listener, counted).await.unwrap();
    assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 2);
}
