//! The life of a published policy version, the publish outcome, and the tenant catalog bounds.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::canonical::PolicyDigest;
use crate::selection::PolicyReference;

/// The most versions a tenant's catalog holds.
pub const MAX_TENANT_VERSIONS: usize = 10_000;

/// The most distinct contents a tenant's catalog holds.
pub const MAX_TENANT_CONTENTS: usize = 10_000;

/// The most changes a tenant's catalog records.
pub const MAX_TENANT_CHANGES: usize = 100_000;

/// The state of a published version.
///
/// `active` → `retired` (no new selection may reference it; running sandboxes keep it) →
/// `revoked` (no new reference, and every running binding that pins it is closed or replaced).
/// Revocation is irreversible; retiring and revoking are idempotent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VersionState {
    /// Published and selectable.
    Active,
    /// Not selectable; running bindings keep it.
    Retired,
    /// Not selectable; running bindings are closed or replaced.
    Revoked,
}

impl VersionState {
    /// The state after a retire: an active version is retired; a retired or revoked version
    /// keeps its state.
    pub const fn retire(self) -> VersionState {
        match self {
            VersionState::Active | VersionState::Retired => VersionState::Retired,
            VersionState::Revoked => VersionState::Revoked,
        }
    }

    /// The state after a revoke: always revoked.
    pub const fn revoke(self) -> VersionState {
        VersionState::Revoked
    }

    /// Whether a new selection may reference the version.
    pub const fn is_selectable(self) -> bool {
        matches!(self, VersionState::Active)
    }

    /// Whether a running binding that pins the version may keep it.
    pub const fn keeps_bindings(self) -> bool {
        matches!(self, VersionState::Active | VersionState::Retired)
    }

    /// The state's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            VersionState::Active => "active",
            VersionState::Retired => "retired",
            VersionState::Revoked => "revoked",
        }
    }
}

impl fmt::Display for VersionState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A published version: its reference, its content digest and its state. The record is not
/// part of the content: the same content may be several versions.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct VersionRecord {
    /// The policy and version.
    pub reference: PolicyReference,
    /// The content digest.
    pub digest: PolicyDigest,
    /// The state.
    pub state: VersionState,
}

/// The outcome of publishing content as a version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PublishOutcome {
    /// The version is new: `201` with the record.
    Created,
    /// The version already holds the same content: `200`, content-idempotent.
    Unchanged,
    /// The version holds other content: `409`.
    Conflict,
}

impl PublishOutcome {
    /// The outcome of publishing content of digest `content` as a version that holds `existing`,
    /// if anything.
    pub fn of(existing: Option<&PolicyDigest>, content: &PolicyDigest) -> PublishOutcome {
        match existing {
            None => PublishOutcome::Created,
            Some(existing) if existing == content => PublishOutcome::Unchanged,
            Some(_) => PublishOutcome::Conflict,
        }
    }

    /// The HTTP status of the outcome.
    pub const fn http_status(self) -> u16 {
        match self {
            PublishOutcome::Created => 201,
            PublishOutcome::Unchanged => 200,
            PublishOutcome::Conflict => 409,
        }
    }
}

#[cfg(test)]
#[path = "version.test.rs"]
mod tests;
