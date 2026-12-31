//! `agentrun-bench-kvm-guest`: what one guest costs on this host's KVM.
//!
//! It boots a guest under Firecracker alone, with the flags, the tools drive and the agent of a
//! node, and:
//!
//! - times work in the guest through its agent, from the host;
//! - reads the memory that the guest holds on the host at rest and after its work, with its CPUs
//!   paused for the read: the VMM's own, and the page tables that KVM keeps for it;
//! - takes its snapshot and restores it from the host's page cache, one alone or many together,
//!   over the memory file or over a layer of a given number of runs, and ends them together.
//!
//! The report names the module that serves `/dev/kvm`: two runs on one machine, one under
//! `kvm_pvm` and one under a vendor's module, compare the two kinds. Take them in turn over
//! several starts of the machine, since other load on it changes over the hours; and compare a
//! machine that is a guest itself only with itself. No node, no pool, no network and no pager.
//!
//! Exit codes: 0 the run ended; 2 the flags were refused; 3 the run failed.

#![forbid(unsafe_code)]

mod host;
mod layers;
mod report;
mod vmm;
mod work;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Barrier};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use agentrun_allocator as _;
use agentrun_bench::head::Head;
use agentrun_bench::levels::error::{
    EXIT_FAILED, LevelsError, NodeSnafu, ReportSnafu, Result, UsageSnafu, WriteReportSnafu,
};
use agentrun_guest_wire::Hello;
use agentrun_guest_wire::operations::RestoreSeed;
use clap::Parser;
use snafu::{ResultExt, ensure};

use crate::report::{Report, Restore, Run};
use crate::vmm::{Saved, Vmm};

/// What one guest costs on this host's KVM.
#[derive(Clone, Debug, Parser)]
#[command(name = "agentrun-bench-kvm-guest", version)]
struct Args {
    /// The Firecracker of this tree.
    #[arg(long)]
    firecracker: PathBuf,
    /// The guest's kernel; on a PVM host one of the recipe `pvm-x86_64`.
    #[arg(long)]
    kernel: PathBuf,
    /// The tools drive, with the agent and the guest's init. Every guest shares it: read-only.
    #[arg(long)]
    tools: PathBuf,
    /// The read-only layer of the guest's root. Every guest shares it: read-only.
    #[arg(long)]
    lower: PathBuf,
    /// The writable disk over it, of which each guest gets a copy: a template's, or an ext4 image
    /// with the directories `direct`, `upper` and `work`.
    #[arg(long)]
    upper: PathBuf,
    /// Where the guests' directories go; a short path, since each holds sockets.
    #[arg(long)]
    work_dir: PathBuf,
    #[arg(long, default_value_t = 2)]
    vcpus: u32,
    #[arg(long, default_value_t = 1_024)]
    memory_mib: u64,
    /// The boots that are timed; the last one's guest does the work.
    #[arg(long, default_value_t = 3)]
    boots: u32,
    /// The rounds of the work.
    #[arg(long, default_value_t = 5)]
    rounds: u32,
    /// How long the guest rests before its memory at rest is read.
    #[arg(long, default_value_t = 5)]
    idle_secs: u64,
    /// What one piece of the work writes to the guest's memory.
    #[arg(long, default_value_t = 256)]
    tmpfs_mib: u64,
    /// The restores of each kind.
    #[arg(long, default_value_t = 5)]
    restores: u32,
    /// The kinds of restores by the runs of the layer they map; 0 maps the memory file alone.
    #[arg(long, value_delimiter = ',', default_values_t = [0])]
    layered_runs: Vec<u64>,
    /// The kinds of restores by how many begin together.
    #[arg(long, value_delimiter = ',', default_values_t = [1])]
    together: Vec<usize>,
    /// What a node has a VMM do before it knows its guest, and this run does not.
    #[arg(long, value_enum, value_delimiter = ',')]
    without: Vec<Ahead>,
    /// Words after a node's own on the guest's command line.
    #[arg(long, default_value = "")]
    extra_boot_args: String,
    /// A control group with the memory controller for its children: each VMM gets one of its own
    /// there, whose page tables are read.
    #[arg(long)]
    cgroup: Option<PathBuf>,
    /// Writes the report to this file instead of standard output.
    #[arg(long, value_name = "FILE")]
    output: Option<PathBuf>,
    /// The operator attests that this host runs nothing else for the run.
    #[arg(long)]
    exclusive_host: bool,
}

/// What a VMM does before it knows its guest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
enum Ahead {
    /// It makes its VM.
    Vm,
    /// It makes its threads.
    Threads,
}

impl Args {
    /// The VMM's flags for what it does ahead.
    fn flags(&self) -> Vec<&'static str> {
        [
            (Ahead::Vm, "--create-vm-ahead"),
            (Ahead::Threads, "--threads-ahead"),
        ]
        .into_iter()
        .filter(|(ahead, _)| !self.without.contains(ahead))
        .map(|(_, flag)| flag)
        .collect()
    }

    /// The same arguments with whole paths, since a VMM runs in a directory of its own.
    fn resolved(mut self) -> Result<Self> {
        ensure!(
            cfg!(target_os = "linux") && Path::new("/dev/kvm").exists(),
            UsageSnafu {
                message: "a guest needs Linux and /dev/kvm",
            }
        );
        ensure!(
            self.boots > 0 && self.rounds > 0 && !self.together.contains(&0),
            UsageSnafu {
                message: "--boots, --rounds and --together take positive numbers",
            }
        );
        for path in [
            &mut self.firecracker,
            &mut self.kernel,
            &mut self.tools,
            &mut self.lower,
            &mut self.upper,
            &mut self.work_dir,
        ] {
            let whole = path.canonicalize();
            *path = whole.map_err(|error| usage(format!("{}: {error}", path.display())))?;
        }
        for path in [&self.tools, &self.lower] {
            let writable = std::fs::metadata(path)
                .map(|metadata| !metadata.permissions().readonly())
                .map_err(|error| usage(format!("{}: {error}", path.display())))?;
            ensure!(
                !writable,
                UsageSnafu {
                    message: format!("{} is writable, and every guest shares it", path.display()),
                }
            );
        }
        Ok(self)
    }
}

fn usage(message: String) -> LevelsError {
    UsageSnafu { message }.build()
}

fn main() -> ExitCode {
    let args = Args::parse();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build();
    let ran = match runtime {
        Ok(runtime) => runtime.block_on(run(args)),
        Err(error) => {
            eprintln!("agentrun-bench-kvm-guest: the runtime: {error}");
            return ExitCode::from(EXIT_FAILED);
        }
    };
    match ran {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("agentrun-bench-kvm-guest: {error}");
            ExitCode::from(error.exit_code())
        }
    }
}

async fn run(args: Args) -> Result<()> {
    let args = args.resolved()?;
    let head = Head::open("kvm-guest", args.exclusive_host);
    let work = tempfile::Builder::new()
        .prefix("kg")
        .tempdir_in(&args.work_dir)
        .map_err(|error| usage(format!("{}: {error}", args.work_dir.display())))?;

    let mut boot_us = Vec::new();
    let mut booted = None;
    for boot in 1..=args.boots {
        drop(booted.take());
        let start = Instant::now();
        let vmm = Vmm::start(&args, work.path(), &args.upper)?;
        vmm.boot(&args)?;
        let session = vmm.agent(&Hello::fresh()).await?;
        boot_us.push(micros(start.elapsed()));
        eprintln!("boot {boot} of {}", args.boots);
        booted = Some((vmm, session));
    }
    let Some((vmm, session)) = booted else {
        return Err(usage("--boots takes a positive number".to_owned()));
    };

    tokio::time::sleep(Duration::from_secs(args.idle_secs)).await;
    let memory = || host::memory(vmm.pid(), vmm.group());
    let idle = vmm.paused(memory)?;
    let guest_kernel = work::kernel(&session).await?;
    let mut runs = Vec::new();
    for round in 0..args.rounds {
        for workload in work::workloads(args.tmpfs_mib) {
            let before = host::shadow_counters(vmm.pid());
            let took = work::run(&session, &workload).await?;
            let after = host::shadow_counters(vmm.pid());
            runs.push(Run {
                workload: workload.name,
                round,
                us: micros(took),
                shadow: after.zip(before).map(|(after, before)| after.since(before)),
            });
        }
        eprintln!("round {} of {}", round + 1, args.rounds);
    }
    session.close();
    let after_work = vmm.paused(memory)?;
    let saved = vmm.snapshot(args.memory_mib)?;

    let mut restores = Vec::new();
    let mut kinds: Vec<(u64, usize)> = args
        .layered_runs
        .iter()
        .flat_map(|runs| args.together.iter().map(|together| (*runs, *together)))
        .collect();
    for round in 0..args.restores {
        for &(layered_runs, together) in &kinds {
            let kind = Kind {
                layered_runs,
                together,
                round,
            };
            restores.extend(restore(&args, work.path(), &vmm, &saved, kind).await?);
        }
        eprintln!("restores {} of {}", round + 1, args.restores);
        // The next round takes the kinds in the other order.
        kinds.reverse();
    }

    let report = head.report(Report {
        kvm: host::Kvm::read(),
        vcpus: args.vcpus,
        memory_mib: args.memory_mib,
        boot_args: vmm::boot_args(&args.extra_boot_args),
        vmm_flags: args.flags(),
        guest_kernel,
        boot_us,
        idle,
        after_work,
        runs,
        restores,
    });
    let mut json = serde_json::to_vec_pretty(&report).map_err(|error| {
        ReportSnafu {
            reason: error.to_string(),
        }
        .build()
    })?;
    json.push(b'\n');
    match &args.output {
        Some(path) => std::fs::write(path, json).context(WriteReportSnafu { path }),
        None => std::io::Write::write_all(&mut std::io::stdout(), &json)
            .context(WriteReportSnafu { path: "-" }),
    }
}

/// One round of one kind of restore.
#[derive(Clone, Copy, Debug)]
struct Kind {
    layered_runs: u64,
    together: usize,
    round: u32,
}

/// Restores the guest in as many VMMs as the kind says, lets their loads go together, and ends
/// them together once every agent answered.
async fn restore(
    args: &Args,
    work: &Path,
    source: &Vmm,
    saved: &Saved,
    kind: Kind,
) -> Result<Vec<Restore>> {
    let layer = match kind.layered_runs {
        0 => None,
        runs => Some(layers::build(&saved.memory, source.dir(), runs)?),
    };
    // From the page cache: what a restore reads from a disk is not KVM's.
    let warmed = [
        Some(&saved.memory),
        layer.as_ref().map(|layer| &layer.pages),
    ];
    for path in warmed.into_iter().flatten() {
        std::fs::File::open(path)
            .and_then(|mut file| std::io::copy(&mut file, &mut std::io::sink()))
            .map_err(|error| failed("the memory files", error))?;
    }
    let mut vmms = Vec::with_capacity(kind.together);
    for _ in 0..kind.together {
        let vmm = Vmm::start(args, work, &source.disk())?;
        if let Some(layer) = &layer {
            vmm.lend(layer)?;
        }
        vmms.push(vmm);
    }
    let go = Arc::new(Barrier::new(kind.together));
    let handle = tokio::runtime::Handle::current();
    let answers: Vec<Result<Restore>> = std::thread::scope(|scope| {
        let threads: Vec<_> = vmms
            .iter()
            .map(|vmm| {
                let (go, handle) = (Arc::clone(&go), handle.clone());
                scope.spawn(move || {
                    let before = host::faults(vmm.pid());
                    go.wait();
                    let start = Instant::now();
                    vmm.load(saved)?;
                    let load_us = micros(start.elapsed());
                    let session = handle.block_on(vmm.agent(&seed()?))?;
                    let to_agent_us = micros(start.elapsed());
                    let (before, after) = (before?, host::faults(vmm.pid())?);
                    session.close();
                    Ok(Restore {
                        layered_runs: kind.layered_runs,
                        together: kind.together,
                        round: kind.round,
                        load_us,
                        to_agent_us,
                        minor_faults: after.0.saturating_sub(before.0),
                        major_faults: after.1.saturating_sub(before.1),
                        mappings: host::mappings(vmm.pid())?,
                        shadow: host::shadow_counters(vmm.pid()),
                        end_us: 0,
                    })
                })
            })
            .collect();
        threads
            .into_iter()
            .map(|thread| {
                thread
                    .join()
                    .unwrap_or_else(|_| Err(failed("a restore", "its thread panicked")))
            })
            .collect()
    });
    // KVM frees a guest's shadow pages as its VMM ends, and the ends of many share locks.
    let start = Instant::now();
    vmms.iter_mut().for_each(Vmm::kill);
    vmms.iter_mut().for_each(Vmm::reap);
    let end_us = micros(start.elapsed());
    answers
        .into_iter()
        .map(|answer| answer.map(|restore| Restore { end_us, ..restore }))
        .collect()
}

/// The hello of a restored guest: a machine ID of its own and the time.
fn seed() -> Result<Hello> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let next = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| failed("the host's clock", error))?;
    Ok(Hello::restore(
        RestoreSeed {
            machine_id: format!("{next:032x}"),
            wall_clock_unix_nanos: u64::try_from(now.as_nanos()).unwrap_or(u64::MAX),
        },
        None,
    ))
}

fn failed(what: &str, reason: impl std::fmt::Display) -> LevelsError {
    NodeSnafu {
        what: what.to_owned(),
        reason: reason.to_string(),
    }
    .build()
}

fn micros(duration: Duration) -> u64 {
    u64::try_from(duration.as_micros()).unwrap_or(u64::MAX)
}
