//! r1.burst.1000: 1,000 creates at once of a 2 vCPU / 4 GiB startup checkpoint on one node of
//! the release's host class: every one runs, each is a guest of its own, nothing is left after
//! the deletes.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use agentrun_sdk::{Client, SandboxId};
use tokio::task::JoinSet;

use crate::ensure;
use crate::further::{build_startup_at, startup_restore};
use crate::node::{Node, NodeSetup, TEMPLATE};
use crate::runner::Outcome;
use crate::steps::{exec, id_of};

const CREATES: usize = 1000;
const VCPUS: u32 = 2;
const MEM_MIB: u64 = 4096;
const CREATE_BOUND: Duration = Duration::from_secs(1200);
/// The release's host class.
const HOST_MEMORY_GIB: u64 = 256;
/// Sandboxes checked at once.
const WAVE: usize = 100;

fn mem_available() -> u64 {
    std::fs::read_to_string("/proc/meminfo")
        .unwrap_or_default()
        .lines()
        .find_map(|line| {
            line.strip_prefix("MemAvailable:")?
                .split_whitespace()
                .next()?
                .parse::<u64>()
                .ok()
        })
        .map_or(0, |kib| kib << 10)
}

/// Raises the soft limit of open files to the hard one: a thousand guests' connections.
fn raise_open_files() {
    let limit = rustix::process::getrlimit(rustix::process::Resource::Nofile);
    let _ = rustix::process::setrlimit(
        rustix::process::Resource::Nofile,
        rustix::process::Rlimit {
            current: limit.maximum,
            maximum: limit.maximum,
        },
    );
}

/// A create retried while the node asks for it, up to the bound.
async fn create(client: Client, deadline: Instant) -> Result<SandboxId, String> {
    let request = startup_restore()?;
    loop {
        match client.create_sandbox(&request).await {
            Ok(created) => return id_of(&created),
            Err(error) => {
                let text = format!("{} {error}", error.status().unwrap_or(0));
                if (text.starts_with("503") || text.contains("retry")) && Instant::now() < deadline
                {
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    continue;
                }
                return Err(text);
            }
        }
    }
}

/// The sandbox's machine ID, where it is usable: it runs commands and names the template.
async fn usable(client: Client, id: SandboxId) -> Result<String, String> {
    let read = client
        .get_sandbox(&id)
        .await
        .map_err(|e| format!("{id}: {e}"))?;
    let read = serde_json::to_value(&read).map_err(|e| e.to_string())?;
    ensure!(
        read["template"]
            .as_str()
            .is_some_and(|t| t.contains(TEMPLATE)),
        "{id} names the template {}",
        read["template"]
    );
    let (code, out) = exec(&client, &id, &["cat", "/etc/machine-id"]).await?;
    ensure!(
        code == 0 && !out.trim().is_empty(),
        "{id}'s machine ID answered {code}"
    );
    Ok(out.trim().to_owned())
}

pub fn burst_1000() -> Outcome {
    crate::real::needs_real(
        "the pass condition is a count of real KVM guests on the release's host class",
    )?;
    if mem_available() < HOST_MEMORY_GIB << 30 {
        return Err(format!(
            "{}1,000 guests of 4 GiB want a host of {HOST_MEMORY_GIB} GiB; this one has {} GiB available",
            crate::real::NEEDS_HOST,
            mem_available() >> 30
        ));
    }
    raise_open_files();
    let mut setup = NodeSetup::standalone("node-a");
    let plane = crate::slot::plane(&setup.name)?;
    // 4,096 transit generations; an overcommit of 9 admits only about 850 guests.
    setup.extra = format!(
        "\n[admission]\nmax_network_slots = 1100\n[capacity.memory]\novercommit = 16\n[network.native]\nipv4_cidr = \"10.{}.0.0/19\"\n",
        40 + plane
    );
    let mut node = Node::new(setup)?;
    node.start()?;
    build_startup_at(&node, VCPUS, MEM_MIB, Duration::from_secs(300))?;
    let client = node.client()?;
    let mut faults = Vec::new();
    let started = Instant::now();
    let deadline = started + CREATE_BOUND;
    let (made, failed) = node.block_on(async {
        let mut creates = JoinSet::new();
        for _ in 0..CREATES {
            creates.spawn(create(client.clone(), deadline));
        }
        let mut made = Vec::new();
        let mut failed = Vec::new();
        while let Some(answer) = creates.join_next().await {
            match answer {
                Ok(Ok(id)) => made.push(id),
                Ok(Err(error)) => failed.push(error),
                Err(error) => failed.push(error.to_string()),
            }
        }
        (made, failed)
    });
    eprintln!(
        "{} of {CREATES} creates ran in {:?}; {} failed",
        made.len(),
        started.elapsed(),
        failed.len()
    );
    if !failed.is_empty() {
        faults.push(format!(
            "{} creates failed, the first: {:?}",
            failed.len(),
            failed.iter().take(3).collect::<Vec<_>>()
        ));
    }
    let (ids, unusable) = node.block_on(async {
        let mut ids = Vec::new();
        let mut unusable = Vec::new();
        for wave in made.chunks(WAVE) {
            let mut checks = JoinSet::new();
            for id in wave {
                checks.spawn(usable(client.clone(), *id));
            }
            while let Some(answer) = checks.join_next().await {
                match answer {
                    Ok(Ok(machine)) => ids.push(machine),
                    Ok(Err(error)) => unusable.push(error),
                    Err(error) => unusable.push(error.to_string()),
                }
            }
        }
        (ids, unusable)
    });
    if !unusable.is_empty() {
        faults.push(format!(
            "{} sandboxes are not usable: {:?}",
            unusable.len(),
            unusable.iter().take(3).collect::<Vec<_>>()
        ));
    }
    let unique: BTreeSet<&String> = ids.iter().collect();
    if unique.len() != ids.len() {
        faults.push(format!(
            "{} sandboxes share {} machine IDs: they are not guests of their own",
            ids.len(),
            unique.len()
        ));
    }
    node.block_on(async {
        for wave in made.chunks(WAVE) {
            let mut deletes = JoinSet::new();
            for id in wave {
                let client = client.clone();
                let id = *id;
                deletes.spawn(async move { client.delete_sandbox(&id).await.map(drop) });
            }
            while deletes.join_next().await.is_some() {}
        }
    });
    if crate::node::until(
        "every VMM ends after the deletes",
        Duration::from_secs(300),
        || node.live_vmms() == 0,
    )
    .is_err()
    {
        faults.push(format!(
            "{} VMMs are left 300 s after the deletes",
            node.live_vmms()
        ));
    }
    faults.push(
        "the burst of 20 templates in turn is not run: the kit holds no application templates"
            .to_owned(),
    );
    ensure!(faults.is_empty(), "{}", faults.join("; "));
    Ok(())
}
