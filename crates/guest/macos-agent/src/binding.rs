//! The service's binding, with no I/O: which instance and sandbox the agent serves, the run a
//! resume bound it to, the network the guest holds and the latest clock the node set.
//!
//! - **Bootstrap.** The first binding sets the clock and the network. A repeat (the same
//!   instance, sandbox and network) answers the same and changes nothing; another binding is a
//!   conflict. An adoption (a restarted control process) needs the binding the live agent holds;
//!   an agent that restarted holds none and refuses it explicitly.
//! - **Resume.** Each new run of a restored guest binds it again: its instance, sandbox, tenancy,
//!   generation and restore. The same run again is a repeat that only moves the clock forward; a
//!   run of the same sandbox that is older by tenancy and generation is stale. A new run mixes the
//!   node's randomness in, sets the clock, and applies its network where it differs from what the
//!   guest holds.

use agentrun_guest_wire::AgentError;
use agentrun_guest_wire::operations::{GuestNativeNetwork, ServiceBootstrap, ServiceResume};

/// A resume's run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub tenancy: u64,
    pub generation: u64,
    pub restore_id: String,
}

/// What the service is bound to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    pub instance_id: String,
    pub sandbox_id: String,
    /// The network the bootstrap carried, which a repeat must carry again.
    pub bootstrap_network: Option<GuestNativeNetwork>,
    /// The run of the latest resume; `None` after a bootstrap.
    pub run: Option<Run>,
}

/// The binding and what the guest holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BindingState {
    binding: Option<Binding>,
    applied: Option<GuestNativeNetwork>,
    clock_set: u64,
}

/// What a bootstrap does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BootstrapStep {
    /// Binds the service: sets the clock, then applies the network.
    Bind,
    /// Answers the binding the service holds.
    Repeat,
}

/// What a resume does. A step lives for one request, so its networks stay unboxed.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResumeStep {
    /// A new run: mix the entropy in, set the clock, and apply `network` where it is given,
    /// moving off `previous`.
    Run {
        network: Option<GuestNativeNetwork>,
        previous: Option<GuestNativeNetwork>,
    },
    /// The run the service holds: sets the clock where it moved forward.
    Repeat { set_clock: Option<u64> },
}

impl BindingState {
    /// A service that holds no binding: a fresh start.
    pub fn new() -> BindingState {
        BindingState::default()
    }

    /// What the service is bound to.
    pub fn binding(&self) -> Option<&Binding> {
        self.binding.as_ref()
    }

    /// The network the guest holds.
    pub fn applied(&self) -> Option<&GuestNativeNetwork> {
        self.applied.as_ref()
    }

    /// What `request` does, or its refusal.
    pub fn bootstrap(&self, request: &ServiceBootstrap) -> Result<BootstrapStep, AgentError> {
        match &self.binding {
            None if request.adopt => Err(agentrun_agent_core::not_found(
                "the service holds no binding to adopt: the agent started again",
            )),
            None => Ok(BootstrapStep::Bind),
            Some(binding)
                if binding.instance_id == request.instance_id
                    && binding.sandbox_id == request.sandbox_id
                    && (binding.run.is_some() || binding.bootstrap_network == request.network) =>
            {
                Ok(BootstrapStep::Repeat)
            }
            Some(binding) => Err(agentrun_agent_core::conflict(format!(
                "the service is bound to instance `{}` of sandbox `{}`",
                binding.instance_id, binding.sandbox_id
            ))),
        }
    }

    /// The bootstrap `request` bound the service.
    pub fn bootstrapped(&mut self, request: &ServiceBootstrap) {
        self.binding = Some(Binding {
            instance_id: request.instance_id.clone(),
            sandbox_id: request.sandbox_id.clone(),
            bootstrap_network: request.network.clone(),
            run: None,
        });
        if request.network.is_some() {
            self.applied.clone_from(&request.network);
        }
        self.clock_set = self.clock_set.max(request.wall_clock_unix_nanos);
    }

    /// What `request` does, or its refusal.
    pub fn resume(&self, request: &ServiceResume) -> Result<ResumeStep, AgentError> {
        let run = run_of(request);
        if let Some(binding) = &self.binding
            && binding.sandbox_id == request.sandbox_id
            && let Some(held) = &binding.run
        {
            if binding.instance_id == request.instance_id && *held == run {
                return Ok(ResumeStep::Repeat {
                    set_clock: (request.wall_clock_unix_nanos > self.clock_set)
                        .then_some(request.wall_clock_unix_nanos),
                });
            }
            if (run.tenancy, run.generation) < (held.tenancy, held.generation) {
                return Err(agentrun_agent_core::conflict(format!(
                    "a stale resume: the service runs tenancy {} generation {}",
                    held.tenancy, held.generation
                )));
            }
        }
        let network = request
            .network
            .clone()
            .filter(|network| self.applied.as_ref() != Some(network));
        Ok(ResumeStep::Run {
            previous: network.as_ref().and(self.applied.clone()),
            network,
        })
    }

    /// The resume `request` bound the service to its run.
    pub fn resumed(&mut self, request: &ServiceResume) {
        let bootstrap_network = self
            .binding
            .as_ref()
            .and_then(|binding| binding.bootstrap_network.clone());
        self.binding = Some(Binding {
            instance_id: request.instance_id.clone(),
            sandbox_id: request.sandbox_id.clone(),
            bootstrap_network,
            run: Some(run_of(request)),
        });
        if request.network.is_some() {
            self.applied.clone_from(&request.network);
        }
        self.clock_set = self.clock_set.max(request.wall_clock_unix_nanos);
    }

    /// A repeated resume set the clock to `unix_nanos`.
    pub fn clock_moved(&mut self, unix_nanos: u64) {
        self.clock_set = self.clock_set.max(unix_nanos);
    }
}

fn run_of(request: &ServiceResume) -> Run {
    Run {
        tenancy: request.tenancy,
        generation: request.generation,
        restore_id: request.restore_id.clone(),
    }
}

#[cfg(test)]
#[path = "binding.test.rs"]
mod tests;
