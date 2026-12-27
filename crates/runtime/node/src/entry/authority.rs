//! The tenant's present authority over the networks its sandboxes were given earlier.
//!
//! A run's network is bound as the run starts. What its tenant may use can shrink after that: a
//! policy version is revoked, the tenant itself is, or its ceiling changes with a higher epoch.
//!
//! - **A revocation closes.** A network that names a revoked version, its ceiling's included, or
//!   whose tenant is revoked, is closed: its flows end, the sandbox runs on, and its binding is
//!   `closed` with the reason until a live update gives it another policy. Open warm stock is
//!   closed the same way, and by a higher epoch too, since each take binds a network of its own.
//!   Every admission is judged as it opens, so one that a revocation overtakes does not open.
//! - **A resume takes the present authority**: the one its caller names, else the one the node
//!   knows. The network is bound again where that differs from what the row states.
//! - A sandbox that comes back under a policy that was revoked meanwhile, by a resume or a
//!   restore, comes back with its network closed: its data and its memory stay in reach, and
//!   nothing passes. A new sandbox under such a policy is refused.
//!
//! A pass each second closes at most [`MOST`] networks, each under its sandbox's lock, which it
//! does not wait for: one that is held, or whose cut the kernel refuses, is tried again.

use std::collections::VecDeque;
use std::time::Instant;

use agentrun_error::{ErrorExt as _, InternalCode, StatusCode};
use agentrun_identity::{OperationId, SandboxId};
use agentrun_internal_api::models as internal;
use agentrun_net::{AdmissionPhase, NET_METRICS};
use agentrun_node_store::{NodeState, SandboxEntry, Section};
use agentrun_vmm_driver::Driver;
use parking_lot::Mutex;
use serde::Deserialize as _;

use crate::engine::{Core, Engine, section};
use crate::entry::admit::{
    NetworkSection, StatedNetwork, close_admission, name_policies, name_statement, section_of,
    standing,
};
use crate::entry::policy_update::UpdateRecord;
use crate::entry::reads::BindingPhase;
use crate::error::{EngineError, Result};
use crate::policies::{NamedPolicies, PolicyError, Revocation};

/// The most networks a pass closes.
pub(crate) const MOST: usize = 64;

/// The sandboxes whose network is to be closed, those that wait longest first.
#[derive(Debug, Default)]
pub(crate) struct Revocations {
    waiting: Mutex<VecDeque<SandboxId>>,
}

impl Revocations {
    /// The network of `sandbox` no longer stands: the next passes close it.
    pub(crate) fn owe(&self, sandbox: SandboxId) {
        let mut waiting = self.waiting.lock();
        if !waiting.contains(&sandbox) {
            waiting.push_back(sandbox);
        }
        NET_METRICS.revocations_waiting(waiting.len());
    }

    fn take(&self, most: usize) -> Vec<SandboxId> {
        let mut waiting = self.waiting.lock();
        let most = most.min(waiting.len());
        let taken = waiting.drain(..most).collect();
        NET_METRICS.revocations_waiting(waiting.len());
        taken
    }
}

/// Why a network of `sandbox` that its caller stated as `stated` no longer stands.
pub(crate) fn revocation_of<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: &SandboxId,
    stated: Option<&StatedNetwork>,
) -> Option<Revocation> {
    let catalog = core.policies.as_ref()?;
    let policy = policy_of(stated?)?;
    catalog.revocation(&sandbox.tenant(), &policy)
}

pub(crate) fn policy_of(stated: &StatedNetwork) -> Option<internal::NetworkPolicyBinding> {
    internal::NetworkPolicyBinding::deserialize(stated.0.get("policy")?).ok()
}

/// Why the network `entry` holds is to be closed: a revocation, or, for stock, a tenant that
/// moved to a higher epoch.
pub(crate) fn lapsed<D: Driver + 'static>(core: &Core<D>, entry: &SandboxEntry) -> Option<String> {
    let network = section_of(entry)?;
    let sandbox = &entry.sandbox_id;
    let updated = network.update.as_ref().filter(|update| update.in_flight());
    let updated = updated.and_then(|update| update.stated.as_ref());
    if let Some(why) = revocation_of(core, sandbox, network.stated.as_ref())
        .or_else(|| revocation_of(core, sandbox, updated))
    {
        return Some(why.to_string());
    }
    if entry.state != NodeState::Warm {
        return None;
    }
    let policy = policy_of(network.stated.as_ref()?)?;
    let scope = core.policies.as_ref()?.scope(&sandbox.tenant())?;
    (scope.mandatory_epoch > policy.mandatory_epoch).then(|| {
        format!(
            "the stock was opened at epoch {} of its tenant, which is at {}",
            policy.mandatory_epoch, scope.mandatory_epoch
        )
    })
}

/// The network section a resume of `entry` runs under: the row's own, bound again under
/// `authority` where that is not what the row states. With no `authority` the node's own
/// knowledge of the tenant is taken. A row whose policy was revoked keeps its section: its
/// network does not open.
pub(crate) fn resumed_network<D: Driver + 'static>(
    core: &Core<D>,
    operation: &OperationId,
    entry: &SandboxEntry,
    authority: Option<&internal::NodeNetworkAuthority>,
) -> Result<Option<Section>> {
    let kept = || Ok(entry.record.network.clone());
    let (Some(catalog), Some(held)) = (&core.policies, section_of(entry)) else {
        return kept();
    };
    let Some(mut network) = held
        .stated_of(&held.policy_digest)
        .and_then(|stated| internal::NodeEffectiveNetwork::deserialize(&stated.0).ok())
    else {
        return kept();
    };
    let tenant = entry.sandbox_id.tenant();
    let scope = catalog.scope(&tenant);
    let known = scope.as_ref().map(|scope| internal::NodeNetworkAuthority {
        mandatory_epoch: scope.mandatory_epoch,
        ceiling: scope.ceiling.clone(),
    });
    let Some(authority) = authority.cloned().or(known) else {
        return kept();
    };
    let policy = internal::NetworkPolicyBinding {
        mandatory_epoch: authority.mandatory_epoch,
        ceiling: authority.ceiling,
        ..network.policy.clone()
    };
    // An authority older than the one the node knows is refused by the binding, as a create's is.
    let behind = scope.is_some_and(|scope| scope.mandatory_epoch > policy.mandatory_epoch);
    if policy == network.policy && !behind {
        return kept();
    }
    let revoked = catalog.revocation(&tenant, &policy);
    if revoked.is_some() && revoked == catalog.revocation(&tenant, &network.policy) {
        return kept();
    }
    let bound = catalog
        .bind(
            &tenant,
            &policy,
            None,
            network.inspection,
            network.dns.as_ref(),
        )
        .map_err(|error| EngineError::Recorded {
            operation: *operation,
            code: match error.status_code() {
                StatusCode::Internal(code) => code,
                StatusCode::Public(_) => InternalCode::NetworkUnavailable,
            },
            message: format!("the network does not bind under its tenant's authority: {error}"),
            retryable: matches!(
                error,
                PolicyError::Unavailable { .. } | PolicyError::Io { .. }
            ),
            location: snafu::location!(),
        })?;
    let digest = bound.effective.to_string();
    let revision = held.revision() + u64::from(digest != held.policy_digest);
    network.policy = policy;
    network.policy_digest.clone_from(&digest);
    network.binding_revision = revision;
    let stated = serde_json::to_value(&network)
        .map_err(|error| EngineError::invalid(format!("a network does not encode: {error}")))?;
    section(&NetworkSection {
        policy_digest: digest,
        revision: Some(revision),
        stated: Some(StatedNetwork(stated)),
        update: None,
    })
}

impl<D: Driver + 'static> Engine<D> {
    /// Drops the policy objects that nothing on the node names any more, where a sweep is due;
    /// answers what it dropped.
    pub fn sweep_policies(&self) -> usize {
        let core = &self.core;
        let now = Instant::now();
        let Some(catalog) = core.policies.as_ref().filter(|c| c.sweep_is_due(now)) else {
            return 0;
        };
        let mut named = NamedPolicies::default();
        for profile in core.warm_profiles.lock().iter() {
            if let Some(binding) = &profile.options.network {
                named.binding(&binding.policy_digest);
                name_statement(binding.stated.as_ref(), &mut named);
            }
        }
        // After the profiles: stock that one of them filled meanwhile has its row.
        name_policies(&core.store, &mut named);
        catalog.sweep(&named, now)
    }

    /// One pass over the networks that no longer stand; answers those it closed.
    pub fn close_revoked_networks(&self) -> usize {
        let core = &self.core;
        self.find_revoked();
        let mut closed = 0;
        for sandbox in core.revocations.take(MOST) {
            let Some(_lock) = core.locks.try_acquire(sandbox) else {
                core.revocations.owe(sandbox);
                continue;
            };
            match self.close_revoked(sandbox) {
                Ok(done) => closed += usize::from(done),
                Err(error) => {
                    tracing::warn!(%sandbox, %error, "a revoked network was not closed: it is tried again");
                    core.revocations.owe(sandbox);
                }
            }
        }
        closed
    }

    /// Queues the sandboxes of the tenants whose authority shrank whose network it does not
    /// carry any more.
    fn find_revoked(&self) {
        let core = &self.core;
        let Some(catalog) = &core.policies else {
            return;
        };
        let narrowed = catalog.take_narrowed();
        if narrowed.is_empty() {
            return;
        }
        for entry in core.store.live_rows() {
            let sandbox = entry.sandbox_id;
            if narrowed.contains(&sandbox.tenant()) && lapsed(core, &entry).is_some() {
                core.revocations.owe(sandbox);
            }
        }
    }

    /// Closes the network of `sandbox`, whose lock is held, where it no longer stands; whether
    /// it was closed now. A sandbox that does not run is judged as it is resumed.
    fn close_revoked(&self, sandbox: SandboxId) -> Result<bool> {
        let core = &self.core;
        let entry = core
            .row(&sandbox)
            .filter(|entry| matches!(entry.state, NodeState::Running | NodeState::Warm));
        let Some((entry, held)) = entry.and_then(|entry| {
            let held = section_of(&entry)?;
            Some((entry, held))
        }) else {
            return Ok(false);
        };
        let Some(why) = lapsed(core, &entry) else {
            return Ok(false);
        };
        let operation = OperationId::new_create();
        let open =
            standing(core, &sandbox)?.is_some_and(|(phase, _)| phase != AdmissionPhase::Retired);
        if open && !close_admission(core, &operation, sandbox)? {
            return Err(EngineError::Recorded {
                operation,
                code: InternalCode::NetworkUnavailable,
                message: format!("the admission of {sandbox} is still closing"),
                retryable: true,
                location: snafu::location!(),
            });
        }
        // Stock has no binding of its own to report, and a take opens another network.
        if entry.state == NodeState::Running && !held.is_closed() {
            self.record_closed(&entry, held, operation, &why)?;
        } else if !open {
            return Ok(false);
        }
        NET_METRICS.network_revoked();
        tracing::info!(%sandbox, %why, "a network was closed under its sandbox");
        Ok(true)
    }

    /// Records the binding of `entry` closed, for `why`.
    fn record_closed(
        &self,
        entry: &SandboxEntry,
        mut held: NetworkSection,
        operation: OperationId,
        why: &str,
    ) -> Result<()> {
        let core = &self.core;
        held.update = Some(UpdateRecord {
            operation_id: held
                .update
                .as_ref()
                .map_or(operation, |update| update.operation_id),
            desired_revision: held.revision(),
            digest: held.policy_digest.clone(),
            phase: BindingPhase::Closed,
            failure: Some(format!(
                "{why}: the network is closed, and a network policy update opens it again"
            )),
            stated: held.stated.clone(),
        });
        crate::entry::policy_update::commit_section(core, &operation, entry, &held, &[])?;
        core.network_mends.closed(&entry.sandbox_id);
        Ok(())
    }
}

#[cfg(test)]
#[path = "authority.test.rs"]
mod tests;
