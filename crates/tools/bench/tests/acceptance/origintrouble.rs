//! further.30-origin-in-trouble: what guests see while the object store that their memory and their
//! disks' bases come from is slow, refuses, says nothing, cuts its answers short or sends other
//! bytes.
//!
//! further.31-peer-in-trouble: what they see while the node that sends them those bytes stands
//! still, dies or starts again, and the store is well.
//!
//! A few guests start from one startup checkpoint on the node that did not build it. Each writes a
//! file of its own, reads what the template's start left and reads through its disk, without a pause
//! and all with direct I/O. The node fills nothing by itself and forgets what it has before each
//! trouble, and in each one every guest reads a file that no guest read before: so the reads go to
//! the store or to the other node. No request of a guest may fail, and nothing may read other bytes
//! than it has to.

use std::collections::BTreeSet;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use agentrun_mount_server::fake_s3::{Failure, FakeS3};
use agentrun_sdk::{Client, SandboxId};
use serde_json::json;

use crate::cell::{Cell, CellSetup};
use crate::cold::parse::Scrape;
use crate::ensure;
use crate::further::sh;
use crate::node::{Node, until};
use crate::outage::{devices, end_writers, faults, forget_cached, held, start_writers};
use crate::runner::Outcome;
use crate::steps::Ctx;

/// How long a trouble of the store lasts.
const STORES: Duration = Duration::from_secs(5);
/// How long one of the peer lasts: longer than a request may take, so that a read which waits for
/// its end is seen.
const PEERS: Duration = Duration::from_secs(15);
/// How long all is well before the next.
const WELL: Duration = Duration::from_secs(3);
/// The longest that a request may take where the store is in trouble: the trouble, the attempt that
/// it caught, and a bound of a loaded host. A read of a guest is given up after 30 s.
const WITHOUT_STORE: Duration = Duration::from_secs(20);
/// The same where the store is well: the start of the node's remote process, and what a read waits
/// for a peer that says nothing.
const WITHOUT_PEER: Duration = Duration::from_secs(10);
/// How long a node may take to hear from the cell which other node has what it reads.
const TOLD: Duration = Duration::from_secs(30);
/// How often a store that answers badly now and then does.
const NOW_AND_THEN: Duration = Duration::from_millis(100);
/// How long the store takes to a first byte where the other node is to be asked first.
const LINK_MS: u64 = 30;

/// Where the template's start writes [`KEPT_PIECES`] pieces of 64 KiB of noise. Its checkpoint alone
/// has them: the image below it is one that a node may hold decoded, and reads from nowhere else.
const KEPT: &str = "/kept";
const KEPT_PIECES: usize = 512;
/// Where it writes a file of noise for each trouble, and beside each the sum of its bytes. Nobody
/// reads one before its trouble.
const UNREAD: &str = "/unread";
/// The MiB of each.
const UNREAD_MIB: usize = 8;

/// What is wrong.
#[derive(Clone, Copy, Debug)]
enum Trouble {
    /// Each answer of the store waits this many milliseconds for its first byte.
    Waits(u64),
    /// The store refuses each request for now.
    Refuses,
    /// So many answers of the store in a row fail so, over and over.
    Answers(usize, Failure),
    /// The other node's remote process stands still, dies, or starts again.
    PeerStands,
    PeerDies,
    PeerStarts,
}

const OF_THE_STORE: [(&str, Trouble); 5] = [
    ("a slow store", Trouble::Waits(400)),
    ("a store that refuses", Trouble::Refuses),
    // No request that began in the trouble is answered before the guest's read is given up: what
    // saves the read is another request.
    ("a silent store", Trouble::Waits(60_000)),
    (
        "a store that cuts its answers short",
        Trouble::Answers(1, Failure::Cut(1_000)),
    ),
    (
        // A read meets more than one of them, and no two alike.
        "a store that sends other bytes",
        Trouble::Answers(8, Failure::Damaged),
    ),
];

const OF_THE_PEER: [(&str, Trouble); 3] = [
    ("a peer that stands still", Trouble::PeerStands),
    ("a peer that died", Trouble::PeerDies),
    ("a peer that starts again", Trouble::PeerStarts),
];

/// Puts the objects of the registered templates into `store`, and answers their keys: the harness
/// publishes a template's root into a directory.
pub(crate) fn fill(cell: &Cell, store: &FakeS3) -> Result<BTreeSet<String>, String> {
    let objects = std::fs::read_dir(cell.root.join("origin").join("objects"));
    let mut keys = BTreeSet::new();
    for object in objects.ctx("the published objects")?.flatten() {
        let bytes = std::fs::read(object.path()).ctx("a published object")?;
        let key = format!("objects/{}", object.file_name().to_string_lossy());
        store.put(&key, &bytes);
        keys.insert(key);
    }
    Ok(keys)
}

/// Has `trouble` last for so long, and ends it.
fn endure(store: &FakeS3, peer: &mut Node, trouble: Trouble, lasts: Duration) -> Outcome {
    let well = store.first_byte_ms.load(Ordering::SeqCst);
    match trouble {
        Trouble::Waits(ms) => store.first_byte_ms.store(ms, Ordering::SeqCst),
        Trouble::Refuses => store.down.store(true, Ordering::SeqCst),
        Trouble::Answers(..) => {}
        Trouble::PeerStands => signal(peer, rustix::process::Signal::STOP)?,
        Trouble::PeerDies => crate::r2::end_remote(peer)?,
        Trouble::PeerStarts => {
            peer.stop_remote();
            peer.start_remote()?;
        }
    }
    let until = Instant::now() + lasts;
    while Instant::now() < until {
        if let Trouble::Answers(times, failure) = trouble {
            store.heal();
            store.fail("GET", "", times, failure);
        }
        std::thread::sleep(NOW_AND_THEN);
    }
    store.heal();
    store.first_byte_ms.store(well, Ordering::SeqCst);
    store.down.store(false, Ordering::SeqCst);
    match trouble {
        Trouble::PeerStands => signal(peer, rustix::process::Signal::CONT),
        Trouble::PeerDies => peer.start_remote(),
        _ => Ok(()),
    }
}

fn signal(node: &Node, signal: rustix::process::Signal) -> Outcome {
    let pid = node.remote_pid().and_then(|pid| i32::try_from(pid).ok());
    let pid = pid.and_then(rustix::process::Pid::from_raw);
    rustix::process::kill_process(pid.ok_or("no remote process")?, signal).ctx("a signal")
}

/// Starts `node`'s remote process again with nothing in its caches.
fn start_cold(node: &mut Node) -> Outcome {
    let cache = node.configuration.node.system_dir.join("sparse-chunks");
    for entry in std::fs::read_dir(&cache).ctx("the sparse cache")?.flatten() {
        let path = entry.path();
        let removed = if path.is_dir() {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
        removed.ctx("empty the sparse cache")?;
    }
    node.start_remote()
}

/// Each guest's first read of the file of the trouble `at`, and how long the slowest one took. The
/// trouble may outlast a read: what it waits for is then another request, or another source.
async fn first_reads(client: &Client, ids: &[SandboxId], at: usize) -> Result<Duration, String> {
    let script = format!(
        "[ \"$(dd if={UNREAD}/{at} bs=1M iflag=direct 2>/dev/null | md5sum)\" = \"$(cat {UNREAD}/{at}.sum)\" ]"
    );
    let mut slowest = Duration::ZERO;
    let reads = ids.iter().enumerate().map(|(guest, id)| {
        let script = &script;
        async move {
            let asked = Instant::now();
            let (code, out) = sh(client, id, script).await?;
            ensure!(
                code == 0,
                "guest {guest} read other bytes than were written: {out}"
            );
            Ok::<_, String>(asked.elapsed())
        }
    });
    for took in futures_util::future::join_all(reads).await {
        slowest = slowest.max(took?);
    }
    Ok(slowest)
}

/// What `node`'s remote process had of a peer since it started: the bytes, and the reads that failed
/// or that the store answered first. Says where the rest of what the guests read came from.
fn of_a_peer(node: &Node) -> Result<(f64, f64), String> {
    let metrics = Scrape::parse(&node.remote_metrics()?.0);
    let of = |name: &str| metrics.sum(&format!("agentrun_remote_{name}_total"));
    println!(
        "    its guests asked for {} bytes: {} reads of whole local objects, {} chunks of the cache, {} \
         chunks of elsewhere; {} hedges, {} dials of a peer, {} times one was outrun",
        of("read_faulted_bytes"),
        of("local_reads"),
        of("cache_hit_chunks"),
        of("cache_miss_chunks"),
        of("hedges"),
        of("peer_dials"),
        of("peer_outrun"),
    );
    let without = of("peer_failed_reads") + of("peer_outrun");
    Ok((of("peer_fetched_bytes"), without))
}

pub fn an_origin_in_trouble() -> Outcome {
    run(&OF_THE_STORE, false, WITHOUT_STORE)
}

pub fn a_peer_in_trouble() -> Outcome {
    run(&OF_THE_PEER, true, WITHOUT_PEER)
}

fn run(troubles: &[(&str, Trouble)], peers: bool, longest: Duration) -> Outcome {
    crate::real::needs_real("a guest's memory and disk are read from elsewhere as it runs")?;
    let store = FakeS3::start("in-trouble", "introubleaccess");
    let mut cell = Cell::new(&CellSetup {
        nodes: 2,
        node: format!(
            "{}\n[hydration]\nautomatic = false\n[remote_block.range_provider]\nenabled = {peers}\n",
            crate::forkpeer::origin_lines(&store)
        ),
        ..CellSetup::default()
    })?;
    let runs = format!(
        "mkdir -p {KEPT} {UNREAD} && dd if=/dev/urandom of={KEPT}/noise bs=64k count={KEPT_PIECES} conv=fsync \
         && for at in $(seq 0 {}); do dd if=/dev/urandom of={UNREAD}/$at bs=1M count={UNREAD_MIB} conv=fsync \
         && md5sum < {UNREAD}/$at > {UNREAD}/$at.sum || exit 1; done \
         && sync && touch {KEPT}/ready; exec sleep 86400",
        troubles.len() - 1
    );
    cell.register_running_template("base", &runs, &format!("test -e {KEPT}/ready"))?;
    fill(&cell, &store)?;
    let (client, template) = crate::r2::prepare_registered(&cell, "base")?;
    if peers {
        store.first_byte_ms.store(LINK_MS, Ordering::SeqCst);
    }
    let lasts = if peers { PEERS } else { STORES };
    let (reader, ids) = start_writers(&cell, &client, &template, KEPT)?;
    let mut served = Vec::new();
    for id in &ids {
        let pid = crate::further::vmm_of(&cell.nodes[reader], id)?.pid;
        served.extend(devices(pid)?);
    }
    ensure!(
        !served.is_empty(),
        "no guest has a device of the remote process"
    );

    let mut wrong = Vec::new();
    let runtime = cell.runtime();
    for (at, (name, trouble)) in troubles.iter().enumerate() {
        let [one, other] = &mut cell.nodes[..] else {
            return Err("the cell has two nodes".to_owned());
        };
        let (node, peer) = if reader == 0 {
            (one, other)
        } else {
            (other, one)
        };
        node.stop_remote();
        forget_cached(&served)?;
        let asked = store.requests.load(Ordering::SeqCst);
        // The trouble is there when the process starts, so its first reads meet it. A peer that goes
        // in good order is asked no more: it has to be well until the reads begin. The cell names no
        // peer that is down, so a node that starts right after the trouble before is told late.
        let goes_well = matches!(trouble, Trouble::PeerStarts);
        if goes_well {
            let told = |node: &Node| {
                node.log_lines("remote", "the range hints are applied")
                    .len()
            };
            let before = told(node);
            start_cold(node)?;
            until("the node knows of its peer", TOLD, || told(node) > before)?;
        }
        let read = std::thread::scope(|scope| {
            let troubled = scope.spawn(|| endure(&store, peer, *trouble, lasts));
            let started = if goes_well { Ok(()) } else { start_cold(node) };
            let read = started.and_then(|()| runtime.block_on(first_reads(&client, &ids, at)));
            troubled
                .join()
                .map_err(|_| "the trouble's thread ended".to_owned())?
                .and(read)
        });
        std::thread::sleep(WELL);
        let asked = store.requests.load(Ordering::SeqCst) - asked;
        let (had, without) = of_a_peer(node)?;
        println!(
            "  {name}: {asked} requests to the store, {had} bytes of the other node, {without} of its \
             reads failed or were outrun"
        );
        match read {
            Ok(took) => {
                println!("    the slowest of its guests read {UNREAD_MIB} MiB in {took:.1?}")
            }
            Err(error) => wrong.push(format!("{name}: {error}")),
        }
        let met = if peers {
            had + without > 0.0
        } else {
            asked > 0
        };
        if !met {
            wrong.push(format!("no read reached {name}"));
        }
    }
    drop(served);

    let reports = end_writers(&cell, &client, &ids)?;
    for (guest, report) in reports.iter().enumerate() {
        wrong.extend(faults(guest, report, longest));
        println!(
            "  guest {guest}: writes {}, reads {}, disk reads {}",
            report["writes"], report["reads"], report["disk_reads"]
        );
    }
    cell.block_on(async {
        for (guest, (id, report)) in ids.iter().zip(&reports).enumerate() {
            let round = report["round"].as_u64().unwrap_or(0);
            held(&client, id, guest, round).await?;
            crate::further::pause_resume(&client, id, json!({})).await?;
            let after = held(&client, id, guest, round).await;
            after.map_err(|error| format!("after a pause and a resume, {error}"))?;
        }
        Ok::<_, String>(())
    })?;
    let lost = cell.nodes[reader].log_lines("control", "a backing was lost");
    if !lost.is_empty() {
        wrong.push(format!("a guest ended for a lost backing: {lost:?}"));
    }
    ensure!(wrong.is_empty(), "{}", wrong.join("; "));
    Ok(())
}
