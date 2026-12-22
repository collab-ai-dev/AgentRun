//! What the crate's tests share: a node file over a directory, a short temporary directory
//! (socket paths must fit `sun_path`), and a service manager's notify socket.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::net::UnixDatagram;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::systemd::{Manager, Notifier, NotifyAddress};

/// The smallest valid node file over `root`, its listeners on ephemeral loopback ports.
pub(crate) fn node_file(root: &Path) -> String {
    format!(
        r#"
[node]
system_dir = "{root}/system"
run_dir = "{root}/run"
stop_drain_secs = 1

[api]
listen = "127.0.0.1:0"

[vmm]
backend = "simulated"

[auth]
ticket_seed_file = "{root}/ticket.seed"
ticket_kid = "k1"
ticket_keys = [{{ kid = "k1", public_key_file = "{root}/ticket-k1.pub" }}]

[network]
metrics_listen = "127.0.0.1:0"

[network.ingress]
listen = "127.0.0.1:0"
forwarded_metadata_key_file = "{root}/forwarding.key"
"#,
        root = root.display()
    )
}

/// A temporary directory with a short path.
pub(crate) fn short_dir(prefix: &str) -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix(prefix)
        .tempdir_in("/tmp")
        .unwrap()
}

/// A service manager's notify socket in `dir`, and a manager that notifies it.
pub(crate) fn notified(dir: &Path) -> (UnixDatagram, Arc<Manager>) {
    let path = dir.join("notify");
    let socket = UnixDatagram::bind(&path).unwrap();
    let manager = Arc::new(Manager::with(
        Some(Notifier::new(NotifyAddress::Path(path))),
        None,
    ));
    (socket, manager)
}

/// Reads datagrams until one starts with `prefix`, within 20 s; answers every one read.
pub(crate) fn wait_for(socket: &UnixDatagram, prefix: &str) -> Vec<String> {
    socket
        .set_read_timeout(Some(Duration::from_millis(200)))
        .unwrap();
    let until = Instant::now() + Duration::from_secs(20);
    let mut seen = Vec::new();
    let mut buffer = [0u8; 4096];
    while Instant::now() < until {
        if let Ok(n) = socket.recv(&mut buffer) {
            let message = String::from_utf8_lossy(&buffer[..n]).into_owned();
            let done = message.starts_with(prefix);
            seen.push(message);
            if done {
                return seen;
            }
        }
    }
    panic!("no {prefix} within 20 s: {seen:?}");
}
