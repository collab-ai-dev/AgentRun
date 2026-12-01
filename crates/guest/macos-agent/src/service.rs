//! The service's binding on the management port: `ServiceBootstrap` binds a fresh agent (the
//! clock to the nanosecond, then the network) and `ServiceResume` binds a restored one to its new
//! run (the node's randomness into the kernel's generator, the clock, then the network where it
//! changed). One binding runs at a time; until one holds, the agent port answers handshakes with
//! an error ([`crate::gate`]).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use agentrun_guest_wire::AgentError;
use agentrun_guest_wire::operations::{
    GuestNativeNetwork, ServiceBootstrap, ServiceBootstrapped, ServiceResume, ServiceResumed,
};
use parking_lot::Mutex;

use crate::binding::{BindingState, BootstrapStep, ResumeStep};
use crate::net::{self, CommandRunner};

/// What a binding does to the system: the clock, the generator, the network's commands, the log.
pub trait ServiceSystem: Send + Sync + 'static {
    /// Sets the realtime clock.
    fn set_clock(&self, unix_nanos: u64) -> std::io::Result<()>;

    /// Mixes 32 bytes into the kernel's generator.
    fn mix_entropy(&self, bytes: &[u8; 32]) -> std::io::Result<()>;

    /// Runs the network's commands.
    fn runner(&self) -> &dyn CommandRunner;

    /// A line for the agent's log.
    fn note(&self, line: &str);
}

/// The system's own clock, generator and commands.
#[derive(Debug, Default)]
pub struct System {
    runner: net::SystemRunner,
}

impl System {
    /// The system, whose commands start under `gate`.
    pub fn new(gate: crate::spawn::SpawnGate) -> System {
        System {
            runner: net::SystemRunner::new(gate),
        }
    }
}

impl ServiceSystem for System {
    fn set_clock(&self, unix_nanos: u64) -> std::io::Result<()> {
        crate::clock::set_realtime(unix_nanos)
    }

    fn mix_entropy(&self, bytes: &[u8; 32]) -> std::io::Result<()> {
        crate::entropy::mix(std::path::Path::new(crate::entropy::RANDOM_DEVICE), bytes)
    }

    fn runner(&self) -> &dyn CommandRunner {
        &self.runner
    }

    fn note(&self, line: &str) {
        crate::log::line(line);
    }
}

/// The service's binding and the system it acts on.
pub struct Service {
    system: Arc<dyn ServiceSystem>,
    state: Mutex<BindingState>,
    bound: AtomicBool,
    serial: tokio::sync::Mutex<()>,
}

impl std::fmt::Debug for Service {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Service")
            .field("state", &*self.state.lock())
            .finish_non_exhaustive()
    }
}

fn internal(what: &str, error: &std::io::Error) -> AgentError {
    agentrun_agent_core::internal(format!("cannot {what}: {error}"))
}

impl Service {
    /// A service that holds no binding.
    pub fn new(system: Arc<dyn ServiceSystem>) -> Service {
        Service {
            system,
            state: Mutex::new(BindingState::new()),
            bound: AtomicBool::new(false),
            serial: tokio::sync::Mutex::new(()),
        }
    }

    /// Whether the service holds a binding.
    pub fn bound(&self) -> bool {
        self.bound.load(Ordering::Acquire)
    }

    /// The binding's state.
    pub fn state(&self) -> BindingState {
        self.state.lock().clone()
    }

    /// A line for the agent's log.
    pub fn note(&self, line: &str) {
        self.system.note(line);
    }

    /// Applies `network` on the blocking pool and logs it with its duration.
    async fn apply(
        &self,
        network: GuestNativeNetwork,
        previous: Option<GuestNativeNetwork>,
        resume: bool,
    ) -> Result<(), AgentError> {
        let system = Arc::clone(&self.system);
        let started = Instant::now();
        let applied = tokio::task::spawn_blocking(move || {
            let note = |line: &str| system.note(line);
            net::apply(system.runner(), &network, previous.as_ref(), resume, &note)
        })
        .await
        .map_err(|_| agentrun_agent_core::internal("the network's apply stopped"))?;
        let millis = started.elapsed().as_millis();
        match &applied {
            Ok(service) => self.system.note(&format!(
                "network applied to `{}` ({}) in {millis} ms",
                service.name, service.device
            )),
            Err(error) => self.system.note(&format!(
                "network apply failed after {millis} ms: {}",
                error.message
            )),
        }
        applied.map(|_| ())
    }

    /// Binds a fresh agent.
    pub async fn bootstrap(
        &self,
        request: ServiceBootstrap,
    ) -> Result<ServiceBootstrapped, AgentError> {
        if let Some(network) = &request.network {
            net::validate(network)?;
        }
        let _serial = self.serial.lock().await;
        let step = self.state.lock().bootstrap(&request)?;
        if step == BootstrapStep::Bind {
            self.system
                .set_clock(request.wall_clock_unix_nanos)
                .map_err(|error| internal("set the clock", &error))?;
            if let Some(network) = request.network.clone() {
                self.apply(network, None, false).await?;
            }
            self.state.lock().bootstrapped(&request);
            self.bound.store(true, Ordering::Release);
        }
        Ok(ServiceBootstrapped {
            instance_id: request.instance_id,
            sandbox_id: request.sandbox_id,
        })
    }

    /// Binds a restored agent to its new run.
    pub async fn resume(&self, request: ServiceResume) -> Result<ServiceResumed, AgentError> {
        let entropy = crate::entropy::parse(&request.entropy)?;
        if let Some(network) = &request.network {
            net::validate(network)?;
        }
        let _serial = self.serial.lock().await;
        let step = self.state.lock().resume(&request)?;
        match step {
            ResumeStep::Repeat { set_clock } => {
                if let Some(clock) = set_clock.filter(|clock| *clock > 0) {
                    self.system
                        .set_clock(clock)
                        .map_err(|error| internal("set the clock", &error))?;
                    self.state.lock().clock_moved(clock);
                }
            }
            ResumeStep::Run { network, previous } => {
                self.system
                    .mix_entropy(&entropy)
                    .map_err(|error| internal("mix the node's randomness in", &error))?;
                if request.wall_clock_unix_nanos > 0 {
                    self.system
                        .set_clock(request.wall_clock_unix_nanos)
                        .map_err(|error| internal("set the clock", &error))?;
                }
                if let Some(network) = network {
                    self.apply(network, previous, true).await?;
                }
                self.state.lock().resumed(&request);
                self.bound.store(true, Ordering::Release);
            }
        }
        Ok(ServiceResumed {
            instance_id: request.instance_id,
            sandbox_id: request.sandbox_id,
            tenancy: request.tenancy,
            generation: request.generation,
            restore_id: request.restore_id,
        })
    }
}

#[cfg(test)]
#[path = "service.test.rs"]
mod tests;
