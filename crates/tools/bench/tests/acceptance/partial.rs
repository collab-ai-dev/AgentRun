//! v05.partial-writes. The two inputs a real guest reaches run through it: (e) a write that meets
//! a full filesystem under the delta root, and (d) a VMM killed inside the seal of a pause, after
//! which the node seals again and keeps the checkpoint. (a), (b), (c) and (f) run at the
//! copy-on-write engine on the scenario's filesystem, in a child killed before each of its calls
//! ([`engine`]).

pub mod engine;

use std::time::Duration;

use agentrun_sdk::models::ResumeRequest;
use serde_json::json;

use crate::ensure;
use crate::fixtures::{FsKind, LoopFs};
use crate::further::{sh, vmm_of};
use crate::node::{Node, NodeSetup};
use crate::real::KillPoint;
use crate::runner::Outcome;
use crate::steps::{Ctx, id_of, model, state, until_state};

/// Writes a 4 MiB file with direct I/O; answers its sum, read back past the page cache.
const KEPT: &str = "dd if=/dev/urandom of=/var/tmp/kept bs=1M count=4 oflag=direct 2>/dev/null \
     && dd if=/var/tmp/kept bs=1M iflag=direct 2>/dev/null | md5sum | cut -d' ' -f1";
const KEPT_SUM: &str =
    "dd if=/var/tmp/kept bs=1M iflag=direct 2>/dev/null | md5sum | cut -d' ' -f1";

/// The seal of a pause, in the VMM's copy-on-write engine.
const SEAL: &str = "agentrun_cow::engine::seal_generation";

pub fn partial_writes() -> Outcome {
    crate::real::needs_real(
        "a full filesystem under a real guest's drive, and a real VMM killed in its seal",
    )?;
    let dir = crate::node::short_dir("pw")?;
    let mut fs = LoopFs::new(dir.path(), "data", 3072, FsKind::Ext4)?;
    // (a), (b), (c) and (f) at the engine, on the ext4 filesystem the node's deltas live on.
    let mut faults = engine::cases(&fs.mount.join("v05-engine"));
    let mut setup = NodeSetup::standalone("node-a");
    setup.extra = format!(
        "\n[node]\ndata_dirs = [{:?}]\n",
        fs.mount.display().to_string()
    );
    let mut node = Node::new(setup)?;
    node.start()?;
    let client = node.client()?;
    // (e) A write that meets a full filesystem fails in the guest; what was kept stays.
    let id = node.block_on(async {
        let id = id_of(&crate::steps::create_running(&client).await?)?;
        let (code, sum) = sh(&client, &id, KEPT).await?;
        ensure!(code == 0, "the kept write answered {code}");
        Ok::<_, String>((id, sum.trim().to_owned()))
    })?;
    let (id, sum) = id;
    let left = fs.fill_full()?;
    eprintln!("(e) the filesystem is full with {left} bytes left");
    node.block_on(async {
        let (_, out) = sh(
            &client,
            &id,
            "dd if=/dev/urandom of=/var/tmp/overflow bs=1M count=64 oflag=direct 2>&1; echo exit=$?",
        )
        .await?;
        if !(out.contains("exit=1") && out.to_lowercase().contains("error")) {
            faults.push(format!("(e) a write past a full filesystem answered {out:?}"));
        }
        let (_, again) = sh(&client, &id, KEPT_SUM).await?;
        ensure!(again.trim() == sum, "(e) the kept file reads {}, not {sum}", again.trim());
        Ok::<_, String>(())
    })?;
    fs.empty()?;
    node.block_on(async {
        let _ = client.delete_sandbox(&id).await;
    });
    // (d) The VMM dies in its seal at a pause.
    let kit = crate::real::kit()?;
    let symbol = crate::readrecord::linkage_names(&kit.vmm, &[SEAL]).and_then(|symbols| {
        let named = symbols.into_iter().next();
        named.ok_or_else(|| format!("{} names no {SEAL}", kit.vmm.display()))
    });
    match symbol {
        Err(why) => faults.push(format!("(d) is not run: {why}")),
        Ok(symbol) => {
            let (id, sum) = node.block_on(async {
                let id = id_of(&crate::steps::create_running(&client).await?)?;
                let (code, sum) = sh(&client, &id, KEPT).await?;
                ensure!(code == 0, "(d) the kept write answered {code}");
                Ok::<_, String>((id, sum.trim().to_owned()))
            })?;
            let vmm = vmm_of(&node, &id)?;
            let point = KillPoint::arm_at(
                vmm.pid,
                "L1",
                &symbol,
                &crate::node::log_path(&node.root, "gdb-l1"),
            )?;
            let pausing = {
                let client = client.clone();
                node.runtime.spawn(async move {
                    let request = model(json!({}))?;
                    client
                        .pause_sandbox(&id, &request)
                        .await
                        .map(drop)
                        .map_err(|e| e.to_string())
                })
            };
            let reached = point.wait_held(Duration::from_secs(5));
            let paused = node
                .block_on(pausing)
                .map_err(|e| format!("(d) the pause's task: {e}"))?;
            if !reached {
                let _ = point.disarm();
                faults.push(format!(
                    "(d) the pause never reached the seal; it answered {paused:?}"
                ));
            }
            drop(point);
            let settled = node.block_on(async {
                let read = until_state(
                    &client,
                    &id,
                    &["paused", "running", "ended", "gone", "quarantined"],
                    Duration::from_secs(120),
                )
                .await?;
                Ok::<_, String>(read.map_or_else(|| "gone".to_owned(), |read| state(&read)))
            })?;
            match settled.as_str() {
                "paused" => node.block_on(async {
                    let resumed = client
                        .resume_sandbox(&id, &model::<ResumeRequest>(json!({}))?)
                        .await
                        .ctx("(d) resume")?;
                    ensure!(state(&resumed) == "running", "(d) the resume answers `{}`", state(&resumed));
                    let (_, again) = sh(&client, &id, KEPT_SUM).await?;
                    ensure!(again.trim() == sum, "(d) the kept file reads {}, not {sum}", again.trim());
                    Ok::<_, String>(())
                })?,
                "quarantined" => faults.push(
                    "(d) a VMM killed in its seal quarantined the sandbox instead of sealing again (issue 0151)"
                        .to_owned(),
                ),
                other => faults.push(format!("(d) after a VMM killed in its seal the sandbox is `{other}`")),
            }
        }
    }
    ensure!(faults.is_empty(), "{}", faults.join("; "));
    Ok(())
}
