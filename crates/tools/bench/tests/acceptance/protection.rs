//! Guests that are protected by replicas and never idle, as many as one node is told to hold.
//! Each needs a round every period, and the node takes a few rounds at once: what is asked here is
//! that no guest waits for its turn so long that its replica grows older than its tenant was
//! promised. The replicas are read where a recovery reads them, on the anchors.
//!
//! It runs for two minutes with a period of 30 s, and with a few guests for each CPU of the host.
//! The promise at the usual period, for a node with many guests, is the same run made longer and
//! larger by the environment:
//!
//! ```text
//! AGENTRUN_PROTECTION_SECS=3600 AGENTRUN_PROTECTION_PERIOD_SECS=300 AGENTRUN_PROTECTION_GUESTS=100 \
//!   cargo test --release -p agentrun-bench --test acceptance -- r3.protected-guests --exact
//! ```
//!
//! | Variable | What it sets |
//! |---|---|
//! | `AGENTRUN_PROTECTION_SECS` | How long the guests are watched (120) |
//! | `AGENTRUN_PROTECTION_PERIOD_SECS` | The period that their tenant is promised (30) |
//! | `AGENTRUN_PROTECTION_GUESTS` | How many there are (4 for each CPU of the host, at most 32) |

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_bench::stats::Summary;
use serde_json::json;
use tokio::sync::Semaphore;

use crate::cell::{Cell, CellSetup};
use crate::ensure;
use crate::runner::Outcome;
use crate::steps::{Ctx, id_of, model, state};

/// What each guest uses of one CPU, in thousandths: far more than a guest that counts as idle.
const WORK_PERMILLE: u64 = 500;
/// How often each anchor is read.
const EVERY: Duration = Duration::from_secs(5);
/// The guests for each CPU of the host, and the most there are, unless the environment says how
/// many. A node takes two rounds at once, so these already wait for each other.
const GUESTS_PER_CPU: usize = 4;
const GUESTS_MAX: usize = 32;

fn number(name: &str, otherwise: u64) -> u64 {
    std::env::var(format!("AGENTRUN_PROTECTION_{name}"))
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(otherwise)
}

/// The scenario's bound: the watch, and what the guests take to start and to end.
pub fn bound() -> Duration {
    Duration::from_secs(number("SECS", 120) + 240)
}

/// What is seen of one guest's replicas.
struct Guest {
    id: String,
    /// The commit of its last replica, or before it the guest's start, in Unix milliseconds.
    since_ms: i64,
    commits: u64,
    oldest_ms: i64,
}

fn unix_ms() -> i64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    since.map_or(0, |since| i64::try_from(since.as_millis()).unwrap_or(0))
}

pub fn busy_guests() -> Outcome {
    crate::real::needs_sim("the host says how much CPU its guests use")?;
    let period = Duration::from_secs(number("PERIOD_SECS", 30));
    let watched = Duration::from_secs(number("SECS", 120));
    let cpus = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
    let count = number("GUESTS", (cpus * GUESTS_PER_CPU).min(GUESTS_MAX) as u64);
    let count = usize::try_from(count).ctx("the number of guests")?;
    // Each guest takes one vCPU, and a create past what the node sells would only wait until the
    // scenario's time is over.
    let sells = crate::node::sim_vcpus();
    ensure!(
        (1..=sells).contains(&count),
        "{count} guests are asked for, and the node of this host sells {sells} vCPUs"
    );
    // A tenth of the period for the round itself, and the time between two looks at the anchors.
    let allowed = period + (period / 10).max(Duration::from_secs(5)) + EVERY;
    let cell = Cell::new(&CellSetup {
        nodes: 1,
        replicas: 1,
        tenant: format!("replica_period_secs = {}", period.as_secs()),
        node: crate::node::sim_room(),
        ..CellSetup::default()
    })?;
    let node = &cell.nodes[0];
    node.host.sim()?.work(WORK_PERMILLE);
    let client = cell.client(0)?;
    let mut guests = cell.block_on(async {
        let at_once = Arc::new(Semaphore::new(8));
        let creates: Vec<_> = (0..count)
            .map(|_| {
                let (client, at_once) = (client.clone(), Arc::clone(&at_once));
                tokio::spawn(async move {
                    let _turn = at_once.acquire_owned().await.ctx("a create's turn")?;
                    let request = model(json!({"source": {
                        "kind": "boot", "template": crate::node::TEMPLATE, "vcpus": 1, "mem_mib": 128,
                    }}))?;
                    let created = client.create_sandbox(&request).await.ctx("create")?;
                    ensure!(
                        state(&created) == "running" && created.survives_node_failure,
                        "a created sandbox is {} and protected: {}",
                        state(&created),
                        created.survives_node_failure
                    );
                    Ok::<_, String>(Guest {
                        id: id_of(&created)?.to_string(),
                        since_ms: unix_ms(),
                        commits: 0,
                        oldest_ms: 0,
                    })
                })
            })
            .collect();
        let mut guests = Vec::with_capacity(count);
        for create in creates {
            guests.push(create.await.ctx("a create")??);
        }
        Ok::<_, String>(guests)
    })?;

    let began = Instant::now();
    let engine = node.control()?.engine().clone();
    let mut said_oldest = 0;
    while began.elapsed() < watched {
        let turn = Instant::now();
        for guest in &mut guests {
            let anchor = cell.anchor(&guest.id).unwrap_or(serde_json::Value::Null);
            let now = unix_ms();
            if let Some(at) = anchor["replica"]["committed_at"].as_i64()
                && at != guest.since_ms
            {
                // Until this one the replica before it was the last.
                guest.oldest_ms = guest.oldest_ms.max(at - guest.since_ms);
                (guest.since_ms, guest.commits) = (at, guest.commits + 1);
            }
            guest.oldest_ms = guest.oldest_ms.max(now - guest.since_ms);
        }
        // Asked of the node itself: its metrics are those of every node of this process, and
        // another scenario's may hold a commit back. It names a replica only while a round of its
        // guest is due, a few seconds of each period, so it is asked all along.
        while turn.elapsed() < EVERY {
            said_oldest = said_oldest.max(engine.oldest_replica_secs(unix_ms()));
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    let ages: Vec<f64> = guests.iter().map(|g| g.oldest_ms as f64 / 1e3).collect();
    let ages = Summary::of(&ages).ok_or("no guest was seen")?;
    let commits: u64 = guests.iter().map(|guest| guest.commits).sum();
    println!(
        "{count} busy guests, a period of {} s, {} s: {commits} replicas; the oldest that \
         each guest had: {:.1} s in the middle, {:.1} s at most; the node said {said_oldest} s at most",
        period.as_secs(),
        watched.as_secs(),
        ages.p50,
        ages.max,
    );
    let without = guests.iter().filter(|guest| guest.commits == 0).count();
    ensure!(without == 0, "{without} guests never got a replica");
    let behind: BTreeMap<&str, i64> = guests
        .iter()
        .filter(|guest| u128::try_from(guest.oldest_ms).unwrap_or(0) > allowed.as_millis())
        .map(|guest| (guest.id.as_str(), guest.oldest_ms))
        .collect();
    ensure!(
        behind.is_empty(),
        "{} guests had a replica older than {} s, in ms: {behind:?}",
        behind.len(),
        allowed.as_secs()
    );
    // Each guest is busy, so each period owes it a round.
    let periods = watched.as_secs() / allowed.as_secs();
    let owed = periods.saturating_sub(1) * count as u64;
    ensure!(
        commits >= owed,
        "{commits} replicas were committed, where at least {owed} were due"
    );
    let said = Duration::from_secs(u64::try_from(said_oldest).unwrap_or(0));
    ensure!(
        said >= period && said <= allowed,
        "the node said that the oldest replica was {said_oldest} s old, with rounds every {} s",
        period.as_secs()
    );
    Ok(())
}
