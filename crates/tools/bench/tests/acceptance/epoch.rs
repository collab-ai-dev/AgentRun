//! further.06-mark-epoch-retirement: a node whose admission marks are spent refuses its native
//! creates while its guests run on, retires the spent epoch at its next start with the proof that
//! nothing of it is left, and admits its running guests again in the next epoch. A restart with
//! the network process down keeps the guests' egress once it is back, and a socket of the epoch
//! still open keeps the epoch retiring until it closes.
//!
//! The control log's texts it waits on, each logged by the node's `entry::epoch`:
//! - [`RETIRED_AT_START`] and [`NOT_RETIRED_AT_START`], by the start's retirement;
//! - [`RETIRED_LATER`], by `retry_retirement` once a retirement left unfinished is done.

use std::time::{Duration, Instant};

use agentrun_sdk::{Client, SandboxId};
use serde_json::Value;

use crate::ensure;
use crate::isolation::{boot_with, create, links, network, reach_witness, unrestricted, witness};
use crate::node::{Node, NodeSetup};
use crate::runner::Outcome;

/// The guests kept running through every restart.
const KEEP: usize = 2;
/// The marks of the node's range: a few more than the guests it keeps.
const MARKS: u32 = 7;
/// What the start logs once it retired the spent epoch.
const RETIRED_AT_START: &str = "the spent mark epoch was retired and the next begun";
/// What the start logs when the proof finds something of the epoch left.
const NOT_RETIRED_AT_START: &str = "could not be retired at start";
/// What the retry logs once the epoch is retired while the node serves.
const RETIRED_LATER: &str = "retired while it served";

/// The node file's marks of node `name`: `MARKS` marks at the start of its plane's range.
fn marks_of(name: &str) -> Result<String, String> {
    let first = 0x10000 + crate::slot::plane(name)? * 0x1000;
    Ok(format!("0x{first:x}-0x{:x}", first + MARKS - 1))
}

/// The marks of the node's open admissions: the `open` set of its claim table.
fn open_marks(node: &Node) -> Result<usize, String> {
    let table = format!("ar_marks_{}", node.setup.name);
    let out = std::process::Command::new("nft")
        .args(["-j", "list", "set", "inet", &table, "open"])
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("run nft: {e}"))?;
    ensure!(
        out.status.success(),
        "nft list set inet {table} open answered {}: {}",
        out.status,
        String::from_utf8_lossy(&out.stderr).trim()
    );
    let listed: Value = serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())?;
    Ok(listed["nftables"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry["set"]["elem"].as_array())
        .map(Vec::len)
        .sum())
}

/// Whether the node says its traffic is degraded.
fn degraded(node: &Node) -> Result<bool, String> {
    let ready = crate::raw::call(
        node.api,
        "GET",
        "/readyz",
        crate::node::TENANT_TOKEN,
        &[],
        None,
    )?;
    Ok(ready.body["traffic_degraded"] == Value::Bool(true))
}

/// Waits up to `bound` for the control log to hold `what`.
fn logged(node: &Node, what: &str, bound: Duration) -> bool {
    let until = Instant::now() + bound;
    loop {
        if !node.log_lines("control", what).is_empty() {
            return true;
        }
        if Instant::now() >= until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// The kept guests that do not read the witness's banner within 30 dials.
async fn unreached(client: &Client, kept: &[SandboxId]) -> Result<Vec<String>, String> {
    let mut lost = Vec::new();
    for id in kept {
        if reach_witness(client, id, 30).await?.is_none() {
            lost.push(format!("{id}: {}", links(client, id).await));
        }
    }
    Ok(lost)
}

/// Creates and deletes networked guests until a create is refused, each create taking a mark of
/// the epoch; answers the refusal's code.
async fn spend(client: &Client) -> Result<String, String> {
    for _ in 0..MARKS * 2 {
        let request = boot_with(Some(network("packet", unrestricted(), None)))?;
        match client.create_sandbox(&request).await {
            Ok(created) => {
                let id = crate::steps::id_of(&created)?;
                let _ = client.delete_sandbox(&id).await;
            }
            Err(error) => return Ok(crate::steps::code_of(&error)),
        }
    }
    Err(format!(
        "{} creates past a range of {MARKS} marks were all served",
        MARKS * 2
    ))
}

/// A UDP socket on the host marked with `mark`, as a process of the epoch would hold one.
#[cfg(target_os = "linux")]
fn marked_socket(mark: u32) -> Result<socket2::Socket, String> {
    let socket = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::DGRAM, None)
        .map_err(|e| format!("a UDP socket: {e}"))?;
    socket
        .set_mark(mark)
        .map_err(|e| format!("mark a socket {mark:#x}: {e}"))?;
    let address: std::net::SocketAddr = ([127, 0, 0, 1], 0).into();
    socket
        .bind(&address.into())
        .map_err(|e| format!("bind a marked socket: {e}"))?;
    Ok(socket)
}

#[cfg(not(target_os = "linux"))]
fn marked_socket(_mark: u32) -> Result<std::net::UdpSocket, String> {
    Err("a socket mark is Linux only".to_owned())
}

pub fn mark_epoch_retirement() -> Outcome {
    crate::real::needs_real(
        "marks are nf_tables and socket marks of the native network; the simulated backend runs none",
    )?;
    witness()?;
    let mut setup = NodeSetup::standalone("node-a");
    let marks = marks_of(&setup.name)?;
    setup.extra = format!("[network.native]\nmarks = \"{marks}\"\n");
    let (prefix, _) = agentrun_node_config::NativeSettings {
        marks: Some(marks.clone()),
        ..agentrun_node_config::NativeSettings::default()
    }
    .mark_range()
    .ok_or_else(|| format!("the marks {marks} do not read"))?;
    let mut node = Node::new(setup)?;
    node.start()?;
    let client = node.client()?;
    let mut faults: Vec<String> = Vec::new();

    // Guests kept through every restart, then the rest of the range spent.
    let kept = node.block_on(async {
        let mut kept = Vec::new();
        for _ in 0..KEEP {
            let open = boot_with(Some(network("packet", unrestricted(), None)))?;
            kept.push(create(&client, &open).await?);
        }
        let lost = unreached(&client, &kept).await?;
        ensure!(
            lost.is_empty(),
            "a kept guest never reached the witness: {}",
            lost.join("; ")
        );
        let refused = spend(&client).await?;
        ensure!(
            refused == "capacity_unavailable" || refused == "network_unavailable",
            "a create past the spent range answers {refused}"
        );
        let lost = unreached(&client, &kept).await?;
        ensure!(
            lost.is_empty(),
            "a kept guest lost the witness once the range was spent: {}",
            lost.join("; ")
        );
        Ok::<_, String>(kept)
    })?;

    // A restart retires the spent epoch and admits the kept guests in the next.
    node.restart_gracefully()?;
    if !logged(&node, RETIRED_AT_START, Duration::from_secs(120)) {
        faults.push(format!(
            "the restart never logged `{RETIRED_AT_START}`: {:?}",
            node.log_lines("control", "epoch")
        ));
    }
    node.block_on(async {
        let lost = unreached(&client, &kept).await?;
        if !lost.is_empty() {
            faults.push(format!(
                "after the retirement a kept guest did not reach the witness: {}",
                lost.join("; ")
            ));
        }
        Ok::<_, String>(())
    })?;
    match open_marks(&node) {
        Ok(open) if open == KEEP => {}
        Ok(open) => faults.push(format!(
            "the claim table holds {open} open marks for {KEEP} running guests"
        )),
        Err(error) => faults.push(error),
    }
    if degraded(&node)? {
        faults.push("the node says its traffic is degraded after the retirement".to_owned());
    }

    // A restart with the network process down: the guests serve once it is back.
    node.stop_net();
    if let Err(error) = node.restart_gracefully() {
        faults.push(format!(
            "the control process did not start with the network process down: {error}"
        ));
    }
    node.start_net()?;
    node.block_on(async {
        let deadline = Instant::now() + Duration::from_secs(120);
        loop {
            let lost = unreached(&client, &kept).await?;
            if lost.is_empty() {
                break;
            }
            if Instant::now() >= deadline {
                faults.push(format!(
                    "with the network process back a kept guest did not reach the witness: {}",
                    lost.join("; ")
                ));
                break;
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
        Ok::<_, String>(())
    })?;

    // A socket of the epoch held open keeps the next retirement unfinished until it closes.
    let refused = node.block_on(spend(&client))?;
    ensure!(
        refused == "capacity_unavailable" || refused == "network_unavailable",
        "a create past the second spent range answers {refused}"
    );
    let socket = marked_socket(prefix | 1)?;
    node.restart_gracefully()?;
    if !logged(&node, NOT_RETIRED_AT_START, Duration::from_secs(120)) {
        faults.push(format!(
            "a held socket of the epoch did not keep it retiring at the start: {:?}",
            node.log_lines("control", "epoch")
        ));
    }
    if !degraded(&node)? {
        faults.push("the node does not say its traffic is degraded while it retires".to_owned());
    }
    drop(socket);
    if !logged(&node, RETIRED_LATER, Duration::from_secs(120)) {
        faults.push(format!(
            "once the socket closed the retry never logged `{RETIRED_LATER}` within 120 s"
        ));
    }
    node.block_on(async {
        let lost = unreached(&client, &kept).await?;
        if !lost.is_empty() {
            faults.push(format!(
                "after the retry's retirement a kept guest did not reach the witness: {}",
                lost.join("; ")
            ));
        }
        for id in &kept {
            let _ = client.delete_sandbox(id).await;
        }
        Ok::<_, String>(())
    })?;
    ensure!(faults.is_empty(), "{}", faults.join("; "));
    Ok(())
}
