//! Admission grants: the fairness's permission for one operation to compete for a node.

use std::fmt;

use agentrun_identity::{OperationId, TenantId};
use serde::{Deserialize, Serialize};
use snafu::OptionExt;

use crate::error::{OverflowSnafu, Result, invalid};
use crate::value::{DomainId, UnixMs};

/// How many times an operation has been admitted: 1 at the first admission, raised each time it
/// is admitted again. A node refuses a ticket or create of a lower generation than it holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AdmissionGeneration(u64);

impl AdmissionGeneration {
    /// The first admission.
    pub const FIRST: AdmissionGeneration = AdmissionGeneration(1);

    /// A generation from its number; 0 is refused.
    pub fn new(generation: u64) -> Result<Self> {
        if generation == 0 {
            return invalid("admission generation", "zero");
        }
        Ok(AdmissionGeneration(generation))
    }

    /// The number.
    pub const fn get(self) -> u64 {
        self.0
    }

    /// The generation of the next admission.
    pub fn next(self) -> Result<Self> {
        self.0
            .checked_add(1)
            .map(AdmissionGeneration)
            .context(OverflowSnafu {
                what: "admission generation",
            })
    }
}

impl fmt::Display for AdmissionGeneration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// One admission of one operation. A grant is unsigned (every component that sends a create is
/// trusted) and has no expiry of its own: the caller's cancellation releases a grant that
/// reached no node, and a create sent and not answered keeps its charge until its node answers.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct AdmissionGrant {
    operation: OperationId,
    tenant: TenantId,
    generation: AdmissionGeneration,
    not_after: UnixMs,
    domain: DomainId,
}

impl AdmissionGrant {
    /// The first grant of an operation whose request must end by `not_after`.
    pub fn first(
        operation: OperationId,
        tenant: TenantId,
        not_after: UnixMs,
        domain: DomainId,
    ) -> Self {
        AdmissionGrant {
            operation,
            tenant,
            generation: AdmissionGeneration::FIRST,
            not_after,
            domain,
        }
    }

    /// The grant of the next admission of the same operation: the generation rises; the
    /// deadline and the domain never change across retries.
    pub fn readmit(&self) -> Result<Self> {
        Ok(AdmissionGrant {
            generation: self.generation.next()?,
            ..self.clone()
        })
    }

    /// The operation.
    pub fn operation(&self) -> OperationId {
        self.operation
    }

    /// The tenant charged.
    pub fn tenant(&self) -> TenantId {
        self.tenant
    }

    /// The admission generation.
    pub fn generation(&self) -> AdmissionGeneration {
        self.generation
    }

    /// The original request deadline.
    pub fn not_after(&self) -> UnixMs {
        self.not_after
    }

    /// The placement domain.
    pub fn domain(&self) -> &DomainId {
        &self.domain
    }

    /// Whether the request deadline has passed at `now`: a node refuses a create past it.
    pub fn is_late(&self, now: UnixMs) -> bool {
        now > self.not_after
    }

    /// The milliseconds left before the deadline at `now`.
    pub fn budget_ms(&self, now: UnixMs) -> u64 {
        self.not_after.since(now)
    }
}

#[cfg(test)]
#[path = "grant.test.rs"]
mod tests;
