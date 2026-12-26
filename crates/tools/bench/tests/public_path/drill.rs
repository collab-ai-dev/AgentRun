//! The checks that the cell drill makes against a guest, made here through both hops with no VM: the
//! drill's own script is the guest's server and the client.

use std::net::SocketAddr;
use std::process::Stdio;
use std::sync::OnceLock;

use futures_util::FutureExt;
use tokio::io::{AsyncBufReadExt, BufReader, DuplexStream};
use tokio::net::TcpStream;
use tokio::process::{Child, Command};

use crate::{public_path, target};

const SCRIPT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../scripts/public-path.py"
);

/// Where the guest's server of this process listens.
static SERVER: OnceLock<SocketAddr> = OnceLock::new();

fn guest(mut stream: DuplexStream) -> futures_util::future::BoxFuture<'static, ()> {
    async move {
        let Some(address) = SERVER.get() else { return };
        let Ok(mut server) = TcpStream::connect(address).await else {
            return;
        };
        let _ = tokio::io::copy_bidirectional(&mut stream, &mut server).await;
    }
    .boxed()
}

async fn serve() -> Child {
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = free.local_addr().unwrap();
    drop(free);
    let mut server = Command::new("python3")
        .args([SCRIPT, "serve", "--port", &address.port().to_string()])
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .expect("python3 is installed");
    let mut ready = String::new();
    BufReader::new(server.stdout.take().unwrap())
        .read_line(&mut ready)
        .await
        .unwrap();
    assert_eq!(ready, "ready\n");
    SERVER.set(address).unwrap();
    server
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_drills_checks_pass_through_both_hops() {
    let _server = serve().await;
    for tls in [false, true] {
        let path = public_path(guest, tls).await;
        let url = format!("http://{}{}", path.address, target("/"));
        let checked = Command::new("python3")
            .args([SCRIPT, "check", &url, "--client", "127.0.0.1"])
            .output()
            .await
            .unwrap();
        let said = String::from_utf8_lossy(&checked.stdout).into_owned();
        assert!(checked.status.success(), "tls {tls}:\n{said}");
        assert_eq!(said.matches("PASS ").count(), 8, "{said}");
        let once = Command::new("python3")
            .args([SCRIPT, "once", &url])
            .output()
            .await
            .unwrap();
        assert_eq!(once.stdout, b"1 1\n", "one try, taken once: {once:?}");
    }
}
