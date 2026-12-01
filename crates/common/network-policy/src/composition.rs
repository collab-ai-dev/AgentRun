//! A sandbox's resolved policies, judged together.

use std::net::IpAddr;
use std::sync::Arc;

use snafu::ensure;

use crate::canonical::CanonicalPolicy;
use crate::document::{Audit, PolicyDocument, Verdict};
use crate::domain::DomainName;
use crate::egress::InspectionProfile;
use crate::error::{PacketProfileSnafu, Result, TooManyReferencesSnafu};
use crate::rule::Flow;
use crate::selection::MAX_REFERENCES;

/// A selection with its references resolved to content, plus the tenant's ceiling.
///
/// The restrictions, the inline content and the ceiling each intersect; the grants, where
/// present, form one union intersected with them, and an empty grant list allows nothing. Every
/// explicit deny of every component wins. The node's deny set is judged apart, before any policy.
#[derive(Clone, Debug, Default)]
pub struct Composition {
    restrictions: Vec<Arc<CanonicalPolicy>>,
    grants: Option<Vec<Arc<CanonicalPolicy>>>,
    inline: Option<Arc<CanonicalPolicy>>,
    ceiling: Option<Arc<CanonicalPolicy>>,
}

impl Composition {
    /// A composition from resolved content: at most [`MAX_REFERENCES`] restrictions and grants
    /// together.
    pub fn new(
        restrictions: Vec<Arc<CanonicalPolicy>>,
        grants: Option<Vec<Arc<CanonicalPolicy>>>,
        inline: Option<Arc<CanonicalPolicy>>,
        ceiling: Option<Arc<CanonicalPolicy>>,
    ) -> Result<Self> {
        let count = restrictions.len() + grants.as_ref().map_or(0, Vec::len);
        ensure!(
            count <= MAX_REFERENCES,
            TooManyReferencesSnafu {
                count,
                limit: MAX_REFERENCES
            }
        );
        Ok(Composition {
            restrictions,
            grants,
            inline,
            ceiling,
        })
    }

    /// The restrictions.
    pub fn restrictions(&self) -> &[Arc<CanonicalPolicy>] {
        &self.restrictions
    }

    /// The grants; `None` when the selection names no grant list.
    pub fn grants(&self) -> Option<&[Arc<CanonicalPolicy>]> {
        self.grants.as_deref()
    }

    /// The inline content.
    pub fn inline(&self) -> Option<&Arc<CanonicalPolicy>> {
        self.inline.as_ref()
    }

    /// The tenant's ceiling.
    pub fn ceiling(&self) -> Option<&Arc<CanonicalPolicy>> {
        self.ceiling.as_ref()
    }

    /// Every document of the composition.
    pub fn documents(&self) -> impl Iterator<Item = &PolicyDocument> {
        self.intersecting()
            .chain(self.grants.iter().flatten().map(|policy| policy.document()))
    }

    /// The documents that intersect: restrictions, inline content, ceiling.
    fn intersecting(&self) -> impl Iterator<Item = &PolicyDocument> {
        self.restrictions
            .iter()
            .chain(self.inline.iter())
            .chain(self.ceiling.iter())
            .map(|policy| policy.document())
    }

    /// The level the composition records at: the highest of its documents. A component can turn
    /// audit on; none can turn it off.
    pub fn audit(&self) -> Audit {
        self.documents()
            .map(PolicyDocument::audit)
            .max()
            .unwrap_or(Audit::None)
    }

    /// Whether any component holds a rule with a domain.
    pub fn has_domain_rules(&self) -> bool {
        self.documents().any(PolicyDocument::has_domain_rules)
    }

    /// Checks that a binding of `profile` can enforce the composition: packet rules cannot
    /// enforce a domain selector and cannot record each flow.
    pub fn check_profile(&self, profile: InspectionProfile) -> Result<()> {
        if profile.inspects() {
            return Ok(());
        }
        ensure!(
            !self.has_domain_rules(),
            PacketProfileSnafu {
                what: "a domain selector"
            }
        );
        ensure!(
            self.audit() == Audit::None,
            PacketProfileSnafu {
                what: "an audit level other than none"
            }
        );
        Ok(())
    }

    /// Judges a flow: any explicit deny wins; then every intersecting document must allow it,
    /// and one grant must where grants are present.
    pub fn judge_flow(&self, flow: &Flow<'_>) -> Verdict {
        self.judge(
            |document| document.denies_flow(flow),
            |document| document.allows_flow(flow),
        )
    }

    /// Judges a DNS query name: the name must pass every layer.
    pub fn judge_query(&self, name: &DomainName) -> Verdict {
        self.judge(
            |document| document.denies_query(name),
            |document| document.passes_query(name),
        )
    }

    /// Judges one address of a DNS answer to the query `name`, as a (name, address) pair.
    pub fn judge_answer(&self, name: &DomainName, address: IpAddr) -> Verdict {
        self.judge(
            |document| document.denies_answer(name, address),
            |document| document.allows_answer(name, address),
        )
    }

    fn judge(
        &self,
        denies: impl Fn(&PolicyDocument) -> bool,
        allows: impl Fn(&PolicyDocument) -> bool,
    ) -> Verdict {
        if self.documents().any(&denies) {
            return Verdict::Denied;
        }
        let intersected = self.intersecting().all(&allows);
        let granted = match &self.grants {
            None => true,
            Some(grants) => grants.iter().any(|policy| allows(policy.document())),
        };
        if intersected && granted {
            Verdict::Allowed
        } else {
            Verdict::NotAllowed
        }
    }
}

#[cfg(test)]
#[path = "composition.test.rs"]
mod tests;
