//! further.37-node-retired-for-good: a node whose guest stands on a device of its remote process
//! loses power and never comes back: its guest and its processes end, nobody tells the remote
//! process to close anything, and its directory is removed. The device stays with the host's
//! driver then, started and without a server, and whatever reads it or syncs the host waits for
//! ever. The next node that starts on the host deletes it, and its own guest runs on a device.

use std::os::unix::fs::{FileTypeExt as _, MetadataExt as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::ensure;
use crate::further::{major_minor, vmm_of};
use crate::node::{Host, Node, NodeSetup, until};
use crate::runner::Outcome;
use crate::steps::{Ctx, create_running, exec, id_of};

/// How long the sweep of the other node's remote process may take.
const BOUND: Duration = Duration::from_secs(60);

/// A device of the host's ublk driver.
#[derive(Debug)]
struct Device {
    /// Its directory in `/sys/block`.
    dir: PathBuf,
    /// The number that the host gives to one disk only, whatever its name.
    sequence: String,
}

impl Device {
    fn stands(&self) -> bool {
        std::fs::read_to_string(self.dir.join("diskseq")).is_ok_and(|now| now == self.sequence)
    }
}

/// The ublk devices that process `pid` has open. None of them is open here after it.
fn served_to(pid: u32) -> Result<Vec<Device>, String> {
    let mut found = Vec::new();
    for fd in std::fs::read_dir(format!("/proc/{pid}/fd"))
        .ctx("the VMM's descriptors")?
        .flatten()
    {
        let Ok(meta) = std::fs::metadata(fd.path()) else {
            continue;
        };
        if !meta.file_type().is_block_device() {
            continue;
        }
        let (major, minor) = major_minor(meta.rdev());
        let dir = std::fs::canonicalize(format!("/sys/dev/block/{major}:{minor}"))
            .ctx("a device's directory")?;
        let is_served = |dir: &Path| {
            (dir.file_name()).is_some_and(|name| name.to_string_lossy().starts_with("ublkb"))
        };
        if is_served(&dir) {
            let sequence = std::fs::read_to_string(dir.join("diskseq")).ctx("a device's number")?;
            found.push(Device { dir, sequence });
        }
    }
    Ok(found)
}

fn node(name: &str) -> Result<Node, String> {
    let mut node = Node::new(NodeSetup::serving_held(name))?;
    node.start()?;
    Ok(node)
}

/// Starts a guest of `node` and answers the devices it stands on.
fn guest_on_devices(node: &Node) -> Result<Vec<Device>, String> {
    let client = node.client()?;
    let id = node.block_on(async {
        let id = id_of(&create_running(&client).await?)?;
        let (code, _) = exec(&client, &id, &["true"]).await?;
        ensure!(code == 0, "the guest answered {code}");
        Ok::<_, String>(id)
    })?;
    let devices = served_to(vmm_of(node, &id)?.pid)?;
    ensure!(!devices.is_empty(), "the guest stands on no served device");
    Ok(devices)
}

pub fn retired_for_good() -> Outcome {
    crate::real::needs_real("a device outlives its server in a kernel's driver alone")?;
    let mut gone = node("node-a")?;
    let left = guest_on_devices(&gone)?;
    // The control process first: it would have the backing of an ended guest closed.
    gone.stop_control();
    if let Host::Real(host) = &gone.host {
        host.end_vmms(Duration::from_secs(10));
    }
    gone.stop();
    ensure!(
        left.iter().all(Device::stands),
        "the remote process took its devices with it, and a next one of the node finds none: {left:?}"
    );
    let system = gone.configuration.node.system_dir.clone();
    let aside = system.with_extension("gone");
    std::fs::rename(&system, &aside).ctx("taking the node's directory away")?;

    let swept = sweeps(&left);
    if swept.is_err() {
        // Only the node that the devices belong to can still take them from the host: it gets its
        // directory back, and its teardown closes them.
        std::fs::rename(&aside, &system).ctx("putting the node's directory back")?;
        gone.start_remote()?;
    }
    swept
}

/// Starts another node and waits until no device of `left` is on the host.
fn sweeps(left: &[Device]) -> Outcome {
    let asked = Instant::now();
    let other = node("node-b")?;
    until("the devices of the node that is gone go", BOUND, || {
        !left.iter().any(Device::stands)
    })?;
    println!(
        "  {} devices of the node that is gone are deleted {:.1} s after the other one started",
        left.len(),
        asked.elapsed().as_secs_f64()
    );
    let counted = other
        .remote_metrics()?
        .sum("agentrun_remote_gone_nodes_devices_total");
    ensure!(
        counted >= left.len() as f64,
        "the node counts {counted} devices of nodes that are gone, and {} were left",
        left.len()
    );
    let own = guest_on_devices(&other)?;
    ensure!(
        own.iter().all(Device::stands),
        "the other node's guest lost its device: {own:?}"
    );
    Ok(())
}
