//! The network's slots alone: the production slot book over a hub of its own, in a network
//! namespace of this bench. Nothing of the host's network changes, and no guest is there.
//!
//! - `hub`: the hub made, with its tables.
//! - `build`: a slot built by so many refill workers at once, TAP and elements.
//! - `claim`: a ready slot given to a run.
//! - `recycle`: a slot that its run gave back, made ready again under another generation.
//! - `sweep`: one pass over the generations that the recycles retired.
//!
//! With `--beside` some threads make and remove TAPs in another namespace all the while: the
//! kernel has one lock for the links of all namespaces, and whoever else uses it holds the node up.

#[derive(Clone, Debug, clap::Args)]
pub struct Args {
    /// The slots, at least as many as one sweep waits for.
    #[arg(long, default_value_t = 128, value_parser = clap::value_parser!(u32).range(64..=4096))]
    pub slots: u32,
    /// The workers that refill at once, as a node's `pool.slot.refill_workers`.
    #[arg(long, value_delimiter = ',', default_values_t = [1usize, 8])]
    pub workers: Vec<usize>,
    /// The threads that make and remove links in another namespace meanwhile.
    #[arg(long, default_value_t = 0)]
    pub beside: usize,
}

#[cfg(not(target_os = "linux"))]
pub fn run(_args: &Args) -> agentrun_bench::levels::error::Result<Vec<crate::cell::Cell>> {
    crate::cell::fail("the slots", "this system has no network namespaces")
}

#[cfg(target_os = "linux")]
pub use linux::run;

// Network namespaces, TAPs and nf_tables are Linux's.
#[cfg(target_os = "linux")]
mod linux {
    use std::path::Path;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    use agentrun_bench::levels::error::Result;
    use agentrun_daemon::native::kernel::LinuxHub;
    use agentrun_daemon::native::{HubKernel, SlotBook, SlotSettings, plan_digest};
    use agentrun_identity::{NodeId, NodeTag, SandboxId, TenantId};
    use agentrun_net::sys::{NetNamespace, TapQueue};
    use agentrun_net::{
        FragmentLimits, GuestLink, Halved, HostNames, HubLimits, HubPlan, HubSettings, HubTables,
        IfName, Ipam, IpamSettings, MarkRange, StockSettings, SweepPass, TapSettings,
    };
    use agentrun_network_policy::{Cidr, DirectSelectors};
    use parking_lot::Mutex;

    use super::Args;
    use crate::cell::{Cell, Named, fail, together};

    /// The longest that a step waits for work that ought to be there.
    const BOUND: Duration = Duration::from_secs(60);

    /// The names of network namespaces, gone with it.
    struct Names(Vec<String>);

    impl Drop for Names {
        fn drop(&mut self) {
            for name in &self.0 {
                let path = format!("/run/netns/{name}");
                let _ = rustix::mount::unmount(&path, rustix::mount::UnmountFlags::DETACH);
                let _ = std::fs::remove_file(&path);
            }
        }
    }

    pub fn run(args: &Args) -> Result<Vec<Cell>> {
        if !rustix::process::geteuid().is_root() {
            return fail("the slots", "a network namespace needs root");
        }
        let scratch = tempfile::tempdir().named("a directory for the stock's record")?;
        let mut cells = Vec::new();
        for &workers in &args.workers {
            let tag = format!("bench{}w{workers}", std::process::id());
            let (host, other) = (format!("{tag}-host"), format!("{tag}-beside"));
            let names = HostNames::new(NodeId::parse(&tag).named("a node")?);
            let _names = Names(vec![names.hub(), host.clone(), other.clone()]);
            let namespace = NetNamespace::create(&host).named("a namespace")?;
            let elsewhere = NetNamespace::create(&other).named("a namespace")?;
            let stop = AtomicBool::new(false);
            let (elsewhere, stop) = (&elsewhere, &stop);
            let of = std::thread::scope(|scope| {
                let beside: Vec<_> = (0..args.beside)
                    .map(|number| scope.spawn(move || links(elsewhere, number, stop)))
                    .collect();
                let of = namespace
                    .run(|| slots(names, args.slots, workers, scratch.path()))
                    .named("the namespace");
                stop.store(true, Ordering::Relaxed);
                for thread in beside {
                    match thread.join() {
                        Ok(made) => eprintln!("beside it: {} links", made?),
                        Err(_) => return fail("the links beside", "a thread panicked"),
                    }
                }
                of?
            })?;
            cells.extend(of);
        }
        Ok(cells)
    }

    /// Makes and removes a TAP in `namespace`, over and over. Answers how many.
    fn links(namespace: &NetNamespace, number: usize, stop: &AtomicBool) -> Result<u64> {
        namespace
            .run(|| {
                let name = IfName::new(format!("beside{number}")).named("a link's name")?;
                let mut made = 0;
                while !stop.load(Ordering::Relaxed) {
                    let link = TapQueue::create(&name, TapSettings::alone(1_500));
                    link.named("a link")?.destroy().named("a link's end")?;
                    made += 1;
                }
                Ok(made)
            })
            .named("the namespace beside")?
    }

    /// The steps of one book, in the namespace of the calling thread.
    fn slots(names: HostNames, slots: u32, workers: usize, scratch: &Path) -> Result<Vec<Cell>> {
        let pools = [
            Cidr::parse("10.240.0.0/16").named("a pool")?,
            Cidr::parse("fd42:7362:6e61::/48").named("a pool")?,
        ];
        let link = |text| {
            let cidr = Cidr::parse(text).named("the guest's link")?;
            GuestLink::of(cidr).named("the guest's link")
        };
        let ipam = Ipam::new(&IpamSettings {
            ipv4_pool: Some(pools[0]),
            ipv6_pool: Some(pools[1]),
            // Every slot, and the generations of its recycle until the sweep.
            max_network_slots: slots * 4,
            pooled_jails: 0,
            reuse_delay: Duration::from_secs(30),
        })
        .named("the pools")?;
        let (ipv4, ipv6) = (
            Some(link("169.254.0.20/30")?),
            Some(link("fd42:7362:6e62:ffff::/126")?),
        );
        let plan = HubPlan {
            names: names.clone(),
            mtu: 1_500,
            uplink: ipam.uplink(),
            ipv4,
            ipv6,
            pools: pools.to_vec(),
            fragments: FragmentLimits::default(),
            solicited: false,
        };
        let tables = HubTables::new(HubSettings {
            names: names.clone(),
            ipv4,
            ipv6,
            marks: MarkRange::DEFAULT,
            limits: HubLimits::default(),
            direct: DirectSelectors::default(),
            node_addresses: Vec::new(),
        });
        let begun = Instant::now();
        let hub: Arc<dyn HubKernel> = Arc::new(LinuxHub::ensure(&plan, &tables).named("the hub")?);
        let took = begun.elapsed();
        let mut cells = vec![Cell::of("hub", 1, &[took], took)];

        let count = slots as usize;
        let settings = SlotSettings {
            tap: plan.tap(),
            stock: StockSettings {
                low_watermark: count,
                high_watermark: count,
                refill_workers: workers,
                inline_builds: 1,
            },
            plan: plan_digest(&plan),
            record: scratch.join(format!("{}.json", names.hub())),
        };
        let book = SlotBook::new(names, tables, Arc::clone(&hub), ipam, settings)
            .named("the slot book")?;
        let (each, all) = worked(&book, workers, || book.ready() >= count)?;
        cells.push(Cell::of("build", workers, &each, all));

        let tenant = TenantId::parse("t0a1b2c3").named("a tenant")?;
        let tag = NodeTag::parse("n9x8y7w6").named("a node's tag")?;
        let sandbox = |number: usize| SandboxId::new(tenant, number as u128 + 1, tag);
        let taps = Mutex::new(std::collections::BTreeSet::new());
        let (each, all) = together(workers, count, |number| {
            let claimed = book
                .claim(sandbox(number), 1, Instant::now() + BOUND)
                .named("a claim")?;
            taps.lock().insert(claimed.tap.to_string());
            Ok(())
        })?;
        if taps.lock().len() != count {
            return fail("the claims", "two runs got one slot");
        }
        cells.push(Cell::of("claim", workers, &each, all));

        for number in 0..count {
            if book.release(&sandbox(number), 1).is_none() {
                return fail("a release", format!("run {number} held no slot"));
            }
        }
        let (each, all) = worked(&book, workers, || book.ready() >= count)?;
        cells.push(Cell::of("recycle", workers, &each, all));

        let Some(retired) = book.sweep_due() else {
            return fail("the sweep", "no pass is due after the recycles");
        };
        let begun = Instant::now();
        let generations = retired.iter().map(|retired| retired.generation).collect();
        let refused = hub.sweep(&SweepPass::new(generations)).named("the sweep")?;
        let took = begun.elapsed();
        if !refused.is_empty() {
            return fail("the sweep", format!("{refused:?}"));
        }
        eprintln!("the sweep took {} generations", retired.len());
        let pass = Halved {
            done: retired,
            alone: Vec::new(),
            again: Vec::new(),
        };
        book.pass_ended(&pass, took);
        cells.push(Cell::of("sweep", 1, &[took], took));
        book.close();
        Ok(cells)
    }

    /// Has `workers` threads do the book's work until `done`. Answers how long each piece of it
    /// took, and all of it.
    fn worked(
        book: &SlotBook,
        workers: usize,
        done: impl Fn() -> bool + Sync,
    ) -> Result<(Vec<Duration>, Duration)> {
        let begun = Instant::now();
        let took = Mutex::new(Vec::new());
        let worker = || -> Result<()> {
            while !done() {
                if begun.elapsed() > BOUND {
                    return fail("the stock", format!("{:?} after {BOUND:?}", book.counts()));
                }
                let started = Instant::now();
                match book.work_once() {
                    Some(Duration::ZERO) => took.lock().push(started.elapsed()),
                    // What is left is in another worker's hands.
                    _ => std::thread::sleep(Duration::from_micros(200)),
                }
            }
            Ok(())
        };
        std::thread::scope(|scope| {
            let running: Vec<_> = (0..workers.max(1)).map(|_| scope.spawn(worker)).collect();
            running.into_iter().try_for_each(|thread| {
                thread
                    .join()
                    .unwrap_or_else(|_| fail("a worker", "it panicked"))
            })
        })?;
        Ok((took.into_inner(), begun.elapsed()))
    }
}
