//! The binding of a run to a guest whose agent is a service of a system that booted itself.
//!
//! - A guest that runs the agent as its init learns its network from its command line and its new
//!   run from the seed of a restore's hello. A service has neither: the node tells it the VMM, the
//!   sandbox, the network and the time on the management port, before its first hello.
//! - A boot binds it. A restore binds it again before anything else is asked of it: until then
//!   the guest is the run of its capture, a fork is its parent, and its clock stands where it
//!   stopped. A new control process asks only whether the service holds the binding it left.
//! - Its hello then carries no seed, and its `Ready` must name this restore.

use std::time::{Duration, Instant};

use agentrun_agent_link::{ServiceBinding, ServiceBound, ServiceStart};
use agentrun_guest_wire::operations::{GuestAddress, GuestNativeNetwork};
use agentrun_identity::SandboxId;
use agentrun_launch::PressureLevel;
use agentrun_vmm_driver::{Driver, GuestFamily, GuestNetwork};
use agentrun_vmm_ir::VmSpec;

use crate::engine::{Core, random_bytes};
use crate::error::EngineError;
use crate::restore::wait_failure;
use crate::subsystems::{CancelFlag, GuestError, GuestTarget};

/// What a guest's service is bound for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BindFor<'a> {
    /// The guest booted.
    Boot,
    /// The guest ran on while the control process was replaced.
    Adopt,
    /// The guest was restored, by the restore of this name.
    Restore(&'a str),
}

/// Whether the guest that `spec` describes is bound on the management port, and its hello
/// carries no seed.
pub(crate) fn is_service(spec: &VmSpec) -> bool {
    spec.runtime.profile().bootstrap.is_service()
}

/// How long the first answer of a guest is waited for after its boot or its restore: as long as its
/// start has, and no longer than its node gives such a guest. A guest that is stuck then gives its
/// memory back before its caller's patience ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AnswerWait {
    pub until: Instant,
    /// The node's limit and the setting that states it, where it ends before the start does.
    limit: Option<(Duration, &'static str)>,
}

/// The setting for a guest on the node's kernel.
const ANSWER_SETTING: &str = "lifecycle.guest_answer_timeout_secs";
/// The setting for a firmware guest, whose system boots for tens of seconds.
const BOOT_SETTING: &str = "vmm.cloud_hv.guest_boot_timeout_secs";

impl<D: Driver + 'static> Core<D> {
    /// The wait for the first answer of the guest that `spec` describes and that starts now, in a
    /// start that ends at `deadline`.
    pub(crate) fn answer_wait(&self, spec: &VmSpec, deadline: Instant) -> AnswerWait {
        let limit = match is_service(spec) {
            true => (self.settings.guest_boot_timeout).map(|limit| (limit, BOOT_SETTING)),
            false => Some((self.settings.guest_answer_timeout, ANSWER_SETTING)),
        };
        let limit = limit
            .map(|limit| (Instant::now() + limit.0, limit))
            .filter(|(until, _)| *until < deadline);
        AnswerWait {
            until: limit.map_or(deadline, |(until, _)| until),
            limit: limit.map(|(_, limit)| limit),
        }
    }

    /// The error of a start whose guest gave no first answer within `wait`, under `waiting`. It
    /// names the setting that ended the wait where one did. A guest that was only slow on a node
    /// whose memory is used up is the node's failure: another node may start it.
    pub(crate) fn answer_failure(
        &self,
        sandbox: SandboxId,
        wait: AnswerWait,
        error: GuestError,
        waiting: &CancelFlag,
    ) -> EngineError {
        let (reason, limit) = match (error, wait.limit) {
            (GuestError::Unanswered { reason }, Some(limit)) if Instant::now() >= wait.until => {
                (reason, limit)
            }
            (error, _) => return wait_failure(sandbox, error, waiting),
        };
        let (limit, setting) = limit;
        let reason = format!(
            "{reason}; the guest's first answer has {} s ({setting})",
            limit.as_secs()
        );
        let starved = self.pressure.lock().memory_level() == PressureLevel::Critical;
        if starved && !waiting.is_cancelled() {
            return EngineError::BudgetExhausted {
                what: format!("on a node with no memory left: {reason}"),
                location: snafu::location!(),
            };
        }
        wait_failure(sandbox, GuestError::Unanswered { reason }, waiting)
    }

    /// Binds the service in the guest of `target`, which `spec` describes, before `deadline`.
    /// Answers how the binding was spent; a guest that is not bound is told nothing here.
    pub(crate) fn bind_service(
        &self,
        spec: &VmSpec,
        target: &GuestTarget,
        run: BindFor<'_>,
        deadline: Instant,
        cancel: &CancelFlag,
    ) -> Result<Option<ServiceBound>, GuestError> {
        if !is_service(spec) {
            return Ok(None);
        }
        let start = match run {
            BindFor::Boot => ServiceStart::Boot,
            BindFor::Adopt => ServiceStart::Adopt,
            BindFor::Restore(restore) => ServiceStart::Resume {
                tenancy: target.tenancy.0,
                generation: target.generation.0,
                restore_id: restore.to_owned(),
                entropy: random_bytes().map_err(|error| GuestError::Failed {
                    error: agentrun_error::BoxError::new(EngineError::invalid(format!(
                        "no randomness for a restored guest: {error}"
                    ))),
                })?,
            },
        };
        let link = match run {
            BindFor::Adopt => None,
            BindFor::Boot | BindFor::Restore(_) if spec.nics.is_empty() => None,
            BindFor::Boot | BindFor::Restore(_) => self.network.native_guest(),
        };
        let binding = ServiceBinding {
            instance_id: target.backend_id.to_string(),
            sandbox_id: target.sandbox_id.to_string(),
            network: link.map(|guest| network_of(&guest.network)),
            start,
        };
        let bound = self
            .guest
            .bind_service(target, &binding, deadline, cancel)?;
        tracing::info!(
            sandbox = %target.sandbox_id,
            start = ?binding.start,
            connects = bound.connects,
            connect_ms = bound.connect.as_millis(),
            sends = bound.sends,
            request_ms = bound.request.as_millis(),
            "a guest's service is bound"
        );
        Ok(Some(bound))
    }
}

/// The guest link as the binding says it.
fn network_of(network: &GuestNetwork) -> GuestNativeNetwork {
    let address = |family: &GuestFamily| GuestAddress {
        address: family.address.to_string(),
        prefix_len: u32::from(family.prefix),
        gateway: family.gateway.to_string(),
    };
    GuestNativeNetwork {
        mtu: network.mtu,
        gateway_mac: (network.gateway_mac)
            .map(|byte| format!("{byte:02x}"))
            .join(":"),
        ipv4: network.ipv4.as_ref().map(address),
        ipv6: network.ipv6.as_ref().map(address),
        dns: network.dns.map(|dns| dns.to_string()),
    }
}

#[cfg(test)]
#[path = "service_guest.test.rs"]
mod tests;
