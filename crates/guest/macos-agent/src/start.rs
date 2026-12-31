//! The agent's start, in its fixed order:
//!
//! 1. Read the root's evidence; raise the descriptor limit toward what the bounds need when full.
//! 2. Build the runtime, the service, the two platforms and their agents.
//! 3. Bind the three listeners, retrying every second for up to two minutes while the vsock
//!    device is not there yet: the ready mark.
//! 4. Accept: the agent port through the binding's gate, forwards, and the management port.

/// The runtime's workers: one per vCPU, 2 to 8.
pub fn workers(vcpus: usize) -> usize {
    vcpus.clamp(2, 8)
}

/// The blocking pool's threads: starts, file jobs and the network's commands.
pub const BLOCKING_THREADS: usize = 16;

/// The descriptors a full agent needs; one thread at a time starts a process.
pub fn descriptor_need() -> u64 {
    let bounds = agentrun_agent_state::AgentBounds::DEFAULT;
    bounds.descriptor_need(bounds.threads(BLOCKING_THREADS, 1))
}

/// How long the listeners' bind is retried, once a second.
pub const LISTEN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120);

/// The bounds of the management port's agent: the node's binding needs little.
pub fn management_bounds() -> agentrun_agent_state::AgentBounds {
    agentrun_agent_state::AgentBounds {
        connections: 4,
        recovery_connections: 1,
        jobs: 8,
        in_flight_per_connection: 4,
        live_processes: 1,
        open_transfers: 1,
        ..agentrun_agent_state::AgentBounds::DEFAULT
    }
}

#[cfg(target_os = "macos")]
pub use macos::run;

#[cfg(target_os = "macos")]
mod macos {
    use std::sync::Arc;
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};

    use agentrun_agent_core::{Agent, ForwardTimings, Forwarder, Tally};
    use agentrun_agent_state::AgentBounds;

    use super::{BLOCKING_THREADS, LISTEN_TIMEOUT, management_bounds, workers};
    use crate::error::{Error, system};
    use crate::platform::{MacosCore, MacosGuest, ManagementPort};
    use crate::service::{Service, System};
    use crate::spawn::SpawnGate;
    use crate::stream::FdStream;
    use crate::vsock::{AGENT_PORT, FORWARD_PORT, MANAGEMENT_PORT, VsockListener, accept_loop};
    use crate::{clock, log, rootfs};

    /// Starts the agent and serves until launchd stops it.
    pub fn run() -> Result<(), Error> {
        let agent_start_uptime_us = clock::uptime_us();
        let rootfs = rootfs::evidence(rootfs::read(rootfs::DATA_VOLUME));
        raise_descriptor_limit(super::descriptor_need());
        let vcpus = std::thread::available_parallelism().map_or(2, std::num::NonZero::get);
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(workers(vcpus))
            .max_blocking_threads(BLOCKING_THREADS)
            .thread_name("agentrun-worker")
            .on_thread_start(crate::priority::raise)
            .enable_all()
            .build()
            .map_err(system("build the runtime"))?;
        runtime.block_on(serve(rootfs, agent_start_uptime_us))
    }

    /// Raises the descriptor limit toward `need`; a guest that allows less serves with less, and
    /// a start past it is refused as exhausted.
    fn raise_descriptor_limit(need: u64) {
        use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
        let current = getrlimit(Resource::Nofile);
        if current.current.is_some_and(|limit| limit >= need) {
            return;
        }
        let maximum = current.maximum.map(|maximum| maximum.max(need));
        let raised = setrlimit(
            Resource::Nofile,
            Rlimit {
                current: Some(need),
                maximum,
            },
        );
        if let Err(error) = raised {
            log::line(&format!(
                "cannot raise the descriptor limit to {need}: {error}"
            ));
        }
    }

    /// Binds `port`, retrying while the vsock device is not there yet.
    async fn bind(port: u32, gate: &SpawnGate) -> Result<VsockListener, Error> {
        let started = Instant::now();
        loop {
            match VsockListener::bind(port, gate.clone()) {
                Ok(listener) => return Ok(listener),
                Err(error) if started.elapsed() < LISTEN_TIMEOUT => {
                    log::line(&format!(
                        "cannot bind vsock port {port} yet ({error}); trying again in 1 s"
                    ));
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
                Err(error) => {
                    return Err(system(format!("bind vsock port {port}"))(error));
                }
            }
        }
    }

    /// Runs a listener's accept loop, and starts it again (bound anew) 1 s after it panics.
    async fn supervise<S, Fut>(port: u32, first: VsockListener, gate: SpawnGate, serve: S)
    where
        S: Fn(FdStream) -> Fut + Clone + Send + Sync + 'static,
        Fut: std::future::Future<Output = ()> + Send + 'static,
    {
        let mut listener = first;
        while tokio::spawn(accept_loop(listener, serve.clone()))
            .await
            .is_err()
        {
            log::line(&format!(
                "the listener of vsock port {port} panicked; it starts again in 1 s"
            ));
            tokio::time::sleep(Duration::from_secs(1)).await;
            listener = match bind(port, &gate).await {
                Ok(listener) => listener,
                Err(error) => {
                    log::line(&format!("vsock port {port} is served no more: {error}"));
                    return;
                }
            };
        }
    }

    /// Counts a connection to `port` that found every place taken.
    fn no_place(port: u32, full: &Tally) {
        if let Some(count) = full.count() {
            log::line(&format!(
                "vsock port {port}: closed a connection past the bound ({count} so far)"
            ));
        }
    }

    async fn serve(
        rootfs: agentrun_guest_wire::operations::RootfsState,
        agent_start_uptime_us: u64,
    ) -> Result<(), Error> {
        let gate = SpawnGate::default();
        let service = Arc::new(Service::new(Arc::new(System::new(gate.clone()))));
        let core = Arc::new(MacosCore::new(rootfs, agent_start_uptime_us, service));
        let guest = MacosGuest::new(Arc::clone(&core), gate.clone())
            .map_err(system("start the exit watcher"))?;
        let agent = Agent::new(Arc::new(guest), AgentBounds::DEFAULT);
        let public = agent.clone();
        (core.service).at_new_run(move |copy| public.bound_to_new_run(copy));
        let management = Agent::new(
            Arc::new(ManagementPort::new(Arc::clone(&core))),
            management_bounds(),
        );
        let wire = bind(AGENT_PORT, &gate).await?;
        let forwards = bind(FORWARD_PORT, &gate).await?;
        let binding = bind(MANAGEMENT_PORT, &gate).await?;
        core.ready_uptime_us
            .store(clock::uptime_us(), Ordering::Release);
        log::line(&format!(
            "ready: {} listening on vsock {AGENT_PORT}, {FORWARD_PORT} and {MANAGEMENT_PORT}",
            crate::BUILD
        ));
        let serving = agent.clone();
        let gated = Arc::clone(&core);
        let full = Arc::new(Tally::default());
        let wire_loop = supervise(AGENT_PORT, wire, gate.clone(), move |stream: FdStream| {
            let agent = serving.clone();
            let core = Arc::clone(&gated);
            let full = Arc::clone(&full);
            async move {
                let accepted = clock::uptime_us();
                // The place comes first: a connection that waits for the binding has one.
                let Some(slot) = agent.admit_connection() else {
                    return no_place(AGENT_PORT, &full);
                };
                let passed = crate::gate::admit(stream, &core.service, crate::BUILD).await;
                if let Some(stream) = passed {
                    agent.serve(stream, slot, accepted).await;
                }
            }
        });
        let forwarder = Forwarder::new(AgentBounds::DEFAULT.forwards, ForwardTimings::default());
        let gated = Arc::clone(&core);
        let serve_forward = move |stream: FdStream| {
            let forwarder = forwarder.clone();
            let bound = gated.service.bound();
            async move {
                match bound {
                    true => forwarder.serve(stream).await,
                    // No work reaches a guest whose network and identity the node has not set.
                    false => forwarder.refuse(stream).await,
                }
            }
        };
        let forward_loop = supervise(FORWARD_PORT, forwards, gate.clone(), serve_forward);
        let full = Arc::new(Tally::default());
        let serve_binding = move |stream: FdStream| {
            let agent = management.clone();
            let full = Arc::clone(&full);
            async move {
                let accepted = clock::uptime_us();
                match agent.admit_connection() {
                    Some(slot) => agent.serve(stream, slot, accepted).await,
                    None => no_place(MANAGEMENT_PORT, &full),
                }
            }
        };
        let management_loop = supervise(MANAGEMENT_PORT, binding, gate.clone(), serve_binding);
        tokio::join!(wire_loop, forward_loop, management_loop);
        Ok(())
    }
}

#[cfg(test)]
#[path = "start.test.rs"]
mod tests;
