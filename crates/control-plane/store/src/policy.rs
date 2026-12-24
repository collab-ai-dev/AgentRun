//! When a tenant's policy may replace the one the store holds.
//!
//! `auth_epoch` and `revoked` are how an operator ends every credential of a tenant at once, and
//! every API server pushes the policies its own file names. The epoch is therefore the version of
//! the tenant's authority: a server that starts with an older file may not take a revocation back.

use agentrun_internal_api::models::{ArchiveTarget, SandboxClass, TenantPolicy};

use crate::error::{Refusal, Result, refuse};

/// What a push of a policy does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// The stored policy says the same: nothing is written, and no revision moves.
    Nothing,
    /// The pushed policy replaces the stored one.
    Write,
}

fn class_rank(class: SandboxClass) -> u8 {
    match class {
        SandboxClass::BestEffort => 0,
        SandboxClass::LatencySensitive => 1,
    }
}

/// Checks the fields of a policy against each other: each alone may be valid and the policy still
/// refuse every create, or promise an archive that has nowhere to go.
pub fn check(policy: &TenantPolicy) -> Result<()> {
    let refused = |reason: &str| refuse(Refusal::InvalidRequest, reason);
    let archives = policy.archive_target != ArchiveTarget::None;
    if policy.archive_after_secs > 0 && !archives {
        return refused("archive_after_secs delays an archive, and archive_target is none");
    }
    if policy.replica_period_secs.is_some() && !archives {
        return refused("a replica needs an origin, and archive_target is none");
    }
    if class_rank(policy.default_class) > class_rank(policy.max_class) {
        return refused(
            "default_class is above max_class: every create without a class would be refused",
        );
    }
    if policy
        .quota_limit
        .checked_add(policy.quota_margin)
        .and_then(|sum| i64::try_from(sum).ok())
        .is_none()
    {
        return refused("quota_limit and quota_margin do not add up to a 64-bit integer");
    }
    if !policy.local_refill_per_second.is_finite() {
        return refused("local_refill_per_second is not a finite number");
    }
    Ok(())
}

/// Whether two policies say the same, whenever they were written.
pub fn same(a: &TenantPolicy, b: &TenantPolicy) -> bool {
    let mut a = a.clone();
    a.updated_at = b.updated_at;
    a == *b
}

/// Whether `new` may replace `held`. The epoch never goes back, and a change of the revocation or
/// of the network ceiling needs a higher one; within an epoch the operator's revision, where the
/// stored policy has one, never goes back either and names one content.
pub fn may_replace(held: &TenantPolicy, new: &TenantPolicy) -> Result<Change> {
    if same(held, new) {
        return Ok(Change::Nothing);
    }
    let conflict = |message: String| refuse(Refusal::AuthEpochConflict, message);
    if new.auth_epoch < held.auth_epoch {
        return conflict(format!(
            "auth_epoch goes back from {} to {}",
            held.auth_epoch, new.auth_epoch
        ));
    }
    if new.auth_epoch > held.auth_epoch {
        return Ok(Change::Write);
    }
    if new.revoked != held.revoked || new.network_ceiling != held.network_ceiling {
        return conflict(format!(
            "a change of revoked or of network_ceiling needs an auth_epoch above {}",
            held.auth_epoch
        ));
    }
    match (held.config_revision, new.config_revision) {
        (None, _) => Ok(Change::Write),
        (Some(held), Some(new)) if new > held => Ok(Change::Write),
        (Some(held), Some(new)) if new == held => conflict(format!(
            "other settings carry config_revision {held} already"
        )),
        (Some(held), new) => conflict(format!(
            "config_revision goes back from {held} to {}",
            new.unwrap_or(0)
        )),
    }
}

#[cfg(test)]
#[path = "policy.test.rs"]
mod tests;
