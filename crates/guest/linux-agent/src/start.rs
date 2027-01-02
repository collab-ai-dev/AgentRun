//! The agent's start, in its fixed order:
//!
//! 1. Read the command line and the mount table once; write the machine ID; inspect the root.
//! 2. Raise the descriptor limit to what the caps need when full, and refuse to start without
//!    it or without pidfds.
//! 3. Build the runtime and the birth threads; read the kernel log for OOM kills.
//! 4. Bind the listeners: the ready mark.
//! 5. Start the reclaim context where the command line names a reclaim age, then the reclaim
//!    pacer.
//! 6. Make the workload cgroup, start the memory guard, and move the agent into the cgroup.
//! 7. Accept.

#[cfg(target_os = "linux")]
pub use linux::run;

/// The runtime's workers: one per vCPU, 2 to 8.
pub fn workers(vcpus: usize) -> usize {
    vcpus.clamp(2, 8)
}

/// The blocking pool's threads.
pub const BLOCKING_THREADS: usize = 16;

#[cfg(target_os = "linux")]
mod linux {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{Duration, Instant};

    use agentrun_agent_core::{
        Agent, ConnectionSlot, ForwardTimings, Forwarder, GuestPlatform, Tally,
    };
    use agentrun_agent_state::AgentBounds;
    use parking_lot::Mutex;

    use agentrun_guest_wire::BootArguments;
    use agentrun_guest_wire::operations::validate;

    use crate::error::{Error, UnsupportedSnafu, errno, system};
    use crate::guard::{Guard, GuardShared, workload_limit};
    use crate::metrics::mem_info;
    use crate::mounts::{held_by_kernel, parse_mountinfo, rootfs};
    use crate::oom::OomRecord;
    use crate::platform::{LinuxGuest, Metadata, uptime_us, vm_generation_device};
    use crate::seed::{MACHINE_ID_FILE, SeedTaker, machine_id_of_uuid, write_machine_id};
    use crate::spawn::{Births, FdStream, Launcher};
    use crate::vsock::{AGENT_PORT, FORWARD_PORT, MANAGEMENT_PORT, VsockListener, accept_loop};
    use crate::{cgroup, log, reaper};

    /// The program the kernel runs for each device, queue and mount that it announces. The
    /// guest's kernel names one that no root has: each announcement, and an NFS mount makes
    /// several, starts a process that ends as it finds nothing to run. An empty name starts none;
    /// who wants such a program names it.
    const UEVENT_HELPER: &str = "/sys/kernel/uevent_helper";

    /// How long after it listens the agent compiles the patterns that it checks requests with: a
    /// boot's first requests come before, a startup checkpoint is captured after.
    const PATTERNS_AFTER: Duration = Duration::from_secs(1);

    /// Starts the agent and serves until the guest ends.
    pub fn run() -> Result<(), Error> {
        let started = Instant::now();
        let agent_start_uptime_us = uptime_us(started);
        let pid1 = rustix::process::getpid().is_init();
        let boot = crate::boot_arguments()?;
        let uuid = std::fs::read_to_string("/proc/sys/kernel/random/uuid")
            .map_err(system("read a random UUID"))?;
        // This boot's environment epoch.
        let epoch: String = uuid
            .trim()
            .chars()
            .filter(char::is_ascii_hexdigit)
            .collect::<String>()
            .to_ascii_lowercase();
        if pid1 {
            let id = machine_id_of_uuid(&uuid).ok_or_else(|| {
                UnsupportedSnafu {
                    action: "read a machine ID from the kernel's random UUID",
                }
                .build()
            })?;
            write_machine_id(std::path::Path::new(MACHINE_ID_FILE), &id)
                .map_err(system("write the machine ID"))?;
            // The environment file is present even when empty, under this boot's epoch.
            crate::env_file::publish(
                std::path::Path::new(crate::env_file::ENVIRONMENT_FILE),
                &crate::env_file::EnvFile::empty(epoch.clone()),
            )
            .map_err(system("publish the environment file"))?;
            // Where the kernel has no such file, it runs no such program.
            let _ = std::fs::write(UEVENT_HELPER, "\n");
        }
        let mountinfo = std::fs::read_to_string("/proc/self/mountinfo")
            .map_err(system("read the mount table"))?;
        let rootfs = rootfs(&parse_mountinfo(&mountinfo), &boot, held_by_kernel);
        let bounds = AgentBounds::DEFAULT;
        let threads = bounds.threads(super::BLOCKING_THREADS, crate::spawn::BIRTH_THREADS);
        raise_descriptor_limit(bounds.descriptor_need(threads))?;
        let pidfd = rustix::process::pidfd_open(
            rustix::process::getpid(),
            rustix::process::PidfdFlags::empty(),
        )
        .map_err(errno("open a pidfd (the kernel has none)"))?;
        drop(pidfd);
        let vcpus = std::thread::available_parallelism().map_or(2, std::num::NonZero::get);
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(super::workers(vcpus))
            .max_blocking_threads(super::BLOCKING_THREADS)
            .thread_name("agentrun-worker")
            .on_thread_start(|| {
                let tid = rustix::thread::gettid();
                let _ = rustix::process::setpriority_process(Some(tid), -10);
            })
            .enable_all()
            .build()
            .map_err(system("build the runtime"))?;
        runtime.block_on(serve(
            boot,
            rootfs,
            started,
            agent_start_uptime_us,
            pid1,
            epoch,
        ))
    }

    fn raise_descriptor_limit(need: u64) -> Result<(), Error> {
        use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
        let current = getrlimit(Resource::Nofile);
        if current.current.is_some_and(|limit| limit >= need) {
            return Ok(());
        }
        let maximum = current.maximum.map(|maximum| maximum.max(need));
        setrlimit(
            Resource::Nofile,
            Rlimit {
                current: Some(need),
                maximum,
            },
        )
        .map_err(errno("raise the descriptor limit"))
    }

    async fn serve(
        boot: BootArguments,
        rootfs: agentrun_guest_wire::operations::RootfsState,
        started: Instant,
        agent_start_uptime_us: u64,
        pid1: bool,
        epoch: String,
    ) -> Result<(), Error> {
        let kernel_log = open_kernel_log();
        let log_ready = kernel_log.as_ref().and_then(|log| log.try_clone().ok());
        let oom = Arc::new(kernel_log.map_or_else(OomRecord::default, OomRecord::reading));
        let guard_shared = Arc::new(GuardShared::default());
        let births = Births::start().map_err(system("start the birth threads"))?;
        let workspaces = (boot.sentry.is_none()).then(crate::workspaces::Workspaces::of_guest);
        let launcher = Launcher {
            users: Arc::new(crate::users::UserFiles::of_guest()),
            privileged: rustix::process::geteuid().is_root(),
            oom: Arc::clone(&oom),
            trees: pid1
                .then(|| crate::run_tree::RunTrees::under(std::path::Path::new(cgroup::WORKLOAD))),
            bubblewrap: crate::bubble::DRIVE_BUBBLEWRAP.into(),
            workspaces: workspaces.clone(),
        };
        // In a sentry guest, the agent's own sentry: every execution and session runs in it.
        let sentry_binary = boot.sentry.as_ref().map(|_| {
            let agent = std::env::current_exe().unwrap_or_default();
            std::path::PathBuf::from(crate::sentry::args::sentry_binary(&agent))
        });
        let sentry = boot
            .sentry
            .as_ref()
            .zip(sentry_binary.clone())
            .map(|(arguments, binary)| {
                let host = crate::sentry::system::KernelHost {
                    binary,
                    tree: crate::tenant::TENANT_TREE.into(),
                };
                let ended = Arc::clone(&oom);
                crate::sentry::AgentSentry::new(
                    Box::new(host),
                    crate::sentry::SentrySettings::of(arguments),
                    crate::tenant::TENANT_TREE.into(),
                    Arc::new(move |end: &crate::sentry::link::MemoryEnd| {
                        crate::sentry::record_memory_end(&ended, end);
                    }),
                )
            });
        let environment = Arc::new(crate::application::HeldEnvironment::new(
            crate::application::Environment::new(epoch),
            crate::env_file::ENVIRONMENT_FILE.into(),
        ));
        let held = Arc::clone(&environment);
        let application = Arc::new(crate::application::Application::new(
            Arc::new(crate::application::LinuxAppHost {
                births: births.clone(),
                launcher: launcher.clone(),
                sentry: sentry.clone(),
            }),
            Arc::new(move || held.get()),
        ));
        let reclaim_hold = Arc::new(crate::reclaim::ReclaimHold::default());
        let reclaim_age = Arc::new(Mutex::new(boot.reclaim_min_age_ms));
        // In a sentry guest every path a request names is the tenant's.
        let places = match &boot.sentry {
            Some(arguments) => {
                crate::within::Places::tree(crate::tenant::TENANT_TREE, arguments.user_namespace)
            }
            None => crate::within::Places::root(),
        };
        let hold = Arc::new(crate::hold::WorkloadHold::new(
            Arc::new(crate::hold::KernelHold::of_guest(places.clone())),
            births.clone(),
        ));
        let free_lists = Arc::new(crate::free_lists::FreeLists::new(
            Arc::new(crate::reclaim::KernelReclaim),
            crate::free_lists::FreeListPaths::of_guest(),
            u64::try_from(rustix::param::page_size()).unwrap_or(4096),
        ));
        let idle_caches = Arc::new(crate::idle_caches::IdleCaches::new(
            Arc::new(crate::reclaim::KernelReclaim),
            Arc::new(crate::idle_caches::KernelClock),
            crate::idle_caches::IdlePaths::of(std::path::Path::new(cgroup::WORKLOAD)),
        ));
        let guest = Arc::new(LinuxGuest {
            rootfs,
            vm_generation_device: vm_generation_device("/sys/bus/platform/drivers/vmgenid"),
            agent_start_uptime_us,
            ready_uptime_us: AtomicU64::new(0),
            births: births.clone(),
            launcher,
            workspaces,
            environment,
            storage: crate::storage::Storage::new(
                places.clone(),
                sentry
                    .clone()
                    .map(|sentry| Arc::new(sentry) as Arc<dyn crate::storage::Release>),
            )
            .with_disk_noatime(boot.disk_atime == agentrun_guest_wire::boot::DiskAtime::Noatime)
            .with_root_device_of(crate::mounts::root_device(&boot)),
            places,
            resize: crate::memory::Resize::of_guest(
                pid1,
                boot.sentry.is_some(),
                boot.dev_shm_mib.is_some(),
                Arc::clone(&reclaim_hold),
            ),
            application,
            seed: SeedTaker {
                machine_id_file: MACHINE_ID_FILE.into(),
                reclaim_hold: Arc::clone(&reclaim_hold.held),
                sets_clock: pid1,
                reclaim_min_age_ms: Arc::clone(&reclaim_age),
                freezer: Arc::new(crate::freeze::Freezer::of_system()),
                hold,
            },
            reclaim: crate::reclaim::Reclaim::new(
                Arc::new(crate::reclaim::KernelReclaim),
                crate::reclaim::ReclaimPaths::of_guest(),
                Arc::clone(&reclaim_hold),
            ),
            free_lists: Arc::clone(&free_lists),
            idle_caches: Arc::clone(&idle_caches),
            diagnostics: crate::diagnostics::Recorder::new(
                crate::diagnostics::DiagnosticsPaths::of_guest(pid1),
                Arc::clone(&guard_shared),
                Arc::clone(&oom),
            ),
            guard: Arc::clone(&guard_shared),
            oom: Arc::clone(&oom),
            metadata: Arc::new(Metadata {
                cgroup: pid1.then(|| cgroup::ROOT.to_string()),
                ..Metadata::default()
            }),
            started,
            sentry: sentry.clone(),
        });
        if let Some(sentry) = &sentry {
            guest.diagnostics.attach_sentry(Arc::new(sentry.clone()));
        }
        let agent = Agent::new(Arc::clone(&guest), AgentBounds::DEFAULT);
        guest.application.attach_checks(Arc::new(agent.clone()));
        if let Some(log) = log_ready {
            tokio::spawn(read_kernel_log(log, Arc::clone(&oom)));
        }
        let node = VsockListener::bind(MANAGEMENT_PORT).map_err(system("bind the node's port"))?;
        let wire = VsockListener::bind(AGENT_PORT).map_err(system("bind the agent's port"))?;
        let forwards =
            VsockListener::bind(FORWARD_PORT).map_err(system("bind the forward port"))?;
        guest
            .ready_uptime_us
            .store(uptime_us(started), Ordering::Release);
        if pid1 {
            start_reclaim(reclaim_hold, reclaim_age);
            start_free_lists(free_lists);
        }
        let mut android_init = None;
        if pid1 {
            let meminfo = std::fs::read_to_string("/proc/meminfo")
                .map_err(system("read the guest's memory"))?;
            let (mem_total, _) = mem_info(&meminfo);
            let limit = workload_limit(mem_total);
            cgroup::make(cgroup::limits(limit, boot.sentry.is_some()))?;
            let marker = agent.clone();
            crate::guard::spawn(
                cgroup::WORKLOAD,
                Guard::new(limit, mem_total, boot.sentry.is_some()),
                guard_shared,
                Arc::clone(&oom),
                move |pid| {
                    marker.mark_oom_killed(pid);
                },
            )
            .map_err(system("start the memory guard"))?;
            // The sentry's code is charged to the root, out of the workload's reclaim.
            if let Some(binary) = &sentry_binary {
                crate::sentry::system::read_ahead(binary);
            }
            // Neither are the SDK daemon's pages, which a boot of its template needs soon: read one
            // fault at a time they cost several times as long.
            let envd = std::path::Path::new(agentrun_guest_wire::boot::ENVD_PATH);
            if envd.exists()
                && let Err(error) = agentrun_sentry_memory::read_ahead(envd)
            {
                log::line(&format!("cannot read the SDK daemon ahead: {error}"));
            }
            cgroup::enter()?;
            // Its figures are the workload's cgroup's, which stands now.
            start_idle_caches(idle_caches);
            // Before the orphan collector, which would reap the mode's process first.
            if boot.android {
                android_init = start_android();
            }
        }
        // After the move into the workload's cgroup and before the listeners accept, so no
        // tenant code runs before the sentry.
        if let Some(sentry) = sentry
            && let Err(reason) = births.run(move || sentry.boot_start()).await
        {
            log::line(&format!("the sentry's boot start did not run: {reason:?}"));
        }
        log::line(&format!(
            "ready: {} listening on vsock {AGENT_PORT}, {FORWARD_PORT} and {MANAGEMENT_PORT}",
            crate::platform::BUILD
        ));
        // Else the first request of each kind compiles its own, in each guest that a checkpoint
        // is restored to.
        tokio::spawn(async {
            tokio::time::sleep(PATTERNS_AFTER).await;
            let compiled = tokio::task::spawn_blocking(validate::patterns_compile).await;
            if !compiled.unwrap_or(false) {
                log::line("a pattern of the agent's wire does not compile");
            }
        });
        let serving = |port: u32, admit: fn(&Agent<LinuxGuest>) -> Option<ConnectionSlot>| {
            let (agent, full) = (agent.clone(), Arc::new(Tally::default()));
            move |stream: FdStream| {
                let (agent, full) = (agent.clone(), Arc::clone(&full));
                async move {
                    let accepted = agent.platform().uptime_us();
                    if let Some(slot) = admit(&agent) {
                        agent.serve(stream, slot, accepted).await;
                    } else if let Some(count) = full.count() {
                        log::line(&format!(
                            "vsock port {port}: closed a connection past the bound ({count} so far)"
                        ));
                    }
                }
            }
        };
        let wire_loop = supervise(
            AGENT_PORT,
            wire,
            serving(AGENT_PORT, Agent::admit_connection),
        );
        let node_loop = supervise(
            MANAGEMENT_PORT,
            node,
            serving(MANAGEMENT_PORT, Agent::admit_node_connection),
        );
        let forwarder = Forwarder::new(AgentBounds::DEFAULT.forwards, ForwardTimings::default())
            .waking(Arc::clone(agent.rest()));
        tokio::spawn({
            let agent = agent.clone();
            async move { agent.keep_rest().await }
        });
        let forward_loop = supervise(FORWARD_PORT, forwards, move |stream: FdStream| {
            let forwarder = forwarder.clone();
            async move { forwarder.serve(stream).await }
        });
        // This future runs on the original thread, whose children the orphans are.
        let orphans = async {
            if pid1 {
                reaper::collect_orphans(android_init).await;
            }
        };
        tokio::join!(wire_loop, node_loop, forward_loop, orphans);
        Ok(())
    }

    /// Starts the reclaim context where an age is given, then the reclaim pacer, which looks
    /// every 30 s on the blocking pool.
    fn start_reclaim(hold: Arc<crate::reclaim::ReclaimHold>, age: Arc<Mutex<Option<u64>>>) {
        let pacer = Arc::new(crate::damon::Pacer::new(
            Arc::new(crate::reclaim::KernelReclaim),
            crate::reclaim::ReclaimPaths::of_guest(),
            crate::memory::IOMEM.into(),
            hold,
            age,
        ));
        pacer.start();
        tokio::spawn(async move {
            let mut looks = tokio::time::interval_at(
                tokio::time::Instant::now() + crate::damon::LOOK,
                crate::damon::LOOK,
            );
            looks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                looks.tick().await;
                let pacer = Arc::clone(&pacer);
                if tokio::task::spawn_blocking(move || pacer.look())
                    .await
                    .is_err()
                {
                    log::line("the reclaim pacer stopped");
                    return;
                }
            }
        });
    }

    /// Starts the looks at the CPUs' free lists, on the blocking pool: each waits for every CPU of
    /// the guest.
    fn start_free_lists(lists: Arc<crate::free_lists::FreeLists>) {
        let began = Instant::now();
        tokio::spawn(async move {
            loop {
                lists.due().await;
                let of_look = Arc::clone(&lists);
                let look = tokio::task::spawn_blocking(move || of_look.look(began.elapsed()));
                if look.await.is_err() {
                    log::line("the looks at the free lists stopped");
                    return;
                }
            }
        });
    }

    /// Starts the looks at the caches of the resting workload, on the blocking pool: none until
    /// the guest is told to give them back.
    fn start_idle_caches(caches: Arc<crate::idle_caches::IdleCaches>) {
        tokio::spawn(async move {
            let mut due = None;
            loop {
                match due {
                    None => caches.told().await,
                    Some(wait) => tokio::select! {
                        () = tokio::time::sleep(wait) => {}
                        () = caches.told() => {}
                    },
                }
                let of_look = Arc::clone(&caches);
                match tokio::task::spawn_blocking(move || of_look.look()).await {
                    Ok(next) => due = next,
                    Err(_) => {
                        log::line("the looks at the resting workload's caches stopped");
                        return;
                    }
                }
            }
        });
    }

    /// Starts Android's init through `--android-init`, from the workload's cgroup, and answers its
    /// PID, which is in the agent's directory once the mode ends. A start that fails is logged: the
    /// readiness check then reports a boot that never completes.
    fn start_android() -> Option<u32> {
        let started = std::fs::read_link("/proc/self/exe").and_then(|exe| {
            std::process::Command::new(exe)
                .arg("--android-init")
                .stdin(std::process::Stdio::null())
                .status()
        });
        match started {
            Ok(status) if status.success() => return crate::android::recorded_pid(),
            Ok(status) => log::line(&format!("--android-init ended with {status}")),
            Err(error) => log::line(&format!("cannot run --android-init: {error}")),
        }
        None
    }

    /// Runs a listener's accept loop, and starts it again (bound anew) 1 s after it panics.
    async fn supervise<S, Fut>(port: u32, first: VsockListener, serve: S)
    where
        S: Fn(FdStream) -> Fut + Clone + Send + Sync + 'static,
        Fut: std::future::Future<Output = ()> + Send + 'static,
    {
        let mut bound = Some(first);
        loop {
            let listener = match bound.take() {
                Some(listener) => listener,
                None => match VsockListener::bind(port) {
                    Ok(listener) => listener,
                    Err(error) => {
                        log::line(&format!("cannot bind vsock port {port} again: {error}"));
                        tokio::time::sleep(Duration::from_secs(1)).await;
                        continue;
                    }
                },
            };
            match tokio::spawn(accept_loop(port, listener, serve.clone())).await {
                Ok(()) => return,
                Err(_) => {
                    log::line(&format!(
                        "the listener of vsock port {port} panicked; it starts again in 1 s"
                    ));
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            }
        }
    }

    /// The kernel's log from its end on, where it can be opened.
    fn open_kernel_log() -> Option<std::fs::File> {
        use rustix::fs::{Mode, OFlags, SeekFrom, open, seek};
        let Ok(log) = open(
            "/dev/kmsg",
            OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        ) else {
            log::line("cannot open the kernel log: OOM kills go unread");
            return None;
        };
        let _ = seek(&log, SeekFrom::End(0));
        Some(log.into())
    }

    /// Records the OOM kills that the kernel's log tells, whenever `log` has something to read.
    async fn read_kernel_log(log: std::fs::File, oom: Arc<OomRecord>) {
        let Ok(log) = crate::spawn::register(log.into(), tokio::io::Interest::READABLE) else {
            log::line("cannot watch the kernel log: an OOM kill is read once its process ended");
            return;
        };
        while let Ok(mut ready) = log.readable().await {
            if oom.catch_up() {
                ready.clear_ready();
            } else {
                tokio::task::yield_now().await;
            }
        }
    }
}
