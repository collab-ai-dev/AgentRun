//! named.shared-device-failure: guests of one startup checkpoint read their memory through one
//! device of their node's remote process, and the device ends under them while they write and read.
//! Another program of the host stops it: the driver ends its queues, which the process never asked
//! for. Both guests end, each with the reason that its backing was lost. A start that is asked for
//! at once joins no device that ends: its guest runs on another one. The failed device leaves the
//! host once nothing has it open.

use std::time::{Duration, Instant};

use agentrun_node_channel::remote::v1::BackingKind;
use agentrun_sdk::SandboxId;
use agentrun_sdk::models::CreateSandboxRequest;
use serde_json::json;

use crate::cell::{Cell, CellSetup};
use crate::ensure;
use crate::node::{Node, until};
use crate::runner::Outcome;
use crate::steps::{Ctx, exec, id_of, model};

/// How long the guests may take to end, and the device to leave the host.
const BOUND: Duration = Duration::from_secs(30);

/// A device, and the number that the host gives to no other disk.
type Device = (u32, u64);

/// The devices that guest `id` of `node` reads its memory through.
fn memory_of(node: &Node, id: &SandboxId) -> Result<Vec<Device>, String> {
    let wanted = id.to_string();
    let open = crate::hung::open_backings(node)?;
    Ok((open.iter())
        .filter(|backing| backing.sandbox == wanted && backing.kind == BackingKind::Memory as i32)
        .flat_map(|backing| &backing.devices)
        .map(|device| (device.device_id, device.disk_sequence))
        .collect())
}

fn stands((number, sequence): Device) -> bool {
    std::fs::read_to_string(format!("/sys/block/ublkb{number}/diskseq"))
        .is_ok_and(|now| now.trim() == sequence.to_string())
}

/// Stops device `number` as another program of the host would.
#[cfg(target_os = "linux")]
fn stop(number: u32) -> Outcome {
    use agentrun_ublk::ControlCommands as _;
    let control = agentrun_ublk::ControlThread::spawn(None).map_err(|e| e.to_string())?;
    (control.stop(number)).map_err(|errno| format!("the driver refuses the stop: errno {errno}"))
}

/// The devices are ublk devices, which Linux alone has.
#[cfg(not(target_os = "linux"))]
fn stop(_number: u32) -> Outcome {
    Err("no ublk device is on this host".to_owned())
}

/// Whether `node` ended the run of each of `ids` because its backing was lost: a keeper heard of
/// it, or the VMM that read through it exited first.
fn all_lost(node: &Node, ids: &[SandboxId]) -> bool {
    let mut lines = node.log_lines("control", "a backing was lost; its run ends");
    lines.extend(node.log_lines("control", "reason=\"backing_lost\""));
    (ids.iter()).all(|id| lines.iter().any(|line| line.contains(&id.to_string())))
}

pub fn shared_device_failure() -> Outcome {
    crate::real::needs_real("memory devices are ublk devices of the remote process")?;
    // A guest that starts once the node holds the checkpoint whole would read it from files.
    let cell = Cell::new(&CellSetup {
        nodes: 2,
        node: "\n[hydration]\nautomatic = false\n".to_owned(),
        ..CellSetup::default()
    })?;
    let (client, template) = crate::r2::prepare_startup(&cell, "base")?;
    // The cell pushes the new checkpoint to its nodes. A guest from before that reads all its memory
    // through a device, and one from after it only what the node holds in no file: they share none.
    until("each node has the pushed checkpoint", BOUND, || {
        let ready = "a pushed startup checkpoint is ready";
        (cell.nodes.iter()).all(|node| !node.log_lines("control", ready).is_empty())
    })?;
    let (reader, ids) = crate::outage::start_writers(&cell, &client, &template, "/usr")?;
    let node = &cell.nodes[reader];
    let of_each = (ids.iter().map(|id| memory_of(node, id))).collect::<Result<Vec<_>, _>>()?;
    let [failing] = of_each[0][..] else {
        return Err(format!("the first guest has the devices {of_each:?}"));
    };
    ensure!(
        ids.len() > 1 && of_each.iter().all(|devices| *devices == [failing]),
        "the guests share no memory device: {of_each:?}"
    );
    ensure!(stands(failing), "the host has no device {failing:?}");

    let asked = Instant::now();
    stop(failing.0)?;
    let next = cell.block_on(async {
        let request: CreateSandboxRequest = model(json!({"source": {
            "kind": "restore", "from": {"kind": "startup"}, "template": template.to_string()
        }}))?;
        let created = client
            .create_sandbox(&request)
            .await
            .ctx("the next start")?;
        let id = id_of(&created)?;
        let (code, _) = exec(&client, &id, &["true"]).await?;
        ensure!(code == 0, "the next guest answered {code}");
        Ok::<_, String>(id)
    })?;
    println!(
        "  a start that was asked for at once runs {:.1} s after the device's end",
        asked.elapsed().as_secs_f64()
    );

    until("each guest of the device ends for it", BOUND, || {
        all_lost(node, &ids)
    })
    .map_err(|why| {
        let said = node.log_lines("control", "a backing");
        format!("{why}: {ids:?}, and the node says {said:?}")
    })?;
    println!(
        "  {} guests ended {:.1} s after the device's end",
        ids.len(),
        asked.elapsed().as_secs_f64()
    );
    until("the failed device leaves the host", BOUND, || {
        !stands(failing)
    })?;
    // A run is told as ended before its VMM has gone.
    until("no VMM but the next guest's runs", BOUND, || {
        node.live_vmms() == 1
    })
    .map_err(|why| format!("{why}: {} run", node.live_vmms()))?;

    let of_next = memory_of(node, &next)?;
    ensure!(
        !of_next.is_empty() && !of_next.contains(&failing),
        "the next guest reads its memory through {of_next:?}, and {failing:?} failed"
    );
    let unasked = "agentrun_remote_ublk_queues_ended_unasked_total";
    let counted = node.remote_metrics()?.sum(unasked);
    ensure!(
        counted > 0.0,
        "the remote process counts no queue that ended unasked"
    );
    cell.block_on(async {
        let (code, _) = exec(&client, &next, &["true"]).await?;
        ensure!(code == 0, "the next guest answered {code} at last");
        client
            .delete_sandbox(&next)
            .await
            .ctx("the delete")
            .map(drop)
    })
}
