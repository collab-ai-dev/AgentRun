//! An evacuation into nodes that are nearly full. A move stops its guest only once its target
//! holds the guest's room, and the restore takes that room over in the step that admits it. So
//! however full the target is, and whoever asks for the same room meanwhile, no guest is stopped,
//! committed to a target and then refused there for want of room. An anchor counts the attempts:
//! its tenancy goes up by one with each node that a sandbox was given to.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use agentrun_launch::Charge;
use agentrun_sdk::{Client, SandboxId};
use serde_json::json;

use crate::cell::{Cell, CellSetup};
use crate::ensure;
use crate::node::Node;
use crate::paged::drain;
use crate::runner::Outcome;
use crate::steps::{Ctx, code_of, exec, id_of, model};

/// The memory of a guest that moves.
const MOVER_MIB: u64 = 128;
/// The most memory that one of the guests that fill a target takes.
const FILLER_MIB: u64 = 32_768;
/// The memory that is sold of each target before the evacuation starts, in thousandths.
const FULL_PERMILLE: u64 = 950;
/// The guests that a target keeps room for, however much memory the host has.
const PLACES_MAX: u64 = 16;
/// How long the evacuation may take. A move that no target had room for is started again after a
/// minute.
const MOVES_WITHIN: Duration = Duration::from_secs(240);
/// How many others ask for the same room at once, and for how long.
const RIVALS: u64 = 4;
const RIVALS_FOR: Duration = Duration::from_secs(30);

/// The memory that `node` sells, and what of it is not sold, in MiB.
fn memory(node: &Node) -> Result<(u64, u64), String> {
    room(node, Charge::memory_mib)
}

/// What `node` sells of one resource, and what of it is not sold.
fn room(node: &Node, quantity: fn(&Charge) -> u64) -> Result<(u64, u64), String> {
    let view = node.control()?.engine().ledger_view();
    let sold = quantity(&view.ceiling);
    let taken = [
        view.committed,
        view.offered,
        view.accepted,
        view.admitting,
        view.exiting,
    ];
    let taken: u64 = taken.iter().map(quantity).sum();
    Ok((sold, sold.saturating_sub(taken)))
}

/// Creates a guest of `mem_mib`; the refusal's words where no node has room for it.
async fn create(client: &Client, mem_mib: u64) -> Result<Result<SandboxId, String>, String> {
    let request = model(json!({"source": {
        "kind": "boot", "template": crate::node::TEMPLATE, "vcpus": 1, "mem_mib": mem_mib,
    }}))?;
    match client.create_sandbox(&request).await {
        Ok(created) => Ok(Ok(id_of(&created)?)),
        Err(error) if code_of(&error) == "capacity_unavailable" => Ok(Err(error.to_string())),
        Err(error) => Err(format!("a guest of {mem_mib} MiB: {error}")),
    }
}

/// The memory that stays free of a target which sells `sold`, where a guest is charged `charge`.
fn keeps(sold: u64, charge: u64) -> u64 {
    (sold * (1_000 - FULL_PERMILLE) / 1_000).min(PLACES_MAX * charge)
}

/// Fills the only open node until no more than what it keeps is free.
fn fill(cell: &Cell, client: &Client, node: &Node, charge: u64) -> Outcome {
    loop {
        let (sold, free) = memory(node)?;
        let keeps = keeps(sold, charge);
        // What a VMM takes beside its guest is charged too.
        let left = free.saturating_sub(keeps);
        let size = (left * 9 / 10).min(FILLER_MIB);
        if size < 64 {
            break;
        }
        let made = cell.block_on(create(client, size))?;
        ensure!(
            made.is_ok(),
            "{} has {left} MiB to fill and refuses {size}: {made:?}",
            node.setup.name
        );
    }
    let (sold, free) = memory(node)?;
    let taken = sold - free;
    ensure!(
        taken * 1_000 >= sold * (FULL_PERMILLE - 5),
        "{} sold {taken} of {sold} MiB",
        node.setup.name
    );
    Ok(())
}

pub fn full_targets() -> Outcome {
    crate::real::needs_sim("the scenario sells memory that no host of a real cell has")?;
    let cell = Cell::new(&CellSetup {
        nodes: 3,
        replicas: 1,
        // A guest is charged little beside its memory, so that many fit in what is left.
        node: format!(
            "{}[capacity.overhead]\nmemory_base_mib = 1\nmemory_per_guest_gib_mib = 1\nmemory_per_vcpu_mib = 1\nmemory_remote_mib = 1\n",
            crate::node::sim_room()
        ),
        ..CellSetup::default()
    })?;
    let client = cell.client_once(0)?;
    let (source, targets) = (&cell.nodes[0], [&cell.nodes[1], &cell.nodes[2]]);
    // One guest says what a guest that moves is charged; then the source gets as many as the
    // targets will have memory for beside what the others ask for, or as many as its own
    // processors and theirs take where the host has few for its memory.
    for node in targets {
        drain(node, "POST")?;
    }
    let (_, before) = memory(source)?;
    let (_, processors) = room(source, Charge::vcpu_millicores)?;
    let made = |mem_mib| {
        let made = cell.block_on(create(&client, mem_mib))?;
        made.map_err(|why| format!("the source has no room for {mem_mib} MiB: {why}"))
    };
    let mut movers = vec![made(MOVER_MIB)?];
    let charge = before - memory(source)?.1;
    let of_processors = processors - room(source, Charge::vcpu_millicores)?.1;
    let of_processors = of_processors.max(1);
    let (mut places, mut processors_left) = (0, 0);
    for node in targets {
        let sold = memory(node)?.0;
        places += keeps(sold, charge) / charge;
        // The guests that fill the target take processors of it too: the big ones, and a few
        // smaller ones for the rest.
        let fillers = sold / FILLER_MIB + 8;
        let left = room(node, Charge::vcpu_millicores)?.1 / of_processors;
        processors_left += left.saturating_sub(fillers);
    }
    places = places.min(processors / of_processors).min(processors_left);
    ensure!(
        places >= 20,
        "the targets keep room for {places} guests alone"
    );
    // Each of the others may hold one place and be giving another back.
    while (movers.len() as u64) < places - 2 * RIVALS {
        let more = made(MOVER_MIB);
        movers
            .push(more.map_err(|why| format!("after {} of {places} guests, {why}", movers.len()))?);
    }
    drain(source, "POST")?;
    for node in targets {
        drain(node, "DELETE")?;
        fill(&cell, &client, node, charge)?;
        drain(node, "POST")?;
    }
    let mut full = Vec::new();
    for node in targets {
        let (sold, free) = memory(node)?;
        full.push((sold - free) * 1_000 / sold);
        drain(node, "DELETE")?;
    }

    // Somebody else asks for the same room all the while, and gives back what it gets.
    let is_over = Arc::new(AtomicBool::new(false));
    let (got, refused) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)));
    let started = Instant::now();
    let rivals: Vec<_> = (0..RIVALS)
        .map(|_| {
            let (client, is_over) = (client.clone(), Arc::clone(&is_over));
            let (got, refused) = (Arc::clone(&got), Arc::clone(&refused));
            cell.runtime.spawn(async move {
                while !is_over.load(Ordering::Relaxed) && started.elapsed() < RIVALS_FOR {
                    match create(&client, MOVER_MIB).await {
                        Ok(Ok(id)) => {
                            got.fetch_add(1, Ordering::Relaxed);
                            let _ = client.delete_sandbox(&id).await;
                        }
                        Ok(Err(_)) | Err(_) => {
                            refused.fetch_add(1, Ordering::Relaxed);
                            tokio::time::sleep(Duration::from_millis(20)).await;
                        }
                    }
                }
            })
        })
        .collect();
    let answer = crate::rest::evacuate(&cell, &source.setup.name, MOVES_WITHIN.as_secs())?;
    ensure!(
        answer.status < 300,
        "the evacuation is refused: {} {}",
        answer.status,
        answer.body
    );
    let emptied = crate::node::until("the source is empty", MOVES_WITHIN, || {
        source.live_vmms() == 0
    });
    let took = started.elapsed();
    is_over.store(true, Ordering::Relaxed);
    cell.block_on(async {
        for rival in rivals {
            rival.await.ctx("a rival")?;
        }
        Ok::<_, String>(())
    })?;

    let mut attempts = Vec::with_capacity(movers.len());
    for id in &movers {
        let anchor = cell
            .anchor(&id.to_string())
            .unwrap_or(serde_json::Value::Null);
        let tenancy = anchor["tenancy"]
            .as_str()
            .and_then(|text| text.parse().ok());
        attempts.push(tenancy.unwrap_or(0_u64));
    }
    println!(
        "{} guests left their node for two that had sold {full:?} thousandths of their memory, in \
         {:.1} s, beside {} creates that got room and {} that did not; the nodes that each was \
         given to: {attempts:?}",
        movers.len(),
        took.as_secs_f64(),
        got.load(Ordering::Relaxed),
        refused.load(Ordering::Relaxed),
    );
    emptied?;
    ensure!(
        attempts.iter().all(|attempts| *attempts == 1),
        "a guest was stopped and committed to a node that then did not take it: {attempts:?}"
    );
    ensure!(
        got.load(Ordering::Relaxed) > 0,
        "nobody else asked for the room of the guests that moved"
    );
    cell.block_on(async {
        for id in &movers {
            let (code, _) = exec(&client, id, &["/bin/sh", "-c", "true"]).await?;
            ensure!(code == 0, "a moved guest's exec answered {code}");
        }
        Ok(())
    })
}
