//! v10a.flush-memory-fails: the remote process dies at the memory read record's flush of a
//! device-served guest's pause; the pause seals without the record and the resume is whole.
//! Also the symbol finder the breakpoints at functions with no kill point of their own use.

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use agentrun_sdk::models::ResumeRequest;
use agentrun_vmm_ir::MemoryState;
use serde_json::json;

use crate::cell::{Cell, CellSetup};
use crate::ensure;
use crate::further::{pause, sh, vmm_of};
use crate::real::KillPoint;
use crate::runner::Outcome;
use crate::steps::{Ctx, id_of, model, state};

/// The read record's flush of a served memory device, by the backing that serves it.
const MEMORY_FLUSH: [&str; 3] = [
    "<agentrun_remote::driver::shared::Membership as agentrun_remote::backing::ServedBacking>::flush_reads",
    "<agentrun_remote::driver::shared::Paired as agentrun_remote::backing::ServedBacking>::flush_reads",
    "<agentrun_remote::driver::DeviceBacking as agentrun_remote::backing::ServedBacking>::flush_reads",
];

fn nm(binary: &Path, demangle: bool) -> Result<String, String> {
    let mut command = Command::new("nm");
    command.arg("--defined-only");
    if demangle {
        command.arg("-C");
    }
    let output = command
        .arg(binary)
        .output()
        .map_err(|e| format!("nm {}: {e}", binary.display()))?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() && !stderr.contains("no symbols") {
        return Err(format!("nm {}: {}", binary.display(), stderr.trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The linkage names of the functions of `binary` whose demangled names end with one of
/// `demangled`, in their order; none from a stripped binary.
pub(crate) fn linkage_names(binary: &Path, demangled: &[&str]) -> Result<Vec<String>, String> {
    let raw = nm(binary, false)?;
    let readable = nm(binary, true)?;
    let raw: Vec<&str> = raw.lines().collect();
    let readable: Vec<&str> = readable.lines().collect();
    ensure!(
        raw.len() == readable.len(),
        "nm listed {} symbols and {} demangled",
        raw.len(),
        readable.len()
    );
    Ok(demangled
        .iter()
        .filter_map(|name| {
            let at = readable.iter().position(|line| line.ends_with(name))?;
            raw[at].split_whitespace().nth(2).map(str::to_owned)
        })
        .collect())
}

const PATTERN: &str = "mkdir -p /mnt/mem && (mountpoint -q /mnt/mem || mount -t tmpfs -o size=48m tmpfs /mnt/mem) \
     && dd if=/dev/urandom of=/mnt/mem/pattern bs=1M count=32 2>/dev/null && md5sum /mnt/mem/pattern | cut -d' ' -f1";

pub fn flush_memory_fails() -> Outcome {
    crate::real::needs_real(
        "the read record is the remote process's, a process of its own only on a real backend",
    )?;
    let mut cell = Cell::new(&CellSetup {
        nodes: 2,
        replicas: 1,
        ..CellSetup::default()
    })?;
    let (client, template) = crate::r2::prepare_startup(&cell)?;
    let builder = (0..2)
        .find(|&at| {
            cell.nodes[at].control_log_holds("a startup checkpoint's first reads are recorded")
        })
        .ok_or("neither node recorded the startup checkpoint's first reads")?;
    let name = cell.nodes[builder].setup.name.clone();
    let answer = crate::rest::evacuate(&cell, &name, 30)?;
    ensure!(
        answer.status < 300,
        "the evacuation of {name} is refused: {} {}",
        answer.status,
        answer.body
    );
    let other = 1 - builder;
    let (id, sum) = cell.block_on(async {
        let created = client
            .create_sandbox(&model(json!({
                "source": {"kind": "restore", "from": {"kind": "startup"}, "template": template.to_string()},
                "delivery": {"warm": "never"}
            }))?)
            .await
            .ctx("a startup restore")?;
        let id = id_of(&created)?;
        let (code, sum) = sh(&client, &id, PATTERN).await?;
        ensure!(code == 0, "the pattern answered {code}");
        Ok::<_, String>((id, sum.trim().to_owned()))
    })?;
    let vmm = vmm_of(&cell.nodes[other], &id)?;
    let MemoryState::Layered { base, .. } = &vmm.manifest.memory else {
        return Err(format!(
            "the restore's memory is no layer: {:?}",
            vmm.manifest.memory
        ));
    };
    ensure!(
        std::fs::metadata(base.as_path()).is_ok_and(|meta| {
            std::os::unix::fs::FileTypeExt::is_block_device(&meta.file_type())
        }),
        "the restore's memory base {} is no device",
        base.as_path().display()
    );
    let kit = crate::real::kit()?;
    let symbols = linkage_names(&kit.agentrund, &MEMORY_FLUSH)?;
    let symbol = symbols.first().ok_or_else(|| {
        format!(
            "{} holds no flush of a read record",
            kit.agentrund.display()
        )
    })?;
    let remote = cell.nodes[other]
        .remote_pid()
        .ok_or("the node runs no remote process of its own")?;
    let point = KillPoint::arm_at(
        remote,
        "P8",
        symbol,
        &crate::node::log_path(&cell.nodes[other].root, "gdb-p8"),
    )?;
    let pausing = {
        let client = client.clone();
        cell.runtime
            .spawn(async move { pause(&client, &id, json!({})).await })
    };
    let reached = point.wait_held(Duration::from_secs(5));
    let paused = cell
        .block_on(pausing)
        .map_err(|e| format!("the pause's task: {e}"))?;
    if !reached {
        let _ = point.disarm();
        return Err(format!(
            "the pause asked no flush of the memory read record (issue 0096); it answered {paused:?}"
        ));
    }
    drop(point);
    let node = &mut cell.nodes[other];
    node.forget_remote();
    node.start_remote()?;
    let paused = paused?;
    ensure!(paused == "paused", "the pause answers `{paused}`");
    cell.block_on(async {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            match client
                .resume_sandbox(&id, &model::<ResumeRequest>(json!({}))?)
                .await
            {
                Ok(resumed) => {
                    ensure!(
                        state(&resumed) == "running",
                        "the resume answers `{}`",
                        state(&resumed)
                    );
                    break;
                }
                // The new remote process refuses backings while it recovers.
                Err(error) if error.status() == Some(503) && Instant::now() < deadline => {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
                Err(error) => return Err(format!("the resume: {error}")),
            }
        }
        let (_, again) = sh(&client, &id, "md5sum /mnt/mem/pattern | cut -d' ' -f1").await?;
        ensure!(
            again.trim() == sum,
            "the resumed guest reads {}, not {sum}",
            again.trim()
        );
        Ok(())
    })
}
