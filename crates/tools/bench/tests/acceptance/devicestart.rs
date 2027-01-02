//! further.35-held-at-a-device-start: the node boots its first guest on a device that serves the
//! template's disk. The remote process stands still once the device is started and no record names
//! it, and the control process is killed and started meanwhile. The start that was asked for is gone
//! then. The remote process goes on with it, and nobody takes its device. The next boot of the
//! template runs on a device all the same, and the first one leaves no backing and no VMM.

use std::time::{Duration, Instant};

use serde_json::json;

use crate::ensure;
use crate::further::vmm_of;
use crate::node::{Node, NodeSetup, TENANT_TOKEN, log_path, until};
use crate::real::Hold;
use crate::runner::Outcome;
use crate::steps::{Ctx, create_running, exec, id_of};

/// The step between the start of a device and the record of it, in the remote process.
const STARTED: &str = "agentrun_remote::kp::kp_rs3";
/// How long a start, a hold and a restart may take.
const BOUND: Duration = Duration::from_secs(60);

pub fn held_at_a_device_start() -> Outcome {
    crate::real::needs_real(
        "the remote process is one of its own, and its devices are a kernel's",
    )?;
    // No device of the template's disk is started before the first boot asks for one.
    let mut node = Node::new(NodeSetup::serving_held("node-a"))?;
    node.start()?;
    let remote = (node.remote_pid()).ok_or("the node runs no remote process of its own")?;
    let hold = Hold::arm(remote, "RS3", STARTED, &log_path(&node.root, "gdb-rs3"))?;
    let api = node.api;
    let first = std::thread::spawn(move || {
        let request = json!({"source": {"kind": "boot", "template": "base"}});
        let path = "/v1/sandboxes";
        crate::raw::call_within(api, "POST", path, TENANT_TOKEN, &[], Some(&request), BOUND)
    });
    ensure!(
        hold.wait_held(BOUND),
        "the first boot started no device that serves the template's disk"
    );
    let asked = Instant::now();
    node.restart()?;
    println!(
        "  the control process serves {:.1} s after its restart, the remote process held",
        asked.elapsed().as_secs_f64()
    );
    let lost = first.join().map_err(|_| "the create's call ended")?;
    ensure!(
        lost.as_ref().map_or(true, |answer| answer.status >= 500),
        "the create whose node was killed answered {lost:?}"
    );
    hold.release();

    let client = node.client()?;
    let asked = Instant::now();
    let id = node.block_on(async {
        let id = id_of(&create_running(&client).await?)?;
        let (code, _) = exec(&client, &id, &["true"]).await?;
        ensure!(code == 0, "the guest answered {code}");
        Ok::<_, String>(id)
    })?;
    println!(
        "  a boot runs {:.1} s after the remote process went on",
        asked.elapsed().as_secs_f64()
    );
    let vmm = vmm_of(&node, &id)?;
    let of_run = crate::trims::Disks::of(&node)?.chain(vmm.backend_id);
    let served = std::fs::read_to_string(of_run.join("served.json"))
        .ctx("the record of what serves the run")?;
    let served: serde_json::Value = serde_json::from_str(&served).ctx("that record")?;
    ensure!(
        (served["disks"].as_array()).is_some_and(|disks| !disks.is_empty()),
        "no device serves the run's disk: {served}"
    );
    // What the lost start opened goes, and what the guest stands on stays.
    let wanted = id.to_string();
    let mut open = Vec::new();
    until("only the running guest has a backing", BOUND, || {
        open = (crate::hung::open_backings(&node)
            .unwrap_or_default()
            .into_iter())
        .filter(|backing| !backing.ended)
        .map(|backing| backing.sandbox)
        .collect();
        open == [wanted.clone()]
    })
    .map_err(|why| format!("{why}: {open:?}"))?;
    ensure!(
        node.live_vmms() == 1,
        "{} VMMs run beside the one guest",
        node.live_vmms()
    );
    node.block_on(async { client.delete_sandbox(&id).await.ctx("the delete").map(drop) })
}
