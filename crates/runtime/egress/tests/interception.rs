#![allow(clippy::unwrap_used, clippy::expect_used)]
#![forbid(unsafe_code)]

//! Interception against a kernel: listeners bound and marked inside a namespace, a flow
//! redirected to them by nf_tables, its pre-NAT destination read back, and a marked upstream
//! connect.
//!
//! Needs Linux (network namespaces, nf_tables NAT, `SO_MARK`, `SO_ORIGINAL_DST`), root, and the
//! `ip` and `nft` tools. Skipped, saying why, where one is missing.

#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_redirected_flow_reaches_the_hub_listener_with_its_original_destination() {
    use std::net::SocketAddr;
    use std::process::{Command, Stdio};

    use agentrun_egress::flow::Upstream;
    use agentrun_egress::live::Dial;
    use agentrun_egress::sys::{MarkedUpstream, enter, listeners, original_destination};

    let root = std::fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find_map(|l| l.strip_prefix("Uid:"))
        .and_then(|ids| ids.split_whitespace().nth(1).map(|id| id == "0"))
        .unwrap_or(false);
    if !root {
        eprintln!("skipped: the interception test needs root");
        return;
    }
    for tool in ["ip", "nft"] {
        if Command::new(tool).arg("-V").output().is_err() {
            eprintln!("skipped: {tool} is not installed");
            return;
        }
    }

    struct Namespace(String);
    impl Drop for Namespace {
        fn drop(&mut self) {
            let _ = Command::new("ip")
                .args(["netns", "delete", &self.0])
                .status();
        }
    }
    let run = |args: &[&str]| {
        let out = Command::new(args[0]).args(&args[1..]).output().unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    let name = format!("aregress-{}", std::process::id());
    run(&["ip", "netns", "add", &name]);
    let namespace = Namespace(name.clone());
    run(&["ip", "-n", &name, "link", "set", "lo", "up"]);
    run(&["ip", "-n", &name, "link", "add", "d0", "type", "dummy"]);
    run(&[
        "ip",
        "-n",
        &name,
        "addr",
        "add",
        "192.0.2.1/24",
        "dev",
        "d0",
    ]);
    run(&["ip", "-n", &name, "link", "set", "d0", "up"]);
    let port = 20_000 + (std::process::id() % 20_000) as u16;
    let rules = format!(
        "table ip aregress {{\n chain out {{\n  type nat hook output priority -100;\n  \
         ip daddr 192.0.2.10 tcp dport 80 redirect to :{port}\n }}\n}}\n"
    );
    let mut nft = Command::new("ip")
        .args(["netns", "exec", &name, "nft", "-f", "-"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(nft.stdin.as_mut().unwrap(), rules.as_bytes()).unwrap();
    drop(nft.stdin.take());
    assert!(nft.wait().unwrap().success(), "nft refused {rules}");

    // The listeners, marked, in the namespace.
    let hub = std::fs::File::open(format!("/run/netns/{name}")).unwrap();
    let listen: SocketAddr = format!("127.0.0.1:{port}").parse().unwrap();
    let hub = std::sync::Arc::new(std::os::fd::OwnedFd::from(hub));
    let bind = || {
        let hub = std::sync::Arc::clone(&hub);
        let bound = std::thread::spawn(move || {
            enter(&hub)?;
            listeners(&[listen], "d0", 0x77, false)
        });
        bound.join().unwrap()
    };
    let listeners = bind().unwrap();
    // Nobody else listens there as long as these do, not even beside them.
    let taken = bind().unwrap_err();
    assert_eq!(taken.kind(), std::io::ErrorKind::AddrInUse);
    let second = std::sync::Arc::clone(&hub);
    let beside = std::thread::spawn(move || {
        enter(&second)?;
        let socket = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::DGRAM, None)?;
        socket.set_reuse_address(true)?;
        socket.bind(&listen.into())
    });
    let taken = beside.join().unwrap().unwrap_err();
    assert_eq!(taken.kind(), std::io::ErrorKind::AddrInUse);
    assert_eq!((listeners.tcp.len(), listeners.udp.len()), (1, 1));
    assert_eq!(
        socket2::SockRef::from(&listeners.tcp[0]).mark().unwrap(),
        0x77
    );
    assert_eq!(
        socket2::SockRef::from(&listeners.udp[0]).mark().unwrap(),
        0x77
    );
    assert!(
        socket2::SockRef::from(&listeners.udp[0])
            .ip_transparent_v4()
            .unwrap()
    );

    // The listener holds as many finished handshakes as it asked for.
    let listed = Command::new("ip")
        .args(["netns", "exec", &name, "ss", "-Htln"])
        .output()
        .unwrap();
    let listed = String::from_utf8_lossy(&listed.stdout).into_owned();
    let backlog: Vec<&str> = listed
        .lines()
        .filter_map(|line| line.split_whitespace().nth(2))
        .collect();
    assert_eq!(backlog, ["4096"], "{listed}");

    // A flow from inside the namespace to an address nothing holds, redirected by the NAT rule.
    let hub = std::fs::File::open(format!("/run/netns/{name}")).unwrap();
    let client = std::thread::spawn(move || {
        rustix::thread::move_into_link_name_space(
            std::os::fd::AsFd::as_fd(&hub),
            Some(rustix::thread::LinkNameSpaceType::Network),
        )
        .unwrap();
        std::net::TcpStream::connect("192.0.2.10:80").unwrap()
    });
    let listener =
        tokio::net::TcpListener::from_std(listeners.tcp.into_iter().next().unwrap()).unwrap();
    let (accepted, _) = listener.accept().await.unwrap();
    let _client = client.join().unwrap();
    assert_eq!(
        original_destination(&accepted).unwrap(),
        "192.0.2.10:80".parse::<SocketAddr>().unwrap()
    );

    // The accepted socket has the queues its listener asked for, which the kernel doubles: what a
    // guest leaves unread in the worker is bounded.
    let queues = socket2::SockRef::from(&accepted);
    assert_eq!(queues.recv_buffer_size().unwrap(), 32_768);
    assert_eq!(queues.send_buffer_size().unwrap(), 32_768);

    // A marked upstream connect from the host's namespace.
    let upstream = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let stream = MarkedUpstream
        .connect(upstream.local_addr().unwrap(), Dial::alone(0x99))
        .await
        .unwrap();
    assert_eq!(socket2::SockRef::from(&stream).mark().unwrap(), 0x99);
    assert!(stream.nodelay().unwrap());
    drop(namespace);
}
