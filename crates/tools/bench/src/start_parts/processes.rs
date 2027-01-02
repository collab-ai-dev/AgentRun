//! The VMM processes alone: the production process host makes them as a node does, each in its
//! cgroup leaf, its account, its Landlock ruleset and an empty network namespace. None has a VM.
//!
//! - `leaf`: a cgroup leaf kept ready for a spawn.
//! - `stock`: a process built for the stock, until its API socket listens.
//! - `take`: a start's process, from the stock.
//! - `spawn`: a start's process where the stock is empty.
//! - `end`: a process killed, until it is gone with its directories.
//!
//! Needs root, cgroup v2, a Firecracker binary, and a temporary directory that the VMMs' accounts
//! may pass through: theirs are others than the bench's.

use std::path::PathBuf;

#[derive(Clone, Debug, clap::Args)]
pub struct Args {
    /// The Firecracker binary.
    #[arg(long)]
    pub firecracker: PathBuf,
    /// The processes of each step.
    #[arg(long, default_value_t = 16, value_parser = clap::value_parser!(u32).range(1..=1024))]
    pub processes: u32,
    /// The threads that make or take processes at once.
    #[arg(long, value_delimiter = ',', default_values_t = [1usize, 8])]
    pub at_once: Vec<usize>,
}

#[cfg(not(target_os = "linux"))]
pub fn run(_args: &Args) -> agentrun_bench::levels::error::Result<Vec<crate::cell::Cell>> {
    crate::cell::fail("the processes", "a VMM process runs only on Linux")
}

#[cfg(target_os = "linux")]
pub use linux::run;

// Cgroups, Landlock and network namespaces are Linux's.
#[cfg(target_os = "linux")]
mod linux {
    use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use agentrun_bench::levels::error::Result;
    use agentrun_net::sys::NetNamespace;
    use agentrun_vmm_driver::jail::account::{AccountConfig, DEFAULT_ACCOUNT_BASE};
    use agentrun_vmm_driver::jail::cgroup::CgroupTree;
    use agentrun_vmm_driver::jail::ruleset::{RulesetInputs, negotiate};
    use agentrun_vmm_driver::jail::spawn::landlock_abi;
    use agentrun_vmm_driver::pool::PoolConfig;
    use agentrun_vmm_firecracker::host::{NodeHost, NodeHostConfig};
    use agentrun_vmm_firecracker::process::{LaunchRequest, Launched, VmmHost};
    use agentrun_vmm_ir::{JailNetwork, JailShape};
    use parking_lot::Mutex;

    use super::Args;
    use crate::cell::{Cell, Named, fail, together};

    /// The longest that one process takes to listen, or to end.
    const BOUND: Duration = Duration::from_secs(10);

    /// The node's cgroup tree and its empty network namespace, gone with it.
    struct Made {
        tree: CgroupTree,
        netns: PathBuf,
    }

    impl Drop for Made {
        fn drop(&mut self) {
            // A group goes only once the last process in it is gone.
            for name in self.tree.leaf_names().unwrap_or_default() {
                let _ = std::fs::remove_dir(self.tree.vms().join(name));
            }
            let _ = std::fs::remove_dir(self.tree.vms());
            let _ = std::fs::remove_dir(self.tree.root());
            let _ = rustix::mount::unmount(&self.netns, rustix::mount::UnmountFlags::DETACH);
            let _ = std::fs::remove_file(&self.netns);
        }
    }

    pub fn run(args: &Args) -> Result<Vec<Cell>> {
        if !rustix::process::geteuid().is_root() {
            return fail("the processes", "a process of another account needs root");
        }
        let count = args.processes as usize;
        let most = args.at_once.iter().copied().max().unwrap_or(1).max(1);
        let scratch = tempfile::tempdir().named("the node's directories")?;
        // The VMMs' accounts pass through it.
        std::fs::set_permissions(scratch.path(), std::fs::Permissions::from_mode(0o755))
            .named("the node's directories")?;
        let (system_dir, delta_root) = (scratch.path().join("system"), scratch.path().join("d"));
        for dir in [&system_dir, &delta_root, &delta_root.join("vms")] {
            std::fs::create_dir(dir).named("the node's directories")?;
        }
        let node = format!("bench{}", std::process::id());
        let made = Made {
            tree: CgroupTree::new(Path::new("/sys/fs/cgroup"), &node, &system_dir),
            netns: Path::new("/run/netns").join(&node),
        };
        made.tree.make().named("the node's cgroups")?;
        NetNamespace::create(&node).named("the empty namespace")?;
        // Theirs to run, wherever it was built.
        let binary = scratch.path().join("firecracker");
        std::fs::copy(&args.firecracker, &binary).named("the Firecracker binary")?;
        std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755))
            .named("the Firecracker binary")?;
        let kvm_gid = std::fs::metadata("/dev/kvm").named("/dev/kvm")?.gid();
        let shape = JailShape::new(JailNetwork::Isolated, false);
        let host = NodeHost::new(NodeHostConfig {
            system_dir,
            binary: binary.clone(),
            cgroups: made.tree.clone(),
            account: AccountConfig {
                base: DEFAULT_ACCOUNT_BASE,
                group_gid: kvm_gid,
                kvm_gid,
                core_dumps: false,
            },
            landlock_abi: negotiate(landlock_abi().named("Landlock")?).named("Landlock")?,
            ruleset: RulesetInputs {
                vmm_binary: binary,
                devices: vec![PathBuf::from("/dev/kvm")],
                ..RulesetInputs::default()
            },
            delta_roots: vec![delta_root],
            netns: made.netns.clone(),
            max_sandbox_connections: 16,
            direct_io: false,
            given_back_huge_pages: false,
            shadow_pages: false,
            pool: PoolConfig {
                low_watermark: count,
                high_watermark: count,
                refill_concurrency: most,
                // No start runs while the stock is built.
                hot_grace: Duration::ZERO,
                ..PoolConfig::default()
            },
            stock: vec![shape],
            spawn_threads: most,
            ready_leaves: count,
            api_ready: BOUND,
            change_owners: true,
        })
        .named("the process host")?;
        let cells = steps(&host, shape, count, &args.at_once);
        host.shutdown();
        cells
    }

    fn steps(
        host: &Arc<NodeHost>,
        shape: JailShape,
        count: usize,
        at_once: &[usize],
    ) -> Result<Vec<Cell>> {
        let mut cells = Vec::new();
        for (round, &threads) in at_once.iter().enumerate() {
            let (each, all) = leaves(host, count)?;
            if round == 0 {
                cells.push(Cell::of("leaf", 1, &each, all));
            }
            let (each, all) = stocked(host, threads, count)?;
            cells.push(Cell::of("stock", threads, &each, all));
            for (step, pooled) in [("take", true), ("spawn", false)] {
                let units = Mutex::new(Vec::new());
                let launched = together(threads, count, |_| {
                    let request = LaunchRequest {
                        shape,
                        tap_queues: Vec::new(),
                        chain_dir: None,
                        deadline: Instant::now() + BOUND,
                    };
                    let unit = host.launch(request).named("a launch")?;
                    let as_asked = unit.pooled == pooled;
                    units.lock().push(unit);
                    match as_asked {
                        true => Ok(()),
                        false => fail(step, format!("a process came with pooled {}", !pooled)),
                    }
                });
                // What was made ends, whatever became of the step.
                let units = units.into_inner();
                let ended = together(1, units.len(), |number| match units.get(number) {
                    Some(unit) => end(host, unit),
                    None => Ok(()),
                });
                let (each, all) = launched?;
                cells.push(Cell::of(step, threads, &each, all));
                let (each, all) = ended?;
                if step == "take" && round == 0 {
                    cells.push(Cell::of("end", 1, &each, all));
                }
                if pooled {
                    // A spawn finds ready leaves, as on a node.
                    leaves(host, count)?;
                }
            }
        }
        Ok(cells)
    }

    /// Makes the ready leaves up to `count`, as the leaves' keeper does between starts.
    fn leaves(host: &NodeHost, count: usize) -> Result<(Vec<Duration>, Duration)> {
        let begun = Instant::now();
        let mut each = Vec::new();
        while host.ready_leaves() < count {
            let (before, started) = (host.ready_leaves(), Instant::now());
            if begun.elapsed() > BOUND {
                return fail("the leaves", format!("{before} of {count} after {BOUND:?}"));
            }
            host.leaf_pass();
            if host.ready_leaves() > before {
                each.push(started.elapsed());
            }
        }
        Ok((each, begun.elapsed()))
    }

    /// Has `threads` threads build the stock of `count` processes.
    fn stocked(host: &NodeHost, threads: usize, count: usize) -> Result<(Vec<Duration>, Duration)> {
        let begun = Instant::now();
        let (each, all) = together(threads, count, |_| {
            while !host.refill_one() {
                if begun.elapsed() > BOUND {
                    return fail("the stock", "nothing more is built");
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            Ok(())
        })?;
        // A build that failed is told in the node's log alone.
        match host.stock_depth().map_or(0, |stock| stock.ready) {
            ready if ready == count => Ok((each, all)),
            ready => fail(
                "the stock",
                format!("{ready} of {count} processes stand in it"),
            ),
        }
    }

    /// Ends a process that no VM came to, with all that it had.
    fn end(host: &NodeHost, unit: &Launched) -> Result<()> {
        unit.process.kill().named("a kill")?;
        if unit.process.exit().wait(BOUND).is_none() {
            return fail("a process", "it did not end after its kill");
        }
        unit.run_dir.remove().named("a run directory")?;
        host.retire(unit.leaf.clone(), false);
        for dir in &unit.own_dirs {
            std::fs::remove_dir_all(dir).named("a VMM's directory")?;
        }
        Ok(())
    }
}
