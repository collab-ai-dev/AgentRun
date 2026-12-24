//! Which run is obsolete. A node that was cut off, or passed over, may hold a run that its sandbox
//! has left. Only the anchor can say so, and only positive evidence ends a run: that an anchor
//! says nothing of it, or cannot be read, proves nothing.

use agentrun_identity::Uuid;
use agentrun_internal_api::models::{NodeInstanceKey, SandboxAnchor};

/// One run at one node.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub owner: NodeInstanceKey,
    pub tenancy: u64,
    pub execution_id: Uuid,
}

/// Why a run is obsolete.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Superseded {
    /// The sandbox runs, or is archived, at a higher tenancy.
    ByTenancy,
    /// The sandbox was deleted at the run's tenancy or a higher one.
    ByTombstone,
    /// The anchor took this very assignment back.
    ByRevert,
}

/// What an anchor says of a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The run is its sandbox's.
    Current,
    /// The run must end.
    Obsolete(Superseded),
    /// Two owners at one tenancy: a defect, which no code may settle by ending a run.
    Conflict,
    /// The anchor says nothing of the run.
    Unknown,
}

/// Judges `run` by its sandbox's `anchor`, read after the run was seen.
pub fn judge(anchor: Option<&SandboxAnchor>, run: &Run) -> Verdict {
    let tenancy_of = |text: &str| text.parse::<u64>().ok();
    match anchor {
        None => Verdict::Unknown,
        Some(SandboxAnchor::ActiveAnchor(anchor)) => match tenancy_of(&anchor.tenancy) {
            Some(tenancy) if tenancy > run.tenancy => Verdict::Obsolete(Superseded::ByTenancy),
            Some(tenancy) if tenancy == run.tenancy && anchor.owner == run.owner => {
                Verdict::Current
            }
            Some(tenancy) if tenancy == run.tenancy => Verdict::Conflict,
            _ => Verdict::Unknown,
        },
        Some(SandboxAnchor::ArchivedAnchor(anchor)) => match tenancy_of(&anchor.tenancy) {
            Some(tenancy) if tenancy > run.tenancy => Verdict::Obsolete(Superseded::ByTenancy),
            Some(tenancy)
                if tenancy == run.tenancy && anchor.reverted_owner.as_ref() == Some(&run.owner) =>
            {
                Verdict::Obsolete(Superseded::ByRevert)
            }
            _ => Verdict::Unknown,
        },
        Some(SandboxAnchor::DeletedAnchor(anchor)) => match tenancy_of(&anchor.tenancy) {
            Some(tenancy) if tenancy >= run.tenancy => Verdict::Obsolete(Superseded::ByTombstone),
            _ => Verdict::Unknown,
        },
    }
}

#[cfg(test)]
#[path = "runs.test.rs"]
mod tests;
