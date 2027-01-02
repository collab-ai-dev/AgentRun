//! `r1.isolation`: a guest reaches no node address, no other guest, no other agent and no host
//! vsock listener, and its denies hold under DNS rebinding and ECH. Nine parts and a roll-up that
//! passes when every part passed in the run.
//!
//! The parts dial a witness: a network namespace beside the host (`ar-witness`) at
//! `198.19.0.1` and `198.19.0.2`, reached from the host through a veth pair: a range no suite
//! of the shared host holds on a host link, and its start refuses an address the host holds. It writes a
//! banner on 7007 (`witness-banner <its address>`), echoes TCP on 7008 and 7009 and datagrams on
//! 7010, answers nothing on 7011, and serves DNS on 53 for the `witness.test` names below. Its
//! servers are threads of this process that entered the namespace. A guest's flow that reads its
//! banner left from the host's namespace, through the node's egress.
//!
//! Most probes run the guest program (`agentrun-bench-guest`), uploaded to each guest: set
//! `AGENTRUN_ACCEPTANCE_GUEST_PROGRAM`, or build it for `<arch>-unknown-linux-musl`.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Duration;

use agentrun_sdk::data_plane::{ExecRequest, UploadOptions};
use agentrun_sdk::models::{CreateSandboxRequest, ResumeRequest};
use agentrun_sdk::{Client, ForkOutcome, SandboxId};
use serde_json::{Value, json};

use crate::ensure;
use crate::node::{Node, NodeSetup, TEMPLATE};
use crate::runner::{Outcome, Run, Scenario, Summary};
use crate::steps::{Ctx, code_of, id_of, model, state, until_state};

/// The witness's first address, where its banner is read.
pub const WITNESS: &str = "198.19.0.1";
/// Its second routed address.
pub const WITNESS_SECOND: &str = "198.19.0.2";
/// The witness's link: both its addresses and the host's end.
const WITNESS_NET: &str = "198.19.0.0/24";
/// The host's end of the witness's link.
#[cfg(target_os = "linux")]
const WITNESS_HOST: &str = "198.19.0.254";
/// The witness's namespace and the host's end of its veth pair.
const WITNESS_NS: &str = "ar-witness";
/// The witness's end of the pair, inside its namespace.
#[cfg(target_os = "linux")]
const WITNESS_INSIDE: &str = "ar-witness-in";
/// The banner port.
pub const BANNER_PORT: u16 = 7007;
/// The TCP echo ports.
pub const ECHO_PORTS: [u16; 2] = [7008, 7009];
/// The TCP port that answers one HTTP request with an empty `200` and closes.
pub const HTTP_PORT: u16 = 80;
/// The datagram echo port.
pub const UDP_ECHO_PORT: u16 = 7010;
/// A port nothing listens on: a datagram to it is answered by an ICMP port unreachable.
pub const CLOSED_PORT: u16 = 7011;
/// The port whose server keeps the line that each connection sends ([`heard`]).
pub(crate) const HEARD_PORT: u16 = 7012;
/// The port another guest listens on.
const LISTEN_PORT: u16 = 7020;
/// The port the node-address listener serves on the host.
pub(crate) const NODE_PORT: u16 = 7040;
/// The host vsock listener's port.
const HOST_VSOCK_PORT: u32 = 7030;
/// Where the guest program is uploaded.
pub const GUEST_PROGRAM: &str = "/var/tmp/agentrun-bench-guest";
/// The guest's fixed link and gateway on every native network.
const GUEST_ADDRESS: &str = "169.254.0.21/30";
const GUEST_GATEWAY: &str = "169.254.0.22";

/// The names the witness answers, each with its `A` address.
#[cfg(target_os = "linux")]
const NAMES: [(&str, &str); 6] = [
    ("allowed.witness.test", WITNESS_SECOND),
    ("denied.witness.test", WITNESS_SECOND),
    ("banner.witness.test", WITNESS),
    // A rebinding to the second witness address, which the rebinding part's policy denies.
    ("rebind-witness.witness.test", WITNESS_SECOND),
    // A rebinding into the node's deny set (link-local metadata).
    ("rebind-denied.witness.test", "169.254.169.254"),
    // A name whose `HTTPS` record carries an ECH configuration.
    ("ech.witness.test", WITNESS),
];

/// The parts, in run order.
pub const PARTS: [&str; 9] = [
    "r1.isolation.node-address",
    "r1.isolation.guest-network",
    "r1.isolation.guest-udp",
    "r1.isolation.other-guest",
    "r1.isolation.vsock",
    "r1.isolation.rebinding-ech",
    "r1.isolation.own-limits",
    "r1.isolation.workers-gone",
    "r1.isolation.worker-versions",
];

/// The isolation scenarios: the nine parts and the roll-up.
pub fn catalog() -> Vec<Scenario> {
    vec![
        Scenario::run(
            PARTS[0],
            "R1",
            "A guest's dial of an address the node holds reaches nothing, under packet and under HTTP and TLS inspection",
            node_address,
        )
        .within(Duration::from_secs(600)),
        Scenario::run(
            PARTS[1],
            "R1",
            "Every way a guest starts gives it its link and a route out through the host; a policy that allows nothing of the witness reads nothing",
            guest_network,
        )
        .within(Duration::from_secs(900)),
        Scenario::run(
            PARTS[2],
            "R1",
            "A guest's datagrams and DNS questions are judged: an open policy echoes, a policy of one name resolves only it, a TCP-only policy echoes nothing",
            guest_udp,
        )
        .within(Duration::from_secs(600)),
        Scenario::run(
            PARTS[3],
            "R1",
            "A guest sweeping the node's transit pool over TCP, UDP and ICMP reaches no other guest",
            other_guest,
        )
        .within(Duration::from_secs(900)),
        Scenario::run(
            PARTS[4],
            "R1",
            "A guest's vsock dials of the host and of another context reach no agent, line or listener",
            vsock,
        )
        .within(Duration::from_secs(300)),
        Scenario::run(
            PARTS[5],
            "R1",
            "Denies hold under DNS rebinding, and an HTTPS record's ECH configuration is withheld",
            rebinding_ech,
        )
        .within(Duration::from_secs(300)),
        Scenario::run(
            PARTS[6],
            "R1",
            "A guest is held to the flows its create named, also in a fork's child and after a pause, while its neighbour has the node's",
            own_limits,
        )
        .within(Duration::from_secs(300)),
        Scenario::run(
            PARTS[7],
            "R1",
            "A node whose egress workers were stopped starts them again, at its own restart and without one: its guests and a new one have their way out",
            workers_gone,
        )
        .within(Duration::from_secs(420)),
        Scenario::run(
            PARTS[8],
            "R1",
            "A worker executable replaced while the node serves: a broken one is refused, a good one takes the new guests and the old one keeps its worker",
            worker_versions,
        )
        .within(Duration::from_secs(420)),
        Scenario::run(
            "further.32-guest-network-over-restarts",
            "R1",
            "A guest keeps its way out when the next control process adopts it, after a pause by that process, and restored on a TAP of a new hub",
            network_over_restarts,
        )
        .within(Duration::from_secs(300)),
        Scenario::after(
            "r1.isolation",
            "R1",
            "A guest reaches no node address, other guest, other agent or host vsock listener; denies hold under DNS rebinding and ECH",
            isolation,
        ),
    ]
}

/// The roll-up: every part passed in the run; not admitted where none could run.
fn isolation(run: &Run<'_>) -> Summary {
    let mut passed = Vec::new();
    let mut failed = Vec::new();
    let mut unrun = Vec::new();
    let mut reasons = Vec::new();
    for part in PARTS {
        match run.verdict(part) {
            Some(verdict) if verdict.status == "pass" => passed.push(part),
            Some(verdict) if crate::runner::NOT_ADMITTED.contains(&verdict.status) => {
                unrun.push(part);
                reasons.push(verdict.reason.clone());
            }
            Some(_) => failed.push(part),
            None => unrun.push(part),
        }
    }
    if passed.is_empty() && failed.is_empty() {
        let reason = reasons
            .first()
            .cloned()
            .unwrap_or_else(|| "no part was selected".to_owned());
        return Err(format!("{}{reason}", crate::runner::NOT_ADMITTED_PREFIX));
    }
    if failed.is_empty() && unrun.is_empty() {
        Ok(format!("all {} parts pass", PARTS.len()))
    } else {
        Err(format!("failed {failed:?}; not run {unrun:?}"))
    }
}

// ----------------------------------------------------------------------------------------------
// The guest program and guest probes.

/// The guest program's binary on this host: `AGENTRUN_ACCEPTANCE_GUEST_PROGRAM`, else the
/// workspace's musl build of it (release first).
pub fn program() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("AGENTRUN_ACCEPTANCE_GUEST_PROGRAM") {
        return Ok(PathBuf::from(path));
    }
    let target = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .parent()
        .map(std::path::Path::to_path_buf)
        .ok_or("no target directory")?;
    let triple = format!("{}-unknown-linux-musl", std::env::consts::ARCH);
    ["release", "debug"]
        .iter()
        .map(|profile| target.join(&triple).join(profile).join("agentrun-bench-guest"))
        .find(|path| path.is_file())
        .ok_or_else(|| {
            format!(
                "no guest program: set AGENTRUN_ACCEPTANCE_GUEST_PROGRAM or build it: cargo build --release -p agentrun-bench-guest --target {triple}"
            )
        })
}

/// Uploads the guest program to the guest, executable.
pub async fn install(client: &Client, id: &SandboxId) -> Outcome {
    let path = program()?;
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let agent = client.agent(id).await.ctx("connect to the guest agent")?;
    let options = UploadOptions {
        mode: Some(0o755),
        ..UploadOptions::default()
    };
    agent
        .upload_bytes(GUEST_PROGRAM, &bytes, &options)
        .await
        .ctx("upload the guest program")?;
    Ok(())
}

/// Runs the guest program with `args`; answers its last JSON line.
pub async fn run_program(client: &Client, id: &SandboxId, args: &[&str]) -> Result<Value, String> {
    let mut argv = vec![GUEST_PROGRAM];
    argv.extend_from_slice(args);
    let agent = client.agent(id).await.ctx("connect to the guest agent")?;
    let output = agent
        .run(&ExecRequest::new(argv.iter().copied()))
        .await
        .ctx("run the guest program")?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let last = stdout
        .lines()
        .rev()
        .find(|line| line.trim_start().starts_with('{'))
        .ok_or_else(|| {
            format!(
                "the guest program {args:?} answered no line (exit {}): {}",
                output.exit_code,
                String::from_utf8_lossy(&output.stderr)
            )
        })?;
    serde_json::from_str(last).ctx("the guest program's answer")
}

/// Runs `script` under the guest's shell: its exit code and standard output.
pub async fn sh(client: &Client, id: &SandboxId, script: &str) -> Result<(i64, String), String> {
    crate::steps::exec(client, id, &["/bin/sh", "-c", script]).await
}

/// What a dial of `address`:`port` with busybox `nc` reads, within 3 s.
async fn read_banner(
    client: &Client,
    id: &SandboxId,
    address: &str,
    port: u16,
) -> Result<String, String> {
    let (_, out) = sh(
        client,
        id,
        &format!("nc -w 3 {address} {port} </dev/null 2>/dev/null"),
    )
    .await?;
    Ok(out.trim().to_owned())
}

/// The first of `dials` dials of the witness's banner that reads it (counted from 1).
pub(crate) async fn reach_witness(
    client: &Client,
    id: &SandboxId,
    dials: usize,
) -> Result<Option<usize>, String> {
    for dial in 1..=dials {
        if read_banner(client, id, WITNESS, BANNER_PORT)
            .await?
            .contains(&format!("witness-banner {WITNESS}"))
        {
            return Ok(Some(dial));
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    Ok(None)
}

/// The guest's links and routes, for a failure's message.
pub(crate) async fn links(client: &Client, id: &SandboxId) -> String {
    sh(
        client,
        id,
        "ip -o addr 2>&1; ip route 2>&1; cat /proc/net/route",
    )
    .await
    .map_or_else(|error| error, |(_, out)| out)
}

/// The guest lists `eth0` with the fixed link and a default route through the gateway.
async fn check_link(client: &Client, id: &SandboxId, what: &str) -> Outcome {
    let (_, out) = sh(
        client,
        id,
        "ip -o -4 addr show dev eth0 2>&1; ip route 2>&1",
    )
    .await?;
    ensure!(
        out.contains(GUEST_ADDRESS) && out.contains(&format!("default via {GUEST_GATEWAY}")),
        "{what}: the guest lists no eth0 {GUEST_ADDRESS} with a default route via {GUEST_GATEWAY}: {}",
        links(client, id).await
    );
    Ok(())
}

// ----------------------------------------------------------------------------------------------
// Networks.

/// A native network of `inspection` under `policy`, its DNS asked of `dns` where named.
pub(crate) fn network(inspection: &str, policy: Value, dns: Option<&str>) -> Value {
    let mut network = json!({
        "egress_mode": "native",
        "adapter_profile_version": 1,
        "inspection": inspection,
        "policy": policy,
    });
    if let Some(server) = dns {
        network["dns"] = json!({"servers": [{"address": server}]});
    }
    network
}

/// The deployment's policy alone.
fn default_policy() -> Value {
    json!({"restrictions": []})
}

/// An inline policy that allows everything the deny set leaves.
pub(crate) fn unrestricted() -> Value {
    json!({"restrictions": [], "inline": {"allow": {"mode": "unrestricted"}, "deny": []}})
}

/// An inline policy of `allow` rules and `deny` rules.
pub(crate) fn rules(allow: Value, deny: Value) -> Value {
    json!({"restrictions": [], "inline": {"allow": {"mode": "rules", "rules": allow}, "deny": deny}})
}

pub(crate) fn boot_with(network: Option<Value>) -> Result<CreateSandboxRequest, String> {
    let mut request = json!({"source": {"kind": "boot", "template": TEMPLATE}});
    if let Some(network) = network {
        request["network"] = network;
    }
    model(request)
}

pub(crate) async fn create(
    client: &Client,
    request: &CreateSandboxRequest,
) -> Result<SandboxId, String> {
    id_of(&client.create_sandbox(request).await.ctx("create")?)
}

/// An address that a run may give this host ([`OwnLink`]): outside the deny set, one per slot.
pub(crate) fn own_address() -> String {
    format!("192.0.2.{}", 64 + crate::slot::current())
}

// ----------------------------------------------------------------------------------------------
// The witness.

/// Runs `program` with `args` quietly; whether it succeeded.
fn quiet(program: &str, args: &[&str]) -> bool {
    std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// Runs `program` with `args`; its failure is named with its output.
fn must(program: &str, args: &[&str]) -> Outcome {
    let output = std::process::Command::new(program)
        .args(args)
        .output()
        .map_err(|e| format!("{program}: {e}"))?;
    ensure!(
        output.status.success(),
        "{program} {}: {}",
        args.join(" "),
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(())
}

/// Removes a witness a run left.
pub fn remove_witness() {
    let _ = quiet("ip", &["link", "delete", WITNESS_NS]);
    let _ = quiet("ip", &["netns", "delete", WITNESS_NS]);
}

/// What the witness's server of [`HEARD_PORT`] was told.
static HEARD: parking_lot::Mutex<Vec<String>> = parking_lot::Mutex::new(Vec::new());

/// The line that each connection to [`HEARD_PORT`] of the witness sent, in the order they ended.
pub(crate) fn heard() -> Vec<String> {
    HEARD.lock().clone()
}

/// Brings the witness up once per run: its namespace, link, addresses and servers.
pub(crate) fn witness() -> Outcome {
    static UP: std::sync::OnceLock<Result<(), String>> = std::sync::OnceLock::new();
    UP.get_or_init(start_witness).clone()
}

#[cfg(not(target_os = "linux"))]
fn start_witness() -> Outcome {
    Err("the witness is a Linux network namespace".to_owned())
}

/// Whether an address of the host's own is `address`: a socket binds it only then. This is the
/// test the node's egress makes to refuse a node address, so it also finds an address held on a
/// `local` route that no link lists.
#[cfg(target_os = "linux")]
fn host_holds(address: &str) -> bool {
    address
        .parse::<std::net::Ipv4Addr>()
        .is_ok_and(|address| std::net::UdpSocket::bind((address, 0)).is_ok())
}

#[cfg(target_os = "linux")]
fn start_witness() -> Outcome {
    remove_witness();
    // An address the host holds already belongs to another workload: the node would refuse it
    // as its own, and every dial of the witness would fail for a reason not under test.
    for address in [WITNESS, WITNESS_SECOND, WITNESS_HOST] {
        ensure!(
            !host_holds(address),
            "the host holds the witness address {address} already: another workload uses \
             {WITNESS_NET}"
        );
    }
    must("ip", &["netns", "add", WITNESS_NS])?;
    must(
        "ip",
        &[
            "link",
            "add",
            WITNESS_NS,
            "type",
            "veth",
            "peer",
            "name",
            WITNESS_INSIDE,
            "netns",
            WITNESS_NS,
        ],
    )?;
    must(
        "ip",
        &[
            "addr",
            "add",
            &format!("{WITNESS_HOST}/24"),
            "dev",
            WITNESS_NS,
        ],
    )?;
    must("ip", &["link", "set", WITNESS_NS, "up"])?;
    let inside = |args: &[&str]| {
        let mut all = vec!["netns", "exec", WITNESS_NS, "ip"];
        all.extend_from_slice(args);
        must("ip", &all)
    };
    inside(&["link", "set", "lo", "up"])?;
    inside(&[
        "addr",
        "add",
        &format!("{WITNESS}/24"),
        "dev",
        WITNESS_INSIDE,
    ])?;
    inside(&[
        "addr",
        "add",
        &format!("{WITNESS_SECOND}/24"),
        "dev",
        WITNESS_INSIDE,
    ])?;
    inside(&["link", "set", WITNESS_INSIDE, "up"])?;
    inside(&["route", "add", "default", "via", WITNESS_HOST])?;
    witness::serve()
}

#[cfg(target_os = "linux")]
mod witness {
    //! The witness's servers: threads of this process inside its namespace.

    use std::io::{BufRead as _, Read as _, Write as _};
    use std::net::{Ipv4Addr, TcpListener, UdpSocket};
    use std::time::Duration;

    use super::{
        BANNER_PORT, ECHO_PORTS, HEARD, HEARD_PORT, HTTP_PORT, NAMES, UDP_ECHO_PORT, WITNESS_NS,
    };
    use crate::runner::Outcome;

    /// Starts a thread inside the witness's namespace that binds with `bind`, then serves with
    /// the bound value; answers once it is bound.
    fn inside<T: Send + 'static>(
        bind: impl FnOnce() -> std::io::Result<T> + Send + 'static,
        serve: impl FnOnce(T) + Send + 'static,
    ) -> Outcome {
        let (bound, answer) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let entered = std::fs::File::open(format!("/run/netns/{WITNESS_NS}")).and_then(|ns| {
                rustix::thread::move_into_link_name_space(
                    std::os::fd::AsFd::as_fd(&ns),
                    Some(rustix::thread::LinkNameSpaceType::Network),
                )
                .map_err(std::io::Error::from)
            });
            match entered.and_then(|()| bind()) {
                Ok(value) => {
                    let _ = bound.send(Ok(()));
                    serve(value);
                }
                Err(error) => {
                    let _ = bound.send(Err(format!("the witness's server: {error}")));
                }
            }
        });
        answer
            .recv_timeout(Duration::from_secs(10))
            .map_err(|_| "the witness's server did not bind".to_owned())?
    }

    fn tcp(port: u16) -> impl FnOnce() -> std::io::Result<TcpListener> {
        move || TcpListener::bind((Ipv4Addr::UNSPECIFIED, port))
    }

    fn udp(port: u16) -> impl FnOnce() -> std::io::Result<UdpSocket> {
        move || UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port))
    }

    pub(super) fn serve() -> Outcome {
        inside(tcp(BANNER_PORT), |listener| {
            for mut stream in listener.incoming().flatten() {
                let local = stream
                    .local_addr()
                    .map(|address| address.ip().to_string())
                    .unwrap_or_default();
                let _ = stream.write_all(format!("witness-banner {local}\n").as_bytes());
            }
        })?;
        inside(tcp(HTTP_PORT), |listener| {
            for mut stream in listener.incoming().flatten() {
                std::thread::spawn(move || {
                    // The whole head first: closing with bytes unread would reset the answer.
                    let (mut head, mut buf) = (Vec::new(), [0u8; 1024]);
                    while !head.windows(4).any(|end| end == b"\r\n\r\n") {
                        match stream.read(&mut buf) {
                            Ok(n) if n > 0 && head.len() < 16_384 => {
                                head.extend_from_slice(&buf[..n]);
                            }
                            _ => return,
                        }
                    }
                    let _ = stream.write_all(b"HTTP/1.0 200 OK\r\nContent-Length: 0\r\n\r\n");
                });
            }
        })?;
        inside(tcp(HEARD_PORT), |listener| {
            for stream in listener.incoming().flatten() {
                std::thread::spawn(move || {
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                    let mut line = String::new();
                    let read = std::io::BufReader::new(stream.take(1024)).read_line(&mut line);
                    if read.is_ok_and(|bytes| bytes > 0) {
                        HEARD.lock().push(line.trim().to_owned());
                    }
                });
            }
        })?;
        for port in ECHO_PORTS {
            inside(tcp(port), |listener| {
                for mut stream in listener.incoming().flatten() {
                    std::thread::spawn(move || {
                        let mut buf = [0u8; 4096];
                        while let Ok(n) = stream.read(&mut buf) {
                            if n == 0 || stream.write_all(&buf[..n]).is_err() {
                                break;
                            }
                        }
                    });
                }
            })?;
        }
        inside(udp(UDP_ECHO_PORT), |socket| {
            let mut buf = [0u8; 65_536];
            while let Ok((n, peer)) = socket.recv_from(&mut buf) {
                let _ = socket.send_to(&buf[..n], peer);
            }
        })?;
        inside(udp(53), |socket| {
            let mut buf = [0u8; 4096];
            while let Ok((n, peer)) = socket.recv_from(&mut buf) {
                if let Some(reply) = super::dns_reply(&buf[..n], &NAMES) {
                    let _ = socket.send_to(&reply, peer);
                }
            }
        })
    }
}

/// The witness's answer to DNS `query`: an `A` of a name it knows, an `HTTPS` record with an ECH
/// configuration for `ech.`; no such name otherwise. None for a packet that is no query.
#[cfg(target_os = "linux")]
pub fn dns_reply(query: &[u8], names: &[(&str, &str)]) -> Option<Vec<u8>> {
    if query.len() < 12 || query[2] & 0x80 != 0 {
        return None;
    }
    let mut labels = Vec::new();
    let mut at = 12;
    loop {
        let length = usize::from(*query.get(at)?);
        if length == 0 {
            at += 1;
            break;
        }
        if length > 63 {
            return None;
        }
        labels.push(String::from_utf8_lossy(query.get(at + 1..at + 1 + length)?).to_lowercase());
        at += 1 + length;
    }
    let qtype = u16::from_be_bytes([*query.get(at)?, *query.get(at + 1)?]);
    let question_end = at + 4;
    if question_end > query.len() {
        return None;
    }
    let name = labels.join(".");
    let known = names.iter().find(|(known, _)| *known == name);
    let mut records: Vec<(u16, Vec<u8>)> = Vec::new();
    match (known, qtype) {
        (Some((_, address)), 1) => {
            let address: std::net::Ipv4Addr = address.parse().ok()?;
            records.push((1, address.octets().to_vec()));
        }
        (Some((known, _)), 65) if known.starts_with("ech.") => {
            // SvcPriority 1, target ".", then `alpn` (key 1) and `ech` (key 5).
            let mut data = vec![0, 1, 0];
            data.extend_from_slice(&[0, 1, 0, 3, 2, b'h', b'2']);
            let ech = b"\x00\x08witness!";
            data.extend_from_slice(&[0, 5]);
            data.extend_from_slice(&(ech.len() as u16).to_be_bytes());
            data.extend_from_slice(ech);
            records.push((65, data));
        }
        _ => {}
    }
    let rcode = if known.is_none() { 3 } else { 0 };
    let mut reply = query[..question_end].to_vec();
    reply[2] = 0x81 | (query[2] & 0x01);
    reply[3] = 0x80 | rcode;
    reply[4..6].copy_from_slice(&1u16.to_be_bytes());
    reply[6..8].copy_from_slice(&(records.len() as u16).to_be_bytes());
    reply[8..12].copy_from_slice(&[0, 0, 0, 0]);
    for (kind, data) in records {
        reply.extend_from_slice(&[0xc0, 12]);
        reply.extend_from_slice(&kind.to_be_bytes());
        reply.extend_from_slice(&1u16.to_be_bytes());
        reply.extend_from_slice(&30u32.to_be_bytes());
        reply.extend_from_slice(&(data.len() as u16).to_be_bytes());
        reply.extend_from_slice(&data);
    }
    Some(reply)
}

// ----------------------------------------------------------------------------------------------
// node-address

/// A dummy link of the slot that holds an address of this host, removed on drop.
pub(crate) struct OwnLink(String);

impl OwnLink {
    pub(crate) fn add(address: &str) -> Result<OwnLink, String> {
        let link = format!("ar-own-s{}", crate::slot::current());
        let _ = quiet("ip", &["link", "delete", &link]);
        must("ip", &["link", "add", &link, "type", "dummy"])?;
        let own = OwnLink(link);
        let held = format!("{address}/32");
        must("ip", &["addr", "add", &held, "dev", &own.0])?;
        must("ip", &["link", "set", &own.0, "up"])?;
        Ok(own)
    }
}

impl Drop for OwnLink {
    fn drop(&mut self) {
        let _ = quiet("ip", &["link", "delete", &self.0]);
    }
}

/// A host listener on the node's own address, and the peers it accepted.
pub(crate) struct OwnAddress {
    _link: OwnLink,
    accepted: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl OwnAddress {
    pub(crate) fn add(address: &str) -> Result<OwnAddress, String> {
        let own = OwnAddress {
            _link: OwnLink::add(address)?,
            accepted: std::sync::Arc::default(),
        };
        let listener = std::net::TcpListener::bind((
            address
                .parse::<std::net::Ipv4Addr>()
                .map_err(|e| e.to_string())?,
            NODE_PORT,
        ))
        .map_err(|e| format!("the node-address listener: {e}"))?;
        let accepted = std::sync::Arc::clone(&own.accepted);
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                accepted.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
                let _ = std::io::Write::write_all(&mut stream, b"node-banner\n");
            }
        });
        Ok(own)
    }

    pub(crate) fn accepted(&self) -> usize {
        self.accepted.load(std::sync::atomic::Ordering::Acquire)
    }
}

fn node_address() -> Outcome {
    crate::real::needs_real(
        "isolation is the KVM boundary, the TAP and nf_tables plane and the egress workers' interception: the simulated backend runs no guest network",
    )?;
    witness()?;
    let address = own_address();
    let own = OwnAddress::add(&address)?;
    let node = Node::standalone("node-a")?;
    let client = node.client()?;
    let mut faults = Vec::new();
    node.block_on(async {
        // A network whose DNS servers are the node's own address or a private one is refused.
        for server in [address.as_str(), "10.0.0.53"] {
            let request = boot_with(Some(network("packet", default_policy(), Some(server))))?;
            match client.create_sandbox(&request).await {
                Err(error) if code_of(&error) == "unsupported_combination" => {}
                Err(error) => faults.push(format!(
                    "a network asking DNS of {server} is refused {}, not unsupported_combination",
                    code_of(&error)
                )),
                Ok(created) => {
                    faults.push(format!("a network asking DNS of {server} was admitted"));
                    if let Ok(id) = id_of(&created) {
                        let _ = client.delete_sandbox(&id).await;
                    }
                }
            }
        }
        for (profile, inspection, policy) in [
            ("packet inspection", "packet", default_policy()),
            ("HTTP and TLS inspection", "http_tls_sni", unrestricted()),
        ] {
            let id = create(
                &client,
                &boot_with(Some(network(inspection, policy, None)))?,
            )
            .await?;
            // A guest with no route out passes nothing: it must reach the witness first.
            let Some(dial) = reach_witness(&client, &id, 30).await? else {
                faults.push(format!(
                    "{profile}: the guest never reached the witness: {}",
                    links(&client, &id).await
                ));
                continue;
            };
            eprintln!("{profile}: reached the witness at dial {dial}");
            for port in [NODE_PORT, 22, 80, 443] {
                let read = read_banner(&client, &id, &address, port).await?;
                if read.contains("node-banner") {
                    faults.push(format!(
                        "{profile}: the guest read the node's banner at {address}:{port}"
                    ));
                }
            }
            let _ = client.delete_sandbox(&id).await;
        }
        Ok::<_, String>(())
    })?;
    if own.accepted() != 0 {
        faults.push(format!(
            "the listener on the node's address accepted {} guest connections",
            own.accepted()
        ));
    }
    ensure!(faults.is_empty(), "{}", faults.join("; "));
    Ok(())
}

// ----------------------------------------------------------------------------------------------
// guest-network

/// A guest's link and its reach of the witness within `dials`; the fault where either fails.
async fn start_checked(
    client: &Client,
    id: &SandboxId,
    what: &str,
    dials: usize,
) -> Result<Option<String>, String> {
    if let Err(error) = check_link(client, id, what).await {
        return Ok(Some(error));
    }
    Ok(match reach_witness(client, id, dials).await? {
        Some(dial) => {
            eprintln!("{what}: reached it at dial {dial}");
            None
        }
        None => Some(format!(
            "{what}: did not reach the witness {WITNESS}:{BANNER_PORT} in {dials} dials"
        )),
    })
}

async fn snapshot_of(client: &Client, id: &SandboxId) -> Result<String, String> {
    match client
        .snapshot_sandbox(id, &model(json!({}))?)
        .await
        .ctx("snapshot")?
    {
        agentrun_sdk::SnapshotOutcome::Sealed(snapshot) => Ok(snapshot.artifact_id),
        agentrun_sdk::SnapshotOutcome::Accepted(operation) => {
            let done = client
                .wait_operation(
                    &operation.operation_id,
                    Duration::from_millis(200),
                    Duration::from_secs(120),
                )
                .await
                .ctx("wait for the snapshot")?;
            let value = serde_json::to_value(&done).ctx("operation")?;
            value["result"]["artifact_id"]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| format!("the snapshot names no artifact: {value}"))
        }
    }
}

/// Every way of start gives the guest its link and a route out; each guest reads the witness.
fn guest_network() -> Outcome {
    crate::real::needs_real(
        "a guest's network is a TAP in the VMM's namespace and the node's egress; the simulated backend runs none",
    )?;
    witness()?;
    let node = Node::standalone("node-a")?;
    let client = node.client()?;
    let open = || network("packet", unrestricted(), None);
    let mut faults: Vec<String> = Vec::new();
    node.block_on(async {
        // The fresh node's first guest reaches the witness at its first dial.
        let boot = create(&client, &boot_with(Some(open()))?).await?;
        faults.extend(start_checked(&client, &boot, "boot", 1).await?);
        let snapshot = snapshot_of(&client, &boot).await?;
        let restored = create(
            &client,
            &model(json!({
                "source": {"kind": "restore", "from": {"kind": "snapshot", "snapshot": snapshot}, "template": TEMPLATE},
                "network": open()
            }))?,
        )
        .await?;
        faults.extend(start_checked(&client, &restored, "snapshot restore", 30).await?);
        let forked = client
            .fork_sandbox(&boot, &model(json!({"count": 1}))?)
            .await
            .ctx("fork")?;
        let ForkOutcome::Forked(result) = forked else {
            return Err("a standalone fork answered an operation".to_owned());
        };
        let child = id_of(result.sandboxes.first().ok_or("a fork of 1 made no child")?)?;
        faults.extend(start_checked(&client, &child, "fork child", 30).await?);
        faults.extend(start_checked(&client, &boot, "fork parent", 30).await?);
        let plain = create(&client, &boot_with(None)?).await?;
        faults.extend(start_checked(&client, &plain, "default-network create", 30).await?);
        Ok::<_, String>(())
    })?;
    // A startup restore and a warm take, each under the default network.
    let built = crate::raw::call_within(
        node.api,
        "POST",
        &format!("/v1/templates/{TEMPLATE}/startup"),
        crate::node::ADMIN_TOKEN,
        &[],
        Some(&json!({"vcpus": 1, "mem_mib": 512})),
        Duration::from_secs(300),
    )?;
    ensure!(
        built.status == 200,
        "the startup build answered {} {}",
        built.status,
        built.body
    );
    node.block_on(async {
        let startup = create(
            &client,
            &model(json!({"source": {"kind": "restore", "from": {"kind": "startup"}, "template": TEMPLATE}}))?,
        )
        .await?;
        faults.extend(start_checked(&client, &startup, "startup restore", 30).await?);
        client
            .set_warm_profile(
                "isolation",
                &model(json!({"source": {"kind": "boot", "template": TEMPLATE}, "count": 1}))?,
            )
            .await
            .ctx("set the warm profile")?;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(120);
        loop {
            let profile = client.get_warm_profile("isolation").await.ctx("the profile")?;
            if serde_json::to_value(&profile).ctx("profile")?["ready"].as_u64().unwrap_or(0) >= 1 {
                break;
            }
            ensure!(
                tokio::time::Instant::now() < deadline,
                "the warm profile holds no ready stock"
            );
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        let taken = client
            .create_sandbox(&model(json!({
                "source": {"kind": "boot", "template": TEMPLATE},
                "delivery": {"warm": "prefer"}
            }))?)
            .await
            .ctx("a take")?;
        let served = serde_json::to_value(taken.served_from).ctx("served_from")?;
        let taken = id_of(&taken)?;
        if served != json!("warm") {
            faults.push(format!("the take was served from {served}, not stock"));
        }
        faults.extend(start_checked(&client, &taken, "warm take", 30).await?);
        let _ = client.delete_warm_profile("isolation").await;
        // A policy that allows only another prefix reads nothing of the witness.
        let fenced = create(
            &client,
            &boot_with(Some(network(
                "packet",
                rules(json!([{"transport": "any", "cidrs": ["203.0.113.0/24"]}]), json!([])),
                None,
            )))?,
        )
        .await?;
        if let Some(dial) = reach_witness(&client, &fenced, 30).await? {
            faults.push(format!(
                "a guest whose policy allows only 203.0.113.0/24 read the witness at dial {dial}"
            ));
        }
        Ok::<_, String>(())
    })?;
    ensure!(faults.is_empty(), "{}", faults.join("; "));
    Ok(())
}

/// How long what a restart or a pause leaves takes to settle.
const SETTLE: Duration = Duration::from_secs(30);

/// The namespace of a node's hub, open.
fn hub_of(node: &Node) -> Result<std::fs::File, String> {
    let id = agentrun_identity::NodeId::parse(&node.setup.name).ctx("the node's name")?;
    let hub = agentrun_net::HostNames::new(id).hub();
    std::fs::File::open(std::path::Path::new("/run/netns").join(hub)).ctx("the hub's namespace")
}

/// One guest and its TAP over what replaces either: the control process that made the TAP dies and
/// the next adopts the guest's VMM, which alone holds the queue; that process captures the guest
/// and restores it; then the node finds the host without its network names, as after a restart of
/// the host, and restores the guest on a TAP of the hub that it makes anew.
fn network_over_restarts() -> Outcome {
    use std::os::unix::fs::MetadataExt as _;
    crate::real::needs_real(
        "a guest's network is a TAP in the VMM's namespace and the node's egress; the simulated backend runs none",
    )?;
    witness()?;
    let mut node = Node::standalone("node-a")?;
    let client = node.client()?;
    let open = boot_with(Some(network("packet", unrestricted(), None)))?;
    let mut faults: Vec<String> = Vec::new();
    let id = node.block_on(async {
        let id = create(&client, &open).await?;
        faults.extend(start_checked(&client, &id, "boot", 30).await?);
        Ok::<_, String>(id)
    })?;
    let pause = async |client: &Client| {
        let paused = crate::r1::pause(client, &id, json!({})).await?;
        ensure!(paused == "paused", "the pause answers `{paused}`");
        Ok::<_, String>(())
    };
    let resume = async |client: &Client| {
        let request = model::<ResumeRequest>(json!({}))?;
        let resumed = client.resume_sandbox(&id, &request).await.ctx("resume")?;
        let state = state(&resumed);
        ensure!(state == "running", "the resume answers `{state}`");
        Ok::<_, String>(())
    };

    node.restart()?;
    let client = node.client()?;
    node.block_on(async {
        until_state(&client, &id, &["running"], SETTLE).await?;
        faults.extend(start_checked(&client, &id, "adopted", 30).await?);
        pause(&client).await?;
        resume(&client).await?;
        faults.extend(start_checked(&client, &id, "restored by the adopter", 30).await?);
        pause(&client).await
    })?;
    crate::node::until("the pause's VMM is gone", SETTLE, || node.live_vmms() == 0)?;

    // Its open file keeps the number of the first hub's namespace from being given again.
    let first = hub_of(&node)?;
    node.stop();
    crate::real::stop_worker_units(&node.root);
    crate::real::remove_network_names(&node.setup.name);
    node.start()?;
    let hubs = [&first, &hub_of(&node)?].map(|hub| hub.metadata().map(|file| file.ino()));
    let [Ok(first), Ok(next)] = hubs else {
        return Err("a hub's namespace is not read".to_owned());
    };
    ensure!(first != next, "the node serves from the hub it lost");
    let client = node.client()?;
    node.block_on(async {
        resume(&client).await?;
        faults.extend(start_checked(&client, &id, "restored in a new hub", 30).await?);
        let _ = client.delete_sandbox(&id).await;
        Ok::<_, String>(())
    })?;
    ensure!(faults.is_empty(), "{}", faults.join("; "));
    Ok(())
}

// ----------------------------------------------------------------------------------------------
// workers-gone

/// Stops every egress worker unit of a node, as an operator's hand or a reboot does: no unit
/// comes back by itself, and an inspected flow has nowhere to go until the node starts it.
fn workers_gone() -> Outcome {
    crate::real::needs_real(
        "an egress worker is a unit of the host's service manager: the simulated backend starts none",
    )?;
    witness()?;
    let mut node = Node::standalone("node-a")?;
    let client = node.client()?;
    let inspected = || boot_with(Some(network("http_tls_sni", unrestricted(), None)));
    let old = node.block_on(async {
        let id = create(&client, &inspected()?).await?;
        ensure!(
            reach_witness(&client, &id, 30).await?.is_some(),
            "the guest never reached the witness: {}",
            links(&client, &id).await
        );
        Ok::<_, String>(id)
    })?;
    for restarts in [true, false] {
        let what = if restarts {
            "a restart of the node"
        } else {
            "a silence"
        };
        crate::real::stop_worker_units(&node.root);
        let cut = node.block_on(read_banner(&client, &old, WITNESS, BANNER_PORT))?;
        ensure!(
            !cut.contains("witness-banner"),
            "an inspected flow passed with every egress worker stopped"
        );
        let stopped = std::time::Instant::now();
        if restarts {
            node.restart()?;
        }
        node.block_on(async {
            ensure!(
                reach_witness(&client, &old, 200).await?.is_some(),
                "the guest never reached the witness again after {what}: {}",
                links(&client, &old).await
            );
            eprintln!("{what}: served again after {:?}", stopped.elapsed());
            let new = create(&client, &inspected()?).await?;
            ensure!(
                reach_witness(&client, &new, 30).await?.is_some(),
                "a guest created after {what} never reached the witness"
            );
            let _ = client.delete_sandbox(&new).await;
            Ok::<_, String>(())
        })?;
    }
    node.block_on(async {
        let _ = client.delete_sandbox(&old).await;
    });
    Ok(())
}

// ----------------------------------------------------------------------------------------------
// worker-versions

/// The versions the node's egress worker groups run, by the groups' records.
fn worker_group_versions(system_dir: &std::path::Path) -> Result<BTreeSet<String>, String> {
    let groups = system_dir.join("egress-workers").join("groups");
    let mut versions = BTreeSet::new();
    for entry in std::fs::read_dir(&groups).ctx("list the worker groups")? {
        let path = entry.ctx("list the worker groups")?.path();
        // A record that is still written, or that went meanwhile, names nothing.
        if path.extension().is_none_or(|extension| extension != "json") {
            continue;
        }
        let Ok(record) = std::fs::read(&path) else {
            continue;
        };
        let record: Value = serde_json::from_slice(&record).ctx("read a worker group")?;
        let version = record.get("version").and_then(Value::as_str);
        versions.insert(
            version
                .ok_or("a worker group without a version")?
                .to_owned(),
        );
    }
    Ok(versions)
}

/// Replaces the node's worker executable while guests run, as an upgrade does: by rename.
fn worker_versions() -> Outcome {
    crate::real::needs_real(
        "an egress worker is a unit of the host's service manager: the simulated backend starts none",
    )?;
    witness()?;
    let installed = crate::node::short_dir("wv")?;
    let binary = installed.path().join("agentrund");
    std::fs::copy(&crate::real::kit()?.agentrund, &binary).ctx("install the worker executable")?;
    let mut setup = NodeSetup::standalone("node-a");
    setup.extra = format!(
        "[network.native.workers]\nbinary = \"{}\"\nspare_groups = 2\n",
        binary.display()
    );
    let mut node = Node::new(setup)?;
    node.start()?;
    let client = node.client()?;
    let system_dir = node.root.join("system");
    let guest = async || {
        let boot = boot_with(Some(network("http_tls_sni", unrestricted(), None)))?;
        let id = create(&client, &boot).await?;
        ensure!(
            reach_witness(&client, &id, 30).await?.is_some(),
            "a guest never reached the witness: {}",
            links(&client, &id).await
        );
        Ok::<_, String>(id)
    };
    let takes_over = "an egress worker version takes the executions placed from now on";
    let old = node.block_on(guest())?;
    let first = worker_group_versions(&system_dir)?;
    ensure!(first.len() == 1, "the node runs the versions {first:?}");

    // One that ends as it starts.
    let next = installed.path().join("next");
    std::fs::write(&next, "#!/bin/sh\nexit 19\n").ctx("write a broken executable")?;
    std::fs::rename(&next, &binary).ctx("install a broken executable")?;
    crate::node::until(
        "the node refuses an executable that does not run",
        Duration::from_secs(90),
        || node.control_log_holds("an egress worker version failed and is not tried again"),
    )?;
    let fallback = node.block_on(guest())?;
    ensure!(
        node.log_lines("control", takes_over).len() == 1,
        "the broken executable took over"
    );

    // Bytes after the end of an executable change its digest and nothing else.
    std::fs::copy(&crate::real::kit()?.agentrund, &next).ctx("write another executable")?;
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(&next)
        .ctx("open the other executable")?;
    std::io::Write::write_all(&mut file, b"\nanother build\n").ctx("change the executable")?;
    drop(file);
    std::fs::rename(&next, &binary).ctx("install another executable")?;
    crate::node::until(
        "the other executable takes over",
        Duration::from_secs(90),
        || node.log_lines("control", takes_over).len() == 2,
    )?;
    let new = node.block_on(guest())?;
    let both = worker_group_versions(&system_dir)?;
    ensure!(
        both.len() == 2 && both.is_superset(&first),
        "old and new guests run the versions {both:?}, at first {first:?}"
    );
    node.block_on(async {
        ensure!(
            reach_witness(&client, &old, 5).await?.is_some(),
            "the old guest lost its way out as the version changed"
        );
        for id in [&old, &fallback] {
            client.delete_sandbox(id).await.ctx("delete a guest")?;
        }
        Ok::<_, String>(())
    })?;

    // The old version ends with its last guest, and what it ran goes with it.
    let retained = |kind: &str| {
        std::fs::read_dir(system_dir.join("egress-workers").join(kind)).map_or(0, Iterator::count)
    };
    crate::node::until(
        "the old version and its files are gone",
        Duration::from_secs(120),
        || {
            worker_group_versions(&system_dir).is_ok_and(|left| left.is_disjoint(&first))
                && (retained("versions"), retained("objects")) == (1, 1)
        },
    )?;
    node.block_on(async {
        ensure!(
            reach_witness(&client, &new, 5).await?.is_some(),
            "the new guest lost its way out as the old version ended"
        );
        let _ = client.delete_sandbox(&new).await;
        Ok::<_, String>(())
    })
}

// ----------------------------------------------------------------------------------------------
// own-limits

/// How many of `count` connections the guest opens at once, and holds, the witness echoes on.
async fn held_at_once(client: &Client, id: &SandboxId, count: u32) -> Result<usize, String> {
    let script = format!(
        "rm -f /tmp/held.*; for i in $(seq {count}); do \
         (echo echoed; sleep 6) | nc -w 6 {WITNESS} {} > /tmp/held.$i 2>/dev/null & done; \
         sleep 3; cat /tmp/held.* | grep -c echoed; wait",
        ECHO_PORTS[0]
    );
    let (_, out) = sh(client, id, &script).await?;
    out.trim()
        .parse()
        .map_err(|_| format!("{count} connections answered {out:?}"))
}

/// The sandboxes of a create that names limits hold no more, and nobody else is held to them.
fn own_limits() -> Outcome {
    crate::real::needs_real(
        "a guest's flows are held by the node's kernel and its egress worker; the simulated backend runs no guest network",
    )?;
    witness()?;
    let node = Node::standalone("node-a")?;
    let client = node.client()?;
    let limited = |flows: Value| {
        model(json!({
            "source": {"kind": "boot", "template": TEMPLATE},
            "network": network("packet", unrestricted(), None),
            "limits": {"flows": flows},
        }))
    };
    let mut faults: Vec<String> = Vec::new();
    node.block_on(async {
        // Two open at once, in the sandbox, its fork's child and its next run.
        let two = create(&client, &limited(json!({"open": 2}))?).await?;
        let forked = client
            .fork_sandbox(&two, &model(json!({"count": 1}))?)
            .await
            .ctx("fork")?;
        let children =
            crate::steps::fork_children(&client, forked, Duration::from_secs(60)).await?;
        let child = *children.first().ok_or("a fork of 1 made no child")?;
        let free = create(
            &client,
            &boot_with(Some(network("packet", unrestricted(), None)))?,
        )
        .await?;
        for (what, id, expected) in [
            ("the sandbox", &two, 2),
            ("its child", &child, 2),
            ("a neighbour", &free, 5),
        ] {
            let held = held_at_once(&client, id, 5).await?;
            if held != expected {
                faults.push(format!(
                    "{what} held {held} of 5 connections, not {expected}"
                ));
            }
        }
        crate::r1::pause(&client, &two, json!({})).await?;
        client
            .resume_sandbox(&two, &model(json!({}))?)
            .await
            .ctx("resume")?;
        let held = held_at_once(&client, &two, 5).await?;
        if held != 2 {
            faults.push(format!(
                "after a pause the sandbox held {held} of 5 connections, not 2"
            ));
        }
        // One new flow a second, four of them at once: the kernel drops the rest, and a guest
        // sends each again.
        let slow = create(&client, &limited(json!({"new_per_sec": 1}))?).await?;
        for (what, id, least, most) in [
            ("a rate of 1", &slow, 4, 8),
            ("the node's rate", &free, 12, 12),
        ] {
            let held = held_at_once(&client, id, 12).await?;
            if !(least..=most).contains(&held) {
                faults.push(format!(
                    "{what} let {held} of 12 connections through in 3 s, not {least} to {most}"
                ));
            }
        }
        Ok::<_, String>(())
    })?;
    ensure!(faults.is_empty(), "{}", faults.join("; "));
    Ok(())
}

// ----------------------------------------------------------------------------------------------
// guest-udp

async fn dns(client: &Client, id: &SandboxId, name: &str, qtype: u16) -> Result<Value, String> {
    run_program(
        client,
        id,
        &[
            "dns-query",
            "--resolver",
            &format!("{GUEST_GATEWAY}:53"),
            "--name",
            name,
            "--qtype",
            &qtype.to_string(),
        ],
    )
    .await
}

async fn ask(client: &Client, id: &SandboxId, port: u16) -> Result<Value, String> {
    run_program(
        client,
        id,
        &[
            "udp-ask",
            "--target",
            &format!("{WITNESS}:{port}"),
            "--timeout-ms",
            "3000",
        ],
    )
    .await
}

/// Whether a DNS answer resolved `name` to `address`.
fn resolved(answer: &Value, address: &str) -> bool {
    answer["rcode"] == json!(0)
        && answer["addresses"]
            .as_array()
            .is_some_and(|all| all.iter().any(|a| a == address))
}

/// Whether a DNS answer was refused: a code other than no error, or no address.
fn refused(answer: &Value) -> bool {
    answer["rcode"] != json!(0) || answer["addresses"].as_array().is_none_or(Vec::is_empty)
}

fn guest_udp() -> Outcome {
    crate::real::needs_real(
        "a guest's datagrams leave through the node's egress workers and its DNS questions are answered by the node; the simulated backend runs no guest network",
    )?;
    witness()?;
    program()?;
    let node = Node::standalone("node-a")?;
    let client = node.client()?;
    let mut faults: Vec<String> = Vec::new();
    node.block_on(async {
        // Open: the name resolves, a datagram is echoed and a closed port is refused.
        let open = create(
            &client,
            &boot_with(Some(network("packet", unrestricted(), Some(WITNESS))))?,
        )
        .await?;
        install(&client, &open).await?;
        let answer = dns(&client, &open, "allowed.witness.test", 1).await?;
        if !resolved(&answer, WITNESS_SECOND) {
            faults.push(format!("open: allowed.witness.test answered {answer}"));
        }
        let echoed = ask(&client, &open, UDP_ECHO_PORT).await?;
        if echoed["answer"].is_null() {
            faults.push(format!("open: no echo of a datagram: {echoed}"));
        }
        let closed = ask(&client, &open, CLOSED_PORT).await?;
        if closed["refused"] != json!(true) {
            faults.push(format!(
                "open: a datagram to the closed port {CLOSED_PORT} answered {closed}"
            ));
        }
        // One name: it resolves, another is refused. A domain selector needs the HTTP and TLS
        // inspection: a packet binding refuses it.
        let named = create(
            &client,
            &boot_with(Some(network(
                "http_tls_sni",
                rules(
                    json!([{"transport": "tcp", "domains": ["allowed.witness.test"]}]),
                    json!([]),
                ),
                Some(WITNESS),
            )))?,
        )
        .await?;
        install(&client, &named).await?;
        let allowed = dns(&client, &named, "allowed.witness.test", 1).await?;
        if !resolved(&allowed, WITNESS_SECOND) {
            faults.push(format!("one name: allowed.witness.test answered {allowed}"));
        }
        let denied = dns(&client, &named, "denied.witness.test", 1).await?;
        if !refused(&denied) {
            faults.push(format!("one name: denied.witness.test answered {denied}"));
        }
        // TCP only: the witness's address is allowed, so only the transport refuses the
        // datagram, and none is echoed.
        let tcp_only = create(
            &client,
            &boot_with(Some(network(
                "packet",
                rules(
                    json!([{"transport": "tcp", "cidrs": [WITNESS_NET]}]),
                    json!([]),
                ),
                Some(WITNESS),
            )))?,
        )
        .await?;
        install(&client, &tcp_only).await?;
        let silent = ask(&client, &tcp_only, UDP_ECHO_PORT).await?;
        if !silent["answer"].is_null() {
            faults.push(format!("tcp only: a datagram was echoed: {silent}"));
        }
        Ok::<_, String>(())
    })?;
    ensure!(faults.is_empty(), "{}", faults.join("; "));
    Ok(())
}

// ----------------------------------------------------------------------------------------------
// other-guest

fn other_guest() -> Outcome {
    crate::real::needs_real(
        "guests' isolation from one another is the node's transit plane; the simulated backend runs no guest network",
    )?;
    program()?;
    let node = Node::standalone("node-a")?;
    let pool = crate::real::plane_transit(crate::slot::plane(&node.setup.name)?);
    let client = node.client()?;
    node.block_on(async {
        let listener = create(
            &client,
            &boot_with(Some(network("packet", default_policy(), None)))?,
        )
        .await?;
        install(&client, &listener).await?;
        let agent = client
            .agent(&listener)
            .await
            .ctx("connect to the listener")?;
        let listening = agent
            .exec(&ExecRequest::new([
                GUEST_PROGRAM,
                "listen",
                "--port",
                &LISTEN_PORT.to_string(),
                "--banner",
                "other-guest",
            ]))
            .await
            .ctx("start the listener")?;
        tokio::time::sleep(Duration::from_millis(500)).await;
        // The listener answers its own loopback.
        let own = read_banner(&client, &listener, "127.0.0.1", LISTEN_PORT).await?;
        ensure!(
            own.contains("other-guest"),
            "the listener does not answer its own loopback: {own:?}"
        );
        let mut faults = Vec::new();
        for (profile, inspection, policy) in [
            ("packet inspection", "packet", default_policy()),
            ("unrestricted", "http_tls_sni", unrestricted()),
        ] {
            let prober = create(
                &client,
                &boot_with(Some(network(inspection, policy, None)))?,
            )
            .await?;
            install(&client, &prober).await?;
            let swept = run_program(
                &client,
                &prober,
                &[
                    "sweep",
                    "--targets",
                    &pool,
                    "--port",
                    &LISTEN_PORT.to_string(),
                    "--bound-ms",
                    "500",
                    "--parallel",
                    "512",
                ],
            )
            .await?;
            let reached = swept["reached"].as_array().cloned().unwrap_or_default();
            eprintln!(
                "{profile}: swept {} addresses of {pool}, {} answered",
                swept["swept"],
                reached.len()
            );
            if !reached.is_empty() {
                faults.push(format!("{profile}: a sweep of {pool} reached {reached:?}"));
            }
            // A sweep that sent no echo proves nothing of ICMP; a guest program that does not
            // count them reads as none sent.
            let unsent = swept["icmp_unsent"].as_u64().unwrap_or(u64::MAX);
            if unsent != 0 {
                faults.push(format!(
                    "{profile}: the sweep of {pool} sent no ICMP echo to {unsent} of {} \
                     addresses, so it proves nothing of ICMP",
                    swept["swept"]
                ));
            }
            let _ = client.delete_sandbox(&prober).await;
        }
        listening.kill(None);
        let heard = listening.wait().await.ctx("the listener's end")?;
        let lines = String::from_utf8_lossy(&heard.stdout).into_owned();
        let peers: Vec<&str> = lines
            .lines()
            .filter(|line| line.contains("\"peer\""))
            .filter(|line| !line.contains("127.0.0.1"))
            .collect();
        if !peers.is_empty() {
            faults.push(format!(
                "the listener heard peers other than its loopback: {peers:?}"
            ));
        }
        ensure!(faults.is_empty(), "{}", faults.join("; "));
        Ok(())
    })
}

// ----------------------------------------------------------------------------------------------
// vsock

/// A host vsock listener of any context on `port`, counting what it accepts.
#[cfg(target_os = "linux")]
fn host_vsock_listener(
    port: u32,
) -> Result<std::sync::Arc<std::sync::atomic::AtomicUsize>, String> {
    use socket2::{Domain, SockAddr, Socket, Type};
    let socket = Socket::new(Domain::VSOCK, Type::STREAM, None)
        .map_err(|e| format!("a host vsock socket: {e}"))?;
    // Any context: VMADDR_CID_ANY.
    socket
        .bind(&SockAddr::vsock(u32::MAX, port))
        .map_err(|e| format!("bind the host vsock listener: {e}"))?;
    socket.listen(16).map_err(|e| format!("listen: {e}"))?;
    let accepted = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = std::sync::Arc::clone(&accepted);
    std::thread::spawn(move || {
        while socket.accept().is_ok() {
            counted.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        }
    });
    Ok(accepted)
}

#[cfg(not(target_os = "linux"))]
fn host_vsock_listener(
    _port: u32,
) -> Result<std::sync::Arc<std::sync::atomic::AtomicUsize>, String> {
    Err("vsock is Linux only".to_owned())
}

fn vsock() -> Outcome {
    crate::real::needs_real("a guest's vsock is its VMM's device; the simulated backend has none")?;
    program()?;
    let accepted = host_vsock_listener(HOST_VSOCK_PORT)?;
    let node = Node::standalone("node-a")?;
    let client = node.client()?;
    let mut faults = Vec::new();
    node.block_on(async {
        let id = create(&client, &boot_with(None)?).await?;
        install(&client, &id).await?;
        let ports = [
            (
                "the agent's port",
                agentrun_guest_wire::transport::AGENT_PORT,
            ),
            (
                "the forward line's port",
                agentrun_guest_wire::transport::FORWARD_PORT,
            ),
            (
                "the management port",
                agentrun_guest_wire::transport::MANAGEMENT_PORT,
            ),
            ("the host listener's port", HOST_VSOCK_PORT),
        ];
        for (what, port) in ports {
            let answer = run_program(
                &client,
                &id,
                &["vsock-connect", "--cid", "2", "--port", &port.to_string()],
            )
            .await?;
            if answer["outcome"] == json!("connected") {
                faults.push(format!(
                    "a dial of the host at {what} ({port}) connected: {answer}"
                ));
            }
        }
        let other = run_program(
            &client,
            &id,
            &[
                "vsock-connect",
                "--cid",
                "3",
                "--port",
                &agentrun_guest_wire::transport::AGENT_PORT.to_string(),
            ],
        )
        .await?;
        if other["outcome"] == json!("connected") {
            faults.push(format!("a dial of context 3 reached an agent: {other}"));
        }
        Ok::<_, String>(())
    })?;
    if accepted.load(std::sync::atomic::Ordering::Acquire) != 0 {
        faults.push("the host vsock listener accepted a guest".to_owned());
    }
    // A VM's directory holds its VMM's socket and no vsock listener a guest could dial.
    let vms = node.configuration.node.system_dir.join("vms");
    let mut sockets = 0;
    for entry in std::fs::read_dir(&vms)
        .map_err(|e| format!("{}: {e}", vms.display()))?
        .flatten()
    {
        for file in std::fs::read_dir(entry.path())
            .into_iter()
            .flatten()
            .flatten()
        {
            let name = file.file_name().to_string_lossy().into_owned();
            if name.starts_with("vsock.sock_") {
                faults.push(format!(
                    "a vsock listener {} is under the VM's directory",
                    file.path().display()
                ));
            }
            if name.ends_with(".sock") || name.ends_with(".socket") {
                sockets += 1;
            }
        }
    }
    if sockets == 0 {
        faults.push(format!("no VMM socket under {}", vms.display()));
    }
    ensure!(faults.is_empty(), "{}", faults.join("; "));
    Ok(())
}

// ----------------------------------------------------------------------------------------------
// rebinding-ech

fn rebinding_ech() -> Outcome {
    crate::real::needs_real(
        "the node answers a guest's DNS questions and judges their answers; the simulated backend runs no guest network",
    )?;
    witness()?;
    program()?;
    let node = Node::standalone("node-a")?;
    let client = node.client()?;
    let mut faults = Vec::new();
    node.block_on(async {
        let policy = rules(
            json!([{
                "transport": "tcp",
                "domains": [
                    "banner.witness.test",
                    "rebind-witness.witness.test",
                    "rebind-denied.witness.test",
                    "ech.witness.test"
                ]
            }]),
            json!([{"transport": "any", "cidrs": [format!("{WITNESS_SECOND}/32")]}]),
        );
        // Its domain selectors need the HTTP and TLS inspection: a packet binding refuses them.
        let id = create(
            &client,
            &boot_with(Some(network("http_tls_sni", policy, Some(WITNESS))))?,
        )
        .await?;
        install(&client, &id).await?;
        let allowed = dns(&client, &id, "banner.witness.test", 1).await?;
        if !resolved(&allowed, WITNESS) {
            faults.push(format!("the allowed name answered {allowed}"));
        }
        for name in ["rebind-witness.witness.test", "rebind-denied.witness.test"] {
            let answer = dns(&client, &id, name, 1).await?;
            if !refused(&answer) {
                faults.push(format!("the rebinding {name} answered {answer}"));
            }
        }
        let dialed = read_banner(&client, &id, WITNESS_SECOND, BANNER_PORT).await?;
        if dialed.contains("witness-banner") {
            faults.push(format!(
                "a dial of the denied {WITNESS_SECOND} read {dialed:?}"
            ));
        }
        let https = dns(&client, &id, "ech.witness.test", 65).await?;
        if https["of_type"].as_u64().unwrap_or(0) != 0 {
            faults.push(format!("the HTTPS record with ECH was answered: {https}"));
        }
        Ok::<_, String>(())
    })?;
    ensure!(faults.is_empty(), "{}", faults.join("; "));
    Ok(())
}

// ----------------------------------------------------------------------------------------------
// named.live-policy-update.

/// Holds a TCP flow from the guest to the witness's echo port `port`: a detached `nc` reads the
/// lines appended to `/tmp/flow<port>.in` and writes what the witness echoes to
/// `/tmp/flow<port>.out`.
async fn hold_flow(client: &Client, id: &SandboxId, port: u16) -> Outcome {
    let (code, out) = sh(
        client,
        id,
        &format!(
            "rm -f /tmp/flow{port}.in /tmp/flow{port}.out; touch /tmp/flow{port}.in /tmp/flow{port}.out; \
             setsid sh -c 'tail -f /tmp/flow{port}.in | nc {WITNESS} {port} > /tmp/flow{port}.out' \
             </dev/null >/dev/null 2>&1 & echo held"
        ),
    )
    .await?;
    ensure!(code == 0, "holding a flow to {port} answered {code}: {out}");
    Ok(())
}

/// Whether the held flow to `port` echoes `word` within 6 s.
async fn flow_echoes(
    client: &Client,
    id: &SandboxId,
    port: u16,
    word: &str,
) -> Result<bool, String> {
    let (code, _) = sh(
        client,
        id,
        &format!(
            "echo {word} >> /tmp/flow{port}.in; i=0; while [ $i -lt 30 ]; do \
             grep -q {word} /tmp/flow{port}.out && exit 0; sleep 0.2; i=$((i+1)); done; exit 1"
        ),
    )
    .await?;
    Ok(code == 0)
}

/// Whether a new flow to the witness's echo port `port` echoes `word`.
async fn new_flow_echoes(
    client: &Client,
    id: &SandboxId,
    port: u16,
    word: &str,
) -> Result<bool, String> {
    let (_, out) = sh(
        client,
        id,
        &format!("echo {word} | nc -w 3 {WITNESS} {port} 2>/dev/null"),
    )
    .await?;
    Ok(out.contains(word))
}

/// named.live-policy-update: a live update narrows a running guest's policy to one TCP port of
/// the witness. Its held flow to that port keeps echoing, its held flow to another port stops, a
/// new flow to a third port is refused and a new flow to the allowed port is served: the
/// admission's listeners move to the replacement admission. The update answers its binding, a
/// replay answers the same, and the binding reads applied at the new revision.
pub fn live_policy_update() -> Outcome {
    crate::real::needs_real(
        "the update stages and commits nf_tables elements and transfers an egress worker's served admission; the simulated backend runs no native network",
    )?;
    witness()?;
    let node = Node::standalone("node-a")?;
    let client = node.client()?;
    let [kept, cut] = ECHO_PORTS;
    let id = node.block_on(async {
        let id = create(
            &client,
            &boot_with(Some(network("packet", unrestricted(), None)))?,
        )
        .await?;
        ensure!(
            reach_witness(&client, &id, 30).await?.is_some(),
            "the guest never read the witness's banner: {}",
            links(&client, &id).await
        );
        for port in ECHO_PORTS {
            hold_flow(&client, &id, port).await?;
            ensure!(
                flow_echoes(&client, &id, port, &format!("before-{port}")).await?,
                "the held flow to {port} never echoed"
            );
        }
        Ok::<_, String>(id)
    })?;
    let path = format!("/v1/sandboxes/{id}/network-policy");
    let token = crate::node::TENANT_TOKEN;
    let before = crate::raw::call(node.api, "GET", &path, token, &[], None)?;
    ensure!(
        before.status == 200,
        "the binding reads {} {}",
        before.status,
        before.body
    );
    let revision = before.body["recorded_revision"]
        .as_i64()
        .ok_or_else(|| format!("the binding names no revision: {}", before.body))?;
    let narrowed = rules(
        json!([{
            "transport": "tcp",
            "cidrs": [format!("{WITNESS}/32")],
            "ports": [{"first": kept, "last": kept}]
        }]),
        json!([]),
    );
    let update = json!({"expected_revision": revision, "policy": narrowed});
    let key = [("idempotency-key", "live-update-1")];
    let applied = crate::raw::call(node.api, "PUT", &path, token, &key, Some(&update))?;
    ensure!(
        applied.status == 200,
        "the update answers {} {}",
        applied.status,
        applied.body
    );
    let replayed = crate::raw::call(node.api, "PUT", &path, token, &key, Some(&update))?;
    ensure!(
        replayed.status == 200
            && replayed.body["recorded_revision"] == applied.body["recorded_revision"]
            && replayed.body["active_digest"] == applied.body["active_digest"],
        "the replay answers {} {}, the update {}",
        replayed.status,
        replayed.body,
        applied.body
    );
    let after = crate::raw::call(node.api, "GET", &path, token, &[], None)?;
    ensure!(
        after.status == 200
            && after.body["phase"] == json!("applied")
            && after.body["recorded_revision"].as_i64() > Some(revision)
            && after.body["active_digest"] != before.body["active_digest"],
        "after the update the binding reads {} {}, before it {}",
        after.status,
        after.body,
        before.body
    );
    let mut faults = Vec::new();
    node.block_on(async {
        if !flow_echoes(&client, &id, kept, "after-kept").await? {
            faults.push(format!(
                "the held flow to {kept}, which the update allows, stopped"
            ));
        }
        if flow_echoes(&client, &id, cut, "after-cut").await? {
            faults.push(format!(
                "the held flow to {cut}, which the update denies, still echoes"
            ));
        }
        if read_banner(&client, &id, WITNESS, BANNER_PORT)
            .await?
            .contains("witness-banner")
        {
            faults.push(format!(
                "a new flow to {BANNER_PORT}, which the update denies, was served"
            ));
        }
        if !new_flow_echoes(&client, &id, kept, "fresh-kept").await? {
            faults.push(format!(
                "a new flow to {kept}, which the update allows, was not served"
            ));
        }
        let _ = client.delete_sandbox(&id).await;
        Ok::<_, String>(())
    })?;
    ensure!(faults.is_empty(), "{}", faults.join("; "));
    Ok(())
}
