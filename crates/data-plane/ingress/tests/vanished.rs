#![allow(clippy::unwrap_used, clippy::expect_used)]

//! A client that vanishes: its packets are dropped, as by a laptop that sleeps, and no end of its
//! connection arrives. The kernel's own probes find it, so the test needs Linux and root: it runs
//! in a network namespace of its own, whose packet filter drops them.

#[cfg(target_os = "linux")]
mod support;

#[cfg(target_os = "linux")]
mod linux {
    use std::process::Command;
    use std::time::{Duration, Instant};

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;

    use crate::support::*;

    /// Set in the run inside the namespace.
    const INSIDE: &str = "AGENTRUN_TEST_VANISHED_INSIDE";

    fn run(program: &str, arguments: &[&str]) {
        let status = Command::new(program).args(arguments).status().unwrap();
        assert!(status.success(), "{program} {arguments:?}: {status}");
    }

    /// Asks for a WebSocket: the connection and the head of the answer.
    async fn ask(h: &Harness) -> (TcpStream, String) {
        let target = path_target(8080, "/", &ticket(ID, 8080));
        let mut stream = TcpStream::connect(h.address).await.unwrap();
        let request = format!(
            "GET {target} HTTP/1.1\r\nHost: ingress.example.com\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
        );
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            head.push(stream.read_u8().await.unwrap());
        }
        (stream, String::from_utf8(head).unwrap())
    }

    async fn echo(stream: &mut TcpStream) {
        stream.write_all(b"hello").await.unwrap();
        let mut echoed = [0; 5];
        stream.read_exact(&mut echoed).await.unwrap();
        assert_eq!(&echoed, b"hello");
    }

    async fn a_vanished_client() {
        let owner = fake_owner().await;
        owner.set(Behavior::Upgrade);
        let control = FakeControl::default();
        control.route_tag_to(&owner.origin());
        let options = Options {
            admission: relays(2),
            ..Options::default()
        };
        let h = start(control, options).await;

        let (mut living, head) = ask(&h).await;
        assert!(head.starts_with("HTTP/1.1 101"), "{head}");
        let (mut vanished, head) = ask(&h).await;
        assert!(head.starts_with("HTTP/1.1 101"), "{head}");
        echo(&mut living).await;
        echo(&mut vanished).await;
        let (_, head) = ask(&h).await;
        assert!(!head.starts_with("HTTP/1.1 101"), "a third tunnel: {head}");

        // The client's kernel may hold its last acknowledgement back for a moment. Were it dropped,
        // the ingress's kernel would send the echo again and again and probe nothing.
        tokio::time::sleep(Duration::from_secs(1)).await;
        let port = vanished.local_addr().unwrap().port();
        run(
            "nft",
            &[&format!(
                "table inet lost {{ chain arriving {{ type filter hook input priority 0; tcp sport {port} drop; tcp dport {port} drop; }}; }}"
            )],
        );
        let since = Instant::now();
        let freed = loop {
            let (_, head) = ask(&h).await;
            if head.starts_with("HTTP/1.1 101") {
                break since.elapsed();
            }
            assert!(
                since.elapsed() < Duration::from_secs(125),
                "the vanished client still holds its tunnel"
            );
            tokio::time::sleep(Duration::from_secs(1)).await;
        };
        // One minute with nothing moved, then four probes with no answer.
        assert!(freed > Duration::from_secs(100), "{freed:?}");
        // The client that answers the probes keeps its tunnel, though it moved no byte either.
        echo(&mut living).await;
    }

    #[test]
    fn a_client_that_vanished_frees_its_tunnel_and_a_silent_living_one_keeps_it() {
        if std::env::var_os(INSIDE).is_some() {
            run("ip", &["link", "set", "lo", "up"]);
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(a_vanished_client());
            return;
        }
        if !rustix::process::geteuid().is_root() {
            eprintln!("skipped: a network namespace of its own needs root");
            return;
        }
        let name =
            "linux::a_client_that_vanished_frees_its_tunnel_and_a_silent_living_one_keeps_it";
        let status = Command::new("unshare")
            .arg("--net")
            .arg(std::env::current_exe().unwrap())
            .args(["--exact", name, "--nocapture"])
            .env(INSIDE, "1")
            .status()
            .unwrap();
        assert!(status.success(), "the run in the namespace: {status}");
    }
}
