//! further.34-guest-that-hangs, and what a burst does with such a guest: long before the burst has
//! to end, each VMM whose guest has not ended its part is described while it still
//! hangs, and again a little later. What is told is the state and kernel stack of its threads, the
//! end of its log, and what the remote process has open for it. Torn down, it can say none of it.

use std::collections::BTreeSet;
use std::future::Future;
use std::path::PathBuf;
use std::time::Duration;

use agentrun_node_channel::remote::v1::BackingSummary;
use agentrun_vmm_driver::spawn::SpawnDiagnostics;
use agentrun_vmm_driver::vmm_log::VMM_LOG_FILE;
use tokio::time::{Instant, timeout_at};

use crate::ensure;
use crate::further::{Vmm, running};
use crate::node::{Host, Node};
use crate::runner::Outcome;
use crate::steps::{create_running, exec, id_of};

/// VMMs described at most at a look: a burst that hangs as a whole says the same of each.
const MOST: usize = 4;
/// From the first look to the second: what differs between them still moves.
const AGAIN: Duration = Duration::from_secs(2);

/// Drives `work` for `bound`. Where it still runs after `late`, `look` says what hangs, twice.
/// Answers what the work gave within the bound, and what was seen.
pub(crate) async fn watched<T>(
    late: Duration,
    bound: Duration,
    work: impl Future<Output = T>,
    look: impl Fn() -> Vec<String>,
) -> (Option<T>, Vec<String>) {
    let begun = Instant::now();
    tokio::pin!(work);
    if let Ok(done) = timeout_at(begun + late, &mut work).await {
        return (Some(done), Vec::new());
    }
    let mut seen = look();
    if let Ok(done) = timeout_at(Instant::now() + AGAIN, &mut work).await {
        return (Some(done), seen);
    }
    seen.extend(look());
    (timeout_at(begun + bound, work).await.ok(), seen)
}

/// What the running VMMs of `nodes` do whose sandboxes `ended` does not name.
pub(crate) fn look<'a>(
    nodes: impl IntoIterator<Item = &'a Node>,
    ended: &BTreeSet<String>,
) -> Vec<String> {
    let mut seen = Vec::new();
    for node in nodes {
        let hangs: Vec<Vmm> = match running(node) {
            Ok(vmms) => (vmms.into_iter())
                .filter(|vmm| !ended.contains(&vmm.manifest.owner_lease.sandbox_id.to_string()))
                .collect(),
            Err(reason) => {
                seen.push(reason);
                continue;
            }
        };
        if hangs.is_empty() {
            continue;
        }
        let open = open_backings(node);
        seen.extend((hangs.iter().take(MOST)).map(|vmm| describe(node, vmm, &open)));
        if hangs.len() > MOST {
            let name = &node.setup.name;
            seen.push(format!("{name}: {} more hang", hangs.len() - MOST));
        }
    }
    seen
}

/// What the remote process of `node` has open, or why that is not known.
pub(crate) fn open_backings(node: &Node) -> Result<Vec<BackingSummary>, String> {
    let socket: PathBuf = node.configuration.node.run_dir.join("remote.sock");
    // The channel drives a runtime of its own, which no thread of another one may.
    std::thread::spawn(move || {
        agentrun_node::subsystems::RemoteChannel::new(&socket)
            .list()
            .map_err(|error| error.to_string())
    })
    .join()
    .unwrap_or_else(|_| Err("the question ended without an answer".to_owned()))
}

fn describe(node: &Node, vmm: &Vmm, open: &Result<Vec<BackingSummary>, String>) -> String {
    let sandbox = vmm.manifest.owner_lease.sandbox_id.to_string();
    let leaf = match &node.host {
        Host::Real(host) => Some(host.leaf(vmm.backend_id)),
        Host::Sim(_) => None,
    };
    let log = (node.configuration.node.system_dir)
        .join("vms")
        .join(vmm.backend_id.to_string())
        .join(VMM_LOG_FILE);
    let process = SpawnDiagnostics::collect(vmm.pid, leaf.as_deref(), Some(&log));
    let backings = match open {
        Ok(open) => (open.iter())
            .filter(|backing| backing.sandbox == sandbox)
            .map(|backing| {
                let devices: Vec<String> = (backing.devices.iter())
                    .map(|device| format!("{} answered {}", device.device_id, device.answered))
                    .collect();
                let ended = if backing.ended { ", ended" } else { "" };
                format!("{} [{}]{ended}", backing.incarnation, devices.join(", "))
            })
            .collect::<Vec<_>>()
            .join("; "),
        Err(reason) => format!("unknown: {reason}"),
    };
    format!(
        "{}: {sandbox} hangs in VMM {} (process {}): {}; what the remote process has open for it: {backings}",
        node.setup.name,
        vmm.backend_id,
        vmm.pid,
        process.render(),
    )
}

/// Three guests are asked at once, and the VMM of one stands still: the burst names that one alone
/// while it hangs, and ends once it goes on.
pub fn a_guest_that_hangs() -> Outcome {
    const BOUND: Duration = Duration::from_secs(16);
    crate::real::needs_real("a VMM's threads are looked at")?;
    let node = Node::standalone("node-a")?;
    let client = node.client()?;
    node.block_on(async {
        let mut guests = Vec::new();
        for _ in 0..3 {
            guests.push(id_of(&create_running(&client).await?)?);
        }
        let hangs = guests.first().ok_or("no guest")?;
        let vmm = crate::further::vmm_of(&node, hangs)?;
        ensure!(node.host.stop_vmm(vmm.backend_id), "no VMM to stop");
        let ended = std::cell::RefCell::new(BTreeSet::new());
        let asked = futures_util::future::join_all(guests.iter().map(|id| {
            let (client, ended) = (&client, &ended);
            async move {
                let answer = exec(client, id, &["true"]).await;
                ended.borrow_mut().insert(id.to_string());
                answer.map(|(code, _)| code)
            }
        }));
        // It goes on between the second look and the burst's end.
        let goes_on = async {
            tokio::time::sleep(BOUND * 3 / 4).await;
            node.host.continue_vmm(vmm.backend_id);
        };
        let burst = async { tokio::join!(asked, goes_on).0 };
        let (answers, seen) =
            watched(BOUND / 2, BOUND, burst, || look([&node], &ended.borrow())).await;
        for what in &seen {
            println!("  {what}");
        }
        node.host.continue_vmm(vmm.backend_id);
        ensure!(
            seen.len() == 2,
            "{} looks saw a guest that hangs",
            seen.len()
        );
        for what in &seen {
            ensure!(
                what.contains(&hangs.to_string()) && what.contains("(stopped)"),
                "the look does not say that {hangs} is stopped: {what}"
            );
            let threads = what.matches(".stat=").count();
            ensure!(threads > 2, "the look names {threads} threads: {what}");
        }
        let answers = answers.ok_or("the burst did not end though its guest went on")?;
        ensure!(
            answers.iter().all(|answer| answer == &Ok(0)),
            "the guests answered {answers:?}"
        );
        Ok(())
    })
}
