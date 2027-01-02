//! r2.fork.peer, r2.fork.peers-off and r2.fork.peer-refused: a running guest forked over two
//! nodes, of which the second joins once the source runs, so nothing of the source is there.
//!
//! The source's guest holds 256 MiB of blocks drawn from a seed in a tmpfs. A fork of 16 puts at
//! most 8 children on a node, and every child reads every block and compares it with what the
//! seed gives. The origin is a store across a link of 30 ms, so a peer that holds a block is
//! nearer than the origin, as it is in a cell; every byte the second node reads has one of the
//! two for its source, and the nodes' counters say which.
//!
//! Three arms of one run: peers on, where the second node must read more than half of the blocks
//! from the first; peers off on both nodes, where neither counter may move; and a first node
//! whose peer listener admits another key than the second node's, where the check of the first
//! arm must fail on the bytes the second node received while every child is still correct.
//!
//! A second fork of the same source follows once the first one's children ended. Each wave's
//! times are reported, and so is when the discovery's records named the source: the first node's
//! inventory, the second node's interests, its hints and its members, read every 0.5 s. A fork
//! names the parent's node to a child's restore, so the hints may come late or never: a memory of
//! this size is read ahead whole in about a second, before any hint. That read is a background one,
//! which leads with a peer only where the node file says so, as it does here.
//!
//! The simulated backend's guests hold no memory of their own, and its nodes share one process's
//! counters: there the blocks are left out, and what is checked is where the children run and
//! that the second node fetched what it restored them from.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use agentrun_mount_server::fake_s3::FakeS3;
use agentrun_sdk::data_plane::UploadOptions;
use agentrun_sdk::models::ForkRequest;
use agentrun_sdk::{Client, SandboxId};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use tokio::task::JoinSet;

use crate::cell::{Cell, CellSetup};
use crate::cold::{parse::Scrape, scrapes};
use crate::ensure;
use crate::further::sh;
use crate::node::TEMPLATE;
use crate::runner::Outcome;
use crate::steps::{Ctx, fork_children, id_of, model, state, until_state};

/// The children of a wave, and the most of them on one node.
const CHILDREN: usize = 16;
const PER_NODE: usize = 8;
/// The guest's blocks: 256 of 1 MiB, in files of 64.
const BLOCK: usize = 1 << 20;
const BLOCKS: usize = 256;
const BLOCKS_PER_FILE: usize = 64;
/// How long the origin holds each answer: the release's link.
const LINK_MS: u64 = 30;
/// How often the discovery's records are read.
const POLL: Duration = Duration::from_millis(500);
/// How long a fork's operation may take, and then a child's read of every block.
const FORK_BOUND: Duration = Duration::from_secs(180);
/// How long a wave's children may take to run, and later to end.
const STEP: Duration = Duration::from_secs(120);
/// The node the source runs on, and the one that joins later.
const FIRST: usize = 0;
const SECOND: usize = 1;

/// How the two nodes stand to each other's peer reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Arm {
    On,
    Off,
    /// The first node's listener admits only a key no node holds.
    Refused,
}

impl Arm {
    const fn as_str(self) -> &'static str {
        match self {
            Arm::On => "on",
            Arm::Off => "off",
            Arm::Refused => "refused",
        }
    }

    /// The lines of the first node's configuration; the second node's say only whether peers are
    /// off.
    fn lines(self, node: usize) -> String {
        match self {
            Arm::Off => "\n[remote_block.range_provider]\nenabled = false\n".to_owned(),
            Arm::Refused if node == FIRST => format!(
                "\n[remote_block.range_provider]\nallowed_endpoints = [\"{}\"]\n",
                "0f".repeat(32)
            ),
            Arm::On | Arm::Refused => String::new(),
        }
    }
}

/// One fork of the source: its children, by node, what they read, and what the counters moved by.
#[derive(Clone, Debug, Default)]
struct Wave {
    /// The children on each node.
    on: [usize; 2],
    /// From the fork's call to its operation's end, to the last child running, and to the last
    /// child's last block.
    forked: Duration,
    running: Duration,
    read: Duration,
    /// Each child that did not run, or whose blocks are not the seed's.
    wrong: Vec<String>,
    /// The bytes the first node's listener served.
    served: f64,
    /// The peer reads it refused for the key they came with.
    refused: f64,
    /// The bytes the second node fetched, and the part of them its peer sent.
    fetched: f64,
    received: f64,
}

impl Wave {
    fn report(&self) -> Value {
        let ms = |span: Duration| span.as_millis() as u64;
        json!({
            "children": self.on,
            "forked_ms": ms(self.forked),
            "running_ms": ms(self.running),
            "read_ms": ms(self.read),
            "wrong": self.wrong.len(),
            "first_served_bytes": self.served as u64,
            "first_refused_reads": self.refused as u64,
            "second_fetched_bytes": self.fetched as u64,
            "second_received_bytes": self.received as u64,
        })
    }
}

/// What is wrong with a wave whatever its arm: a child that did not run or read other bytes, or
/// a node with more or fewer children than half.
fn children_faults(wave: &Wave) -> Vec<String> {
    let mut faults = wave.wrong.clone();
    if wave.on != [PER_NODE, PER_NODE] {
        faults.push(format!(
            "the children stand {:?} on the two nodes, not {PER_NODE} on each",
            wave.on
        ));
    }
    faults
}

/// What is wrong with the first wave's counters where peers are on, for blocks of `held` bytes
/// that every child of the second node reads.
fn peer_faults(wave: &Wave, held: f64) -> Vec<String> {
    let mut faults = Vec::new();
    if wave.served * 2.0 <= held {
        faults.push(format!(
            "served: the first node served {} bytes, not above half of the {held} each child reads",
            wave.served
        ));
    }
    if wave.received * 2.0 <= held {
        faults.push(format!(
            "received: the second node received {} bytes of its peer, not above half of the {held} each child reads",
            wave.received
        ));
    }
    if wave.received * 2.0 <= wave.fetched {
        faults.push(format!(
            "received: the second node received {} bytes of its peer, not above half of the {} it fetched",
            wave.received, wave.fetched
        ));
    }
    faults
}

/// What is wrong with the first wave where the second node restored without fetching: its
/// counters would then say nothing of where it read.
fn fetch_fault(wave: &Wave) -> Option<String> {
    (wave.fetched <= 0.0).then(|| "the second node fetched no byte for its children".to_owned())
}

/// What is wrong with a wave's counters where no peer read may be answered.
fn silent_faults(wave: &Wave) -> Vec<String> {
    [
        ("the first node served", wave.served),
        ("the second node received", wave.received),
    ]
    .into_iter()
    .filter(|(_, bytes)| *bytes > 0.0)
    .map(|(what, bytes)| format!("{what} {bytes} bytes of a peer read, though no peer may serve"))
    .collect()
}

/// The blocks of file `file`: the same for every run, and no two blocks alike.
fn seeded(file: usize) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(BLOCK * BLOCKS_PER_FILE);
    let mut state = 0x9e37_79b9_7f4a_7c15u64.wrapping_mul(file as u64 + 1);
    while bytes.len() < BLOCK * BLOCKS_PER_FILE {
        // SplitMix64.
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut word = state;
        word = (word ^ (word >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        word = (word ^ (word >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        bytes.extend_from_slice(&(word ^ (word >> 31)).to_le_bytes());
    }
    bytes
}

/// The guest's command that prints the SHA-256 of each block, in order, one a line.
fn sums_command() -> String {
    format!(
        "for f in $(seq 0 {}); do for i in $(seq 0 {}); do dd if=/mnt/mem/$f bs=1048576 skip=$i count=1 2>/dev/null | sha256sum | cut -c1-64; done; done",
        BLOCKS / BLOCKS_PER_FILE - 1,
        BLOCKS_PER_FILE - 1
    )
}

/// Fills the source guest's tmpfs with the seed's blocks; answers their sums, as the seed gives
/// them.
async fn fill(client: &Client, id: &SandboxId) -> Result<Vec<String>, String> {
    let (code, out) = sh(
        client,
        id,
        "mkdir -p /mnt/mem && mount -t tmpfs -o size=300m tmpfs /mnt/mem",
    )
    .await?;
    ensure!(code == 0, "the source mounts no tmpfs: {code}: {out}");
    let agent = client.agent(id).await.ctx("connect to the guest agent")?;
    let mut sums = Vec::with_capacity(BLOCKS);
    for file in 0..BLOCKS / BLOCKS_PER_FILE {
        let bytes = seeded(file);
        sums.extend(
            bytes
                .chunks(BLOCK)
                .map(|block| hex::encode(Sha256::digest(block))),
        );
        agent
            .upload_bytes(
                &format!("/mnt/mem/{file}"),
                &bytes,
                &UploadOptions::default(),
            )
            .await
            .ctx("fill the source's memory")?;
    }
    Ok(sums)
}

/// One child: it runs, and each of its blocks is the seed's. Answers when it ran and when it had
/// read its last block, from `start`.
async fn child(
    client: Client,
    id: SandboxId,
    sums: Arc<Vec<String>>,
    start: Instant,
) -> Result<(Duration, Duration), String> {
    until_state(&client, &id, &["running"], STEP)
        .await
        .map_err(|error| format!("child {id} does not run: {error}"))?;
    let running = start.elapsed();
    if sums.is_empty() {
        return Ok((running, running));
    }
    let (code, out) = sh(&client, &id, &sums_command())
        .await
        .map_err(|error| format!("child {id} does not read its blocks: {error}"))?;
    let read = start.elapsed();
    let lines: Vec<&str> = out.lines().collect();
    ensure!(
        code == 0 && lines.len() == sums.len(),
        "child {id} answered {code} with {} sums of {}",
        lines.len(),
        sums.len()
    );
    let other = lines
        .iter()
        .zip(sums.iter())
        .filter(|(got, wanted)| *got != wanted)
        .count();
    ensure!(
        other == 0,
        "child {id}: {other} of its {} blocks are not the seed's",
        sums.len()
    );
    Ok((running, read))
}

/// Forks `source` over the cell's two nodes and lets every child read every block; the children
/// are ended before it answers.
fn wave(
    cell: &Cell,
    client: &Client,
    source: &SandboxId,
    sums: &Arc<Vec<String>>,
) -> Result<Wave, String> {
    let before = scrapes(cell);
    let start = Instant::now();
    let mut wave = Wave::default();
    let children = cell.block_on(async {
        let request: ForkRequest = model(json!({
            "count": CHILDREN,
            "publish": true,
            "spread": {"max_per_node": PER_NODE, "when_unsatisfiable": "reject"}
        }))?;
        let outcome = client
            .fork_sandbox(source, &request)
            .await
            .ctx("fork over two nodes")?;
        let children = fork_children(client, outcome, FORK_BOUND).await?;
        wave.forked = start.elapsed();
        ensure!(
            children.len() == CHILDREN,
            "the fork made {} children of {CHILDREN}",
            children.len()
        );
        // All children read at once: the second node's share one copy of what it fetches.
        let mut reads = JoinSet::new();
        for id in &children {
            reads.spawn(child(client.clone(), *id, Arc::clone(sums), start));
        }
        while let Some(done) = reads.join_next().await {
            match done.ctx("a child's read")? {
                Ok((running, read)) => {
                    wave.running = wave.running.max(running);
                    wave.read = wave.read.max(read);
                }
                Err(error) => wave.wrong.push(error),
            }
        }
        Ok::<_, String>(children)
    })?;
    for id in &children {
        match crate::rest::owner_node(cell, id) {
            Some(at) if at < wave.on.len() => wave.on[at] += 1,
            _ => wave.wrong.push(format!("no node holds child {id}")),
        }
    }
    let after = scrapes(cell);
    let moved = |at: usize, family: &str| after[at].moved(&before[at], family);
    wave.served = moved(FIRST, "agentrun_remote_peer_serve_bytes");
    wave.refused = moved(FIRST, "agentrun_remote_peer_serve_unauthorized");
    wave.fetched = moved(SECOND, "agentrun_remote_fetched_bytes_total");
    wave.received = moved(SECOND, "agentrun_remote_peer_fetched_bytes_total");
    cell.block_on(async {
        for id in &children {
            let ended = client.delete_sandbox(id).await.ctx("end a child")?;
            ensure!(
                state(&ended) == "killing",
                "the kill of a child answers `{}`",
                state(&ended)
            );
        }
        Ok::<_, String>(())
    })?;
    crate::node::until("the children end", STEP, || cell.live_vmms() == 1)?;
    Ok(wave)
}

/// When each of the discovery's records first named the source, from `start`.
#[derive(Clone, Copy, Debug, Default)]
struct Line {
    /// The first node's inventory lists a manifest or root it did not list when the line began.
    lists: Option<Duration>,
    /// The second node posts an interest.
    wants: Option<Duration>,
    /// The second node is hinted the first.
    hinted: Option<Duration>,
    /// The second node's members name the first.
    members: Option<Duration>,
}

impl Line {
    fn report(&self) -> Value {
        let ms = |at: Option<Duration>| at.map(|at| at.as_millis() as u64);
        json!({
            "first_lists_ms": ms(self.lists),
            "second_wants_ms": ms(self.wants),
            "second_hinted_ms": ms(self.hinted),
            "second_has_members_ms": ms(self.members),
        })
    }
}

fn record(run_dir: &Path, name: &str) -> Value {
    std::fs::read(run_dir.join(name))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or(Value::Null)
}

/// The digests an inventory lists.
fn listed(inventory: &Value) -> Vec<String> {
    ["manifests", "roots"]
        .iter()
        .filter_map(|list| inventory[list].as_array())
        .flatten()
        .filter_map(|digest| digest.as_str().map(str::to_owned))
        .collect()
}

/// Reads the records of the two nodes' run directories every [`POLL`] until it is told to stop.
struct Poller {
    stop: Arc<AtomicBool>,
    thread: std::thread::JoinHandle<Line>,
}

impl Poller {
    fn start(first: PathBuf, first_name: &str, second: PathBuf, start: Instant) -> Poller {
        let stop = Arc::new(AtomicBool::new(false));
        let told = Arc::clone(&stop);
        let instance = format!("{first_name}/");
        let thread = std::thread::spawn(move || {
            let mut line = Line::default();
            let before = listed(&record(&first, "remote.provider-inventory.json"));
            loop {
                let now = start.elapsed();
                let endpoint = record(&first, "remote.peer-endpoint.json");
                let see = |at: &mut Option<Duration>, seen: bool| {
                    if seen {
                        at.get_or_insert(now);
                    }
                };
                see(
                    &mut line.lists,
                    listed(&record(&first, "remote.provider-inventory.json"))
                        .iter()
                        .any(|digest| !before.contains(digest)),
                );
                see(
                    &mut line.wants,
                    record(&second, "remote.range-interests.json")["interests"]
                        .as_array()
                        .is_some_and(|interests| !interests.is_empty()),
                );
                see(
                    &mut line.hinted,
                    endpoint["endpoint"].as_str().is_some_and(|endpoint| {
                        record(&second, "remote.range-hints.json")
                            .to_string()
                            .contains(endpoint)
                    }),
                );
                see(
                    &mut line.members,
                    record(&second, "remote.range-members.json")["members"]
                        .as_array()
                        .is_some_and(|members| {
                            members.iter().any(|member| {
                                member["node_instance"]
                                    .as_str()
                                    .is_some_and(|held| held.starts_with(&instance))
                            })
                        }),
                );
                if told.load(Ordering::Acquire) {
                    return line;
                }
                std::thread::sleep(POLL);
            }
        });
        Poller { stop, thread }
    }

    fn end(self) -> Line {
        self.stop.store(true, Ordering::Release);
        self.thread.join().unwrap_or_default()
    }
}

/// The lines of a node's configuration that put its origin across the link.
pub(crate) fn origin_lines(store: &FakeS3) -> String {
    format!(
        "\n[artifact_storage.origin]\nkind = \"s3\"\nid = \"origin-a\"\nendpoint = \"{}\"\nregion = \"us-east-1\"\nbucket = \"{}\"\ncredentials = {{ kind = \"static\", access_key_id = \"{}\", secret_access_key = \"secret-of-the-link\" }}\n",
        store.endpoint(),
        store.bucket,
        store.access_key
    )
}

/// One arm: the source, the second node, two waves. Answers them with the first one's blocks in
/// bytes: 0 over the simulated backend.
fn run(arm: Arm) -> Result<([Wave; 2], f64), String> {
    let real = crate::real::is_real();
    let store = FakeS3::start("fork-peer", "forkpeeraccess");
    store.first_byte_ms.store(LINK_MS, Ordering::SeqCst);
    let shared = if real {
        format!(
            "{}\n[capacity.memory]\novercommit = 16\n\n[remote_read]\nbackground_peer_first = true\n{}",
            crate::real::own_node_lines(CHILDREN as u64),
            origin_lines(&store)
        )
    } else {
        crate::node::sim_room()
    };
    let lines = |node: usize| -> Result<String, String> {
        crate::node::merge_node_file(&shared, &arm.lines(node))
    };
    let mut cell = Cell::new(&CellSetup {
        nodes: 2,
        later: 1,
        node: lines(FIRST)?,
        ..CellSetup::default()
    })?;
    let client = cell.client(0)?;
    let mut boot = json!({"kind": "boot", "template": TEMPLATE});
    if real {
        // Room for the blocks beside the guest's own.
        boot["vcpus"] = json!(1);
        boot["mem_mib"] = json!(1024);
    }
    let (source, sums) = cell.block_on(async {
        let created = client
            .create_sandbox(&model(json!({"source": boot}))?)
            .await
            .ctx("create the source")?;
        let id = id_of(&created)?;
        until_state(&client, &id, &["running"], STEP).await?;
        let sums = if real {
            fill(&client, &id).await?
        } else {
            Vec::new()
        };
        Ok::<_, String>((id, Arc::new(sums)))
    })?;
    let start = Instant::now();
    let second = cell.join(&lines(SECOND)?)?;
    ensure!(second == SECOND, "the node that joined is node {second}");
    let joined = start.elapsed();
    let run_dir = |cell: &Cell, at: usize| cell.nodes[at].configuration.node.run_dir.clone();
    let poller = Poller::start(
        run_dir(&cell, FIRST),
        &cell.nodes[FIRST].setup.name,
        run_dir(&cell, SECOND),
        start,
    );
    // The fork does not wait until the second node knows its peers.
    let first = wave(&cell, &client, &source, &sums);
    let line = poller.end();
    let first = first?;
    let later = wave(&cell, &client, &source, &sums)?;
    let held = (sums.len() * BLOCK) as f64;
    eprintln!(
        "{}",
        json!({
            "scenario": "r2.fork.peer",
            "peers": arm.as_str(),
            "blocks_bytes": held as u64,
            "origin_link_ms": if real { LINK_MS } else { 0 },
            "second_joined_ms": joined.as_millis() as u64,
            "discovery": line.report(),
            "waves": [first.report(), later.report()],
        })
    );
    if real {
        let serves = |scrape: &Scrape| scrape.serves("agentrun_remote_peer_");
        ensure!(
            scrapes(&cell).iter().all(serves),
            "a node's remote process does not serve its peer counters"
        );
    }
    Ok(([first, later], held))
}

fn answer(faults: Vec<String>) -> Outcome {
    ensure!(faults.is_empty(), "{}", faults.join("; "));
    Ok(())
}

/// Peers on: the second node reads its children's memory from the first.
pub fn peers_on() -> Outcome {
    let (waves, held) = run(Arm::On)?;
    let mut faults: Vec<String> = waves.iter().flat_map(children_faults).collect();
    if held > 0.0 {
        faults.extend(peer_faults(&waves[0], held));
    } else {
        faults.extend(fetch_fault(&waves[0]));
    }
    answer(faults)
}

/// Peers off on both nodes: every child is as correct, and neither counter moves.
pub fn peers_off() -> Outcome {
    let (waves, held) = run(Arm::Off)?;
    let mut faults: Vec<String> = waves.iter().flat_map(children_faults).collect();
    faults.extend(fetch_fault(&waves[0]));
    if held > 0.0 {
        faults.extend(waves.iter().flat_map(silent_faults));
    }
    answer(faults)
}

/// The first node's listener admits another key than the second node's: the children are as
/// correct, and the check of [`peers_on`] fails on the bytes received.
pub fn peer_refused() -> Outcome {
    let (waves, held) = run(Arm::Refused)?;
    let mut faults: Vec<String> = waves.iter().flat_map(children_faults).collect();
    faults.extend(fetch_fault(&waves[0]));
    if held > 0.0 {
        faults.extend(waves.iter().flat_map(silent_faults));
        if !peer_faults(&waves[0], held)
            .iter()
            .any(|fault| fault.starts_with("received: "))
        {
            faults.push(
                "the check of the peers' bytes passes though the listener admits another key"
                    .to_owned(),
            );
        }
        if waves[0].refused <= 0.0 {
            faults.push("the first node refused no peer read for its key".to_owned());
        }
    }
    answer(faults)
}
