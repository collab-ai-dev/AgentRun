//! The service's binding, with no I/O: which instance and sandbox the agent serves, the run a
//! resume bound it to, the network the guest holds and the latest clock the node set. The wire's
//! schema has checked the form of each request.
//!
//! - **Bootstrap.** The first binding sets the clock and the network. A repeat (the same
//!   instance, sandbox and network) answers the same and changes nothing; another binding is a
//!   conflict. An adoption (a restarted control process) needs the binding the live agent holds,
//!   and names no network; an agent that restarted holds none and refuses it explicitly.
//! - **Resume.** Each new run of a restored guest binds it again: its instance, sandbox, tenancy,
//!   generation and restore. An agent that holds no binding is not the one the checkpoint was
//!   taken of, and refuses. The same restore again is a repeat, which carries the same binding: it
//!   mixes the node's randomness in again and only moves the clock forward. Another run comes
//!   after the one held: another sandbox's (a clone), a higher tenancy, or the same tenancy at a
//!   higher generation. A new run mixes the randomness in, sets the clock, and applies its
//!   network where it differs from what the guest holds; it cannot take the network away.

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
    /// The network the guest holds.
    pub network: Option<GuestNativeNetwork>,
    /// The run of the latest resume; `None` after a bootstrap.
    pub run: Option<Run>,
}

/// The binding and the clock the node last gave it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BindingState {
    binding: Option<Binding>,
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
    /// The run the service holds: mix the entropy in, and set the clock where it moved forward.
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

    /// The restore of the run the service is bound to; none after a bootstrap.
    pub fn restore_id(&self) -> Option<&str> {
        let run = self.binding.as_ref()?.run.as_ref()?;
        Some(&run.restore_id)
    }

    /// Whether `request` makes the guest another sandbox than the one it is bound to.
    pub fn copies(&self, request: &ServiceResume) -> bool {
        (self.binding.as_ref()).is_some_and(|held| held.sandbox_id != request.sandbox_id)
    }

    /// The network the guest holds.
    pub fn applied(&self) -> Option<&GuestNativeNetwork> {
        self.binding.as_ref()?.network.as_ref()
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
                    && (request.adopt
                        || (binding.run.is_none() && binding.network == request.network)) =>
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
            network: request.network.clone(),
            run: None,
        });
        self.clock_set = request.wall_clock_unix_nanos;
    }

    /// What `request` does, or its refusal.
    pub fn resume(&self, request: &ServiceResume) -> Result<ResumeStep, AgentError> {
        let Some(held) = &self.binding else {
            return Err(agentrun_agent_core::conflict(
                "the service holds no binding to resume: the agent started again",
            ));
        };
        let run = run_of(request);
        if let Some(bound) = &held.run {
            if bound.restore_id == run.restore_id {
                let same = held.instance_id == request.instance_id
                    && held.sandbox_id == request.sandbox_id
                    && held.network == request.network
                    && *bound == run;
                if !same {
                    return Err(agentrun_agent_core::conflict(format!(
                        "the restore {} bound the service otherwise",
                        bound.restore_id
                    )));
                }
                return Ok(ResumeStep::Repeat {
                    set_clock: (request.wall_clock_unix_nanos > self.clock_set)
                        .then_some(request.wall_clock_unix_nanos),
                });
            }
            if held.sandbox_id == request.sandbox_id
                && (run.tenancy, run.generation) <= (bound.tenancy, bound.generation)
            {
                return Err(agentrun_agent_core::conflict(format!(
                    "a stale resume: the service runs tenancy {} generation {}",
                    bound.tenancy, bound.generation
                )));
            }
        }
        if request.network.is_none() && held.network.is_some() {
            return Err(agentrun_agent_core::invalid(
                "a resume cannot take the guest's network away",
            ));
        }
        let network = request
            .network
            .clone()
            .filter(|network| held.network.as_ref() != Some(network));
        Ok(ResumeStep::Run {
            previous: network.as_ref().and(held.network.clone()),
            network,
        })
    }

    /// The resume `request` bound the service to its run.
    pub fn resumed(&mut self, request: &ServiceResume) {
        self.binding = Some(Binding {
            instance_id: request.instance_id.clone(),
            sandbox_id: request.sandbox_id.clone(),
            network: request.network.clone(),
            run: Some(run_of(request)),
        });
        self.clock_set = request.wall_clock_unix_nanos;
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
