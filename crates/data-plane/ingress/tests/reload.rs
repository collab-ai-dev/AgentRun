//! The process under `SIGHUP`: what it reads again, what it refuses, and that no client notices.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use agentrun_ticket::{KeyId, TicketIssuer, now_secs};
use support::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::process::{Child, Command};

const HOST: &str = "ingress.example.com";

fn write(path: &Path, text: &str) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(path, text).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).unwrap();
}

/// An address that was free a moment ago.
fn free() -> SocketAddr {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap()
}

/// The process and its files. It routes by a kept node table: no API server answers it.
struct Process {
    child: Child,
    dir: tempfile::TempDir,
    address: SocketAddr,
    metrics: SocketAddr,
}

impl Process {
    async fn start(owner: &FakeOwner, issuers: &[&TicketIssuer]) -> Self {
        use base64::Engine as _;
        let dir = tempfile::tempdir().unwrap();
        let (address, metrics) = (free(), free());
        let forwarding = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(FORWARDING_KEY);
        write(&dir.path().join("forwarding"), &forwarding);
        write(&dir.path().join("token"), "sixteen-characters-or-more");
        write(
            &dir.path().join("nodes.json"),
            &serde_json::json!({ "nodes": [
                { "node_tag": sandbox().tag(), "data_plane_address": owner.origin() }
            ]})
            .to_string(),
        );
        let config = dir.path().join("ingress.toml");
        write(&config, &text(dir.path(), address, issuers));
        let child = Command::new(env!("CARGO_BIN_EXE_agentrun-ingress"))
            .arg("--config")
            .arg(&config)
            .args(["--metrics-listen", &metrics.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let process = Process {
            child,
            dir,
            address,
            metrics,
        };
        process
            .until("ready", async || {
                TcpStream::connect(process.address).await.is_ok()
                    && get(process.address, HOST, "/readyz", &[]).await.status == 200
            })
            .await;
        process
    }

    fn config(&self) -> PathBuf {
        self.dir.path().join("ingress.toml")
    }

    /// Asks for a reload, as a service manager does.
    fn hang_up(&self) {
        let pid = i32::try_from(self.child.id().unwrap()).unwrap();
        let pid = rustix::process::Pid::from_raw(pid).unwrap();
        rustix::process::kill_process(pid, rustix::process::Signal::HUP).unwrap();
    }

    async fn until(&self, what: &str, mut holds: impl AsyncFnMut() -> bool) {
        for _ in 0..200 {
            if holds().await {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("{what} did not come");
    }

    async fn reloads(&self, result: &str) -> u64 {
        let answer = get(self.metrics, "metrics", "/metrics", &[]).await;
        let text = String::from_utf8(answer.body).unwrap();
        let name = format!("agentrun_ingress_reloads_total{{result=\"{result}\"}} ");
        let line = text.lines().find_map(|l| l.strip_prefix(name.as_str()));
        line.map_or(0, |value| value.parse().unwrap())
    }

    /// The status of a request with this ticket.
    async fn asks(&self, ticket: &str) -> u16 {
        let target = path_target(8080, "/", ticket);
        get(self.address, HOST, &target, &[]).await.status
    }
}

fn text(dir: &Path, address: SocketAddr, issuers: &[&TicketIssuer]) -> String {
    let dir = dir.display();
    let keys: String = issuers
        .iter()
        .map(|issuer| {
            let key = issuer.issuer_key();
            let (kid, public) = (key.kid(), key.public_key_text());
            format!("[[ticket_keys]]\nkid = \"{kid}\"\npublic_key = \"{public}\"\n")
        })
        .collect();
    format!(
        "listen = \"{address}\"
metadata_key_file = \"{dir}/forwarding\"
max_connections = 64
max_client_connections = 64
{keys}
[control_plane]
endpoints = [\"http://127.0.0.1:9\"]
service_token_file = \"{dir}/token\"
node_table_file = \"{dir}/nodes.json\"
"
    )
}

fn ticket_of(issuer: &TicketIssuer) -> String {
    let ticket = issuer.issue_ingress(sandbox(), 8080, Some(600), now_secs());
    ticket.unwrap().into_token()
}

async fn echoes(stream: &mut TcpStream, message: &[u8]) {
    stream.write_all(message).await.unwrap();
    let mut echoed = vec![0u8; message.len()];
    tokio::time::timeout(Duration::from_secs(5), stream.read_exact(&mut echoed))
        .await
        .expect("the tunnel lives")
        .unwrap();
    assert_eq!(echoed, message);
}

#[tokio::test]
async fn ticket_keys_change_under_an_open_websocket() {
    let owner = fake_owner().await;
    let (a, b) = (
        issuer(),
        TicketIssuer::new(KeyId::parse("k2").unwrap(), &[8; 32]),
    );
    let (of_a, of_b) = (ticket_of(&a), ticket_of(&b));
    let process = Process::start(&owner, &[&a]).await;
    assert_eq!(process.asks(&of_a).await, 200);
    assert_eq!(process.asks(&of_b).await, 401);

    owner.set(Behavior::Upgrade);
    let mut stream = TcpStream::connect(process.address).await.unwrap();
    let target = path_target(8080, "/ws", &of_a);
    let request = format!(
        "GET {target} HTTP/1.1\r\nHost: {HOST}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        head.push(stream.read_u8().await.unwrap());
    }
    assert!(head.starts_with(b"HTTP/1.1 101"));
    echoes(&mut stream, b"before").await;
    owner.set(Behavior::Echo);

    let reload = async |issuers: &[&TicketIssuer], done: u64| {
        let text = text(process.dir.path(), process.address, issuers);
        write(&process.config(), &text);
        process.hang_up();
        process
            .until("the reload", async || process.reloads("ok").await == done)
            .await;
    };
    reload(&[&a, &b], 1).await;
    assert_eq!(process.asks(&of_a).await, 200);
    assert_eq!(process.asks(&of_b).await, 200);
    echoes(&mut stream, b"after the first").await;

    // The process remembers the ticket of A, and forgets it with the key.
    reload(&[&b], 2).await;
    assert_eq!(process.asks(&of_a).await, 401);
    assert_eq!(process.asks(&of_b).await, 200);
    echoes(&mut stream, b"after the second").await;

    // A file that does not parse.
    write(&process.config(), "listen = ");
    process.hang_up();
    process
        .until("the refusal", async || {
            process.reloads("refused").await == 1
        })
        .await;
    assert_eq!(process.reloads("ok").await, 2);
    assert_eq!(process.asks(&of_b).await, 200);
    echoes(&mut stream, b"after the third").await;
}
