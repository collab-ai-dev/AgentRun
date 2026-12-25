use super::*;

#[test]
#[allow(clippy::useless_conversion)]
fn a_hub_descriptor_must_be_the_named_namespace() {
    let file: OwnedFd = tempfile::tempfile().unwrap().into();
    let stat = rustix::fs::fstat(&file).unwrap();
    let named = wire::NamespaceIdentity {
        device: u64::try_from(stat.st_dev).unwrap(),
        inode: u64::try_from(stat.st_ino).unwrap(),
    };
    assert!(check_jail(&file, Some(&named)).is_ok());
    let other = wire::NamespaceIdentity {
        inode: named.inode + 1,
        ..named
    };
    assert!(check_jail(&file, Some(&other)).is_err());
    assert!(check_jail(&file, None).is_err());
}

/// The next admission of a slot binds the address of the one before as soon as that is retired,
/// before the runtime has come to the ended task.
// Linux only: elsewhere a listener that is shut down keeps its address until it is closed.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_retired_admission_s_address_is_free_at_once() {
    let bind = |address: SocketAddr| -> io::Result<std::net::TcpListener> {
        let socket = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::STREAM, None)?;
        socket.set_reuse_address(true)?;
        socket.bind(&address.into())?;
        socket.listen(16)?;
        socket.set_nonblocking(true)?;
        Ok(socket.into())
    };
    let first = bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let address = first.local_addr().unwrap();
    let listener = Arc::new(tokio::net::TcpListener::from_std(first).unwrap());
    let held = Arc::clone(&listener);
    let task = tokio::spawn(async move { while held.accept().await.is_ok() {} });
    let serving = Tasks {
        listeners: vec![listener],
        tasks: vec![task],
    };
    tokio::task::yield_now().await;
    let taken = bind(address).unwrap_err();
    assert_eq!(taken.kind(), io::ErrorKind::AddrInUse);
    // Nothing is awaited here: the task, and the listener in it, are still there.
    drop(serving);
    bind(address).unwrap();
}
