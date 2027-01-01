//! The service's binding to its VM instance and sandbox: the bootstrap that binds a fresh
//! service, and the resume that binds a restored one to its new run.
//!
//! The wire's schema has checked the form of each request.
//!
//! **Bootstrap.** The service reads its VM generation counter first: without the value it holds,
//! no later resume could tell a restore from the run before it. The first binding sets the
//! guest's clock, then applies the network. A retry must carry the same instance, sandbox and
//! network, and answers the same; another binding is a conflict. Adoption by a restarted control
//! process requires the identity the live service holds; a service that restarted holds none and
//! fails adoption explicitly.
//!
//! **Resume.** The service reads the counter again. Under an unchanged counter, the same binding is
//! a repeat that only moves the clock forward, and any other binding is refused as not yet
//! observed. Under a changed counter, a new run needs a restore the service has not
//! seen and a binding newer than the one held: another sandbox (a clone), or a higher tenancy, or
//! the same tenancy and a higher generation; anything else is stale. It cannot take the guest's
//! network away. A new run sets the clock, applies the destination network where it changed and
//! retires the captured output ownership; a clone also starts new request and upload namespaces
//! and revokes an inherited desktop.

use agentrun_guest_wire::operations::{
    GuestNativeNetwork, ServiceBootstrap, ServiceBootstrapped, ServiceResume, ServiceResumed,
};
use agentrun_guest_wire::{AgentError, AgentErrorCode};

use crate::refusal::{conflict, invalid, retryable};

/// The VM generation counter's value.
pub type Generation = [u8; 16];

/// What the service is bound to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    /// The VM instance.
    pub instance_id: String,
    /// The sandbox.
    pub sandbox_id: String,
    /// The tenancy of the run; 0 for a bootstrap.
    pub tenancy: u64,
    /// The generation of the run; 0 for a bootstrap.
    pub generation: u64,
    /// The restore that bound the run, if one did.
    pub restore_id: Option<String>,
    /// The network applied.
    pub network: Option<GuestNativeNetwork>,
    /// The generation counter it was made under.
    pub counter: Generation,
}

/// What the service is bound to, once bootstrapped.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BindingState {
    /// The binding.
    pub binding: Option<Binding>,
}

/// What a bootstrap does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BootstrapPlan {
    /// The first binding: set the clock, then apply the network, then hold the binding.
    Bind {
        /// The node's wall clock.
        clock_unix_nanos: u64,
        /// The network to apply.
        network: Option<GuestNativeNetwork>,
    },
    /// A retry of the binding held, or an adoption of it: answered the same.
    Repeat,
}

/// What a resume does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResumePlan {
    /// The binding held under the counter held: only move the clock forward.
    Repeat {
        /// The node's wall clock.
        clock_unix_nanos: u64,
    },
    /// A new run.
    NewRun {
        /// The node's wall clock.
        clock_unix_nanos: u64,
        /// The destination network, where it differs from the one applied.
        network: Option<GuestNativeNetwork>,
        /// Whether the run is another sandbox's: a clone.
        clone: bool,
    },
}

impl BindingState {
    /// Plans a bootstrap.
    pub fn plan_bootstrap(&self, request: &ServiceBootstrap) -> Result<BootstrapPlan, AgentError> {
        let held = self.binding.as_ref();
        if request.adopt {
            return match held {
                None => Err(conflict(
                    "the service holds no binding to adopt: it restarted and lost it",
                )),
                Some(binding)
                    if binding.instance_id == request.instance_id
                        && binding.sandbox_id == request.sandbox_id =>
                {
                    Ok(BootstrapPlan::Repeat)
                }
                Some(binding) => Err(conflict(format!(
                    "the service is bound to instance {} of sandbox {}",
                    binding.instance_id, binding.sandbox_id
                ))),
            };
        }
        match held {
            None => Ok(BootstrapPlan::Bind {
                clock_unix_nanos: request.wall_clock_unix_nanos,
                network: request.network.clone(),
            }),
            Some(binding)
                if binding.instance_id == request.instance_id
                    && binding.sandbox_id == request.sandbox_id
                    && binding.network == request.network
                    && binding.restore_id.is_none() =>
            {
                Ok(BootstrapPlan::Repeat)
            }
            Some(binding) => Err(conflict(format!(
                "the service is bound to instance {} of sandbox {}; a retry carries the same \
                 instance and network",
                binding.instance_id, binding.sandbox_id
            ))),
        }
    }

    /// Holds the binding a bootstrap made, with the counter read before it.
    pub fn bind(&mut self, request: &ServiceBootstrap, counter: Generation) {
        self.binding = Some(Binding {
            instance_id: request.instance_id.clone(),
            sandbox_id: request.sandbox_id.clone(),
            tenancy: 0,
            generation: 0,
            restore_id: None,
            network: request.network.clone(),
            counter,
        });
    }

    /// The answer to a bootstrap of the binding held.
    pub fn bootstrapped(&self) -> Option<ServiceBootstrapped> {
        self.binding.as_ref().map(|binding| ServiceBootstrapped {
            instance_id: binding.instance_id.clone(),
            sandbox_id: binding.sandbox_id.clone(),
        })
    }

    /// Plans a resume under the counter the service reads now.
    pub fn plan_resume(
        &self,
        counter: Generation,
        request: &ServiceResume,
    ) -> Result<ResumePlan, AgentError> {
        let Some(held) = &self.binding else {
            return Err(conflict("the service holds no binding to resume"));
        };
        let same = held.instance_id == request.instance_id
            && held.sandbox_id == request.sandbox_id
            && held.tenancy == request.tenancy
            && held.generation == request.generation
            && held.restore_id.as_deref() == Some(request.restore_id.as_str())
            && held.network == request.network;
        if held.counter == counter {
            if same {
                return Ok(ResumePlan::Repeat {
                    clock_unix_nanos: request.wall_clock_unix_nanos,
                });
            }
            return Err(retryable(
                AgentErrorCode::Conflict,
                "the VM generation counter has not changed: the restore is not yet observed",
            ));
        }
        if held.restore_id.as_deref() == Some(request.restore_id.as_str()) {
            return Err(conflict(format!(
                "the restore {} already bound a run of the service",
                request.restore_id
            )));
        }
        let clone = held.sandbox_id != request.sandbox_id;
        let newer =
            clone || (request.tenancy, request.generation) > (held.tenancy, held.generation);
        if !newer {
            return Err(conflict(format!(
                "the binding is stale: the service holds tenancy {} generation {}",
                held.tenancy, held.generation
            )));
        }
        let network = match (&request.network, &held.network) {
            (None, Some(_)) => {
                return Err(invalid("a resume cannot take the guest's network away"));
            }
            (network, held) if network == held => None,
            (network, _) => network.clone(),
        };
        Ok(ResumePlan::NewRun {
            clock_unix_nanos: request.wall_clock_unix_nanos,
            network,
            clone,
        })
    }

    /// Holds the binding a new run made, with the counter it was observed under.
    pub fn resume(&mut self, request: &ServiceResume, counter: Generation) {
        self.binding = Some(Binding {
            instance_id: request.instance_id.clone(),
            sandbox_id: request.sandbox_id.clone(),
            tenancy: request.tenancy,
            generation: request.generation,
            restore_id: Some(request.restore_id.clone()),
            network: request.network.clone(),
            counter,
        });
    }
}

/// The answer to a resume.
pub fn resumed(request: &ServiceResume) -> ServiceResumed {
    ServiceResumed {
        instance_id: request.instance_id.clone(),
        sandbox_id: request.sandbox_id.clone(),
        tenancy: request.tenancy,
        generation: request.generation,
        restore_id: request.restore_id.clone(),
    }
}

#[cfg(test)]
#[path = "binding.test.rs"]
mod tests;
