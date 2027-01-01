//! A sandbox's resolved policies, judged together.

use std::sync::Arc;

use snafu::ensure;

use crate::canonical::CanonicalPolicy;
use crate::deny::Destination;
use crate::document::{Audit, PolicyDocument, Verdict};
use crate::domain::DomainName;
use crate::egress::InspectionProfile;
use crate::error::{PacketProfileSnafu, Result, TooManyReferencesSnafu};
use crate::rule::{Flow, FlowTransport};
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
    /// The highest audit level of the documents.
    audit: Audit,
    has_domain_rules: bool,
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
        Self::bounded(restrictions, grants, inline, ceiling, MAX_REFERENCES)
    }

    /// A composition as the process that resolved it sends it: its inline content and its
    /// ceiling are among the restrictions, beside at most [`MAX_REFERENCES`] references.
    pub fn folded(
        restrictions: Vec<Arc<CanonicalPolicy>>,
        grants: Option<Vec<Arc<CanonicalPolicy>>>,
    ) -> Result<Self> {
        Self::bounded(restrictions, grants, None, None, MAX_REFERENCES + 2)
    }

    fn bounded(
        restrictions: Vec<Arc<CanonicalPolicy>>,
        grants: Option<Vec<Arc<CanonicalPolicy>>>,
        inline: Option<Arc<CanonicalPolicy>>,
        ceiling: Option<Arc<CanonicalPolicy>>,
        limit: usize,
    ) -> Result<Self> {
        let count = restrictions.len() + grants.as_ref().map_or(0, Vec::len);
        ensure!(count <= limit, TooManyReferencesSnafu { count, limit });
        let mut composition = Composition {
            restrictions,
            grants,
            inline,
            ceiling,
            audit: Audit::None,
            has_domain_rules: false,
        };
        let audit = composition.documents().map(PolicyDocument::audit).max();
        composition.audit = audit.unwrap_or(Audit::None);
        let named = composition
            .documents()
            .any(PolicyDocument::has_domain_rules);
        composition.has_domain_rules = named;
        Ok(composition)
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
    pub(crate) fn intersecting(&self) -> impl Iterator<Item = &PolicyDocument> {
        self.restrictions
            .iter()
            .chain(self.inline.iter())
            .chain(self.ceiling.iter())
            .map(|policy| policy.document())
    }

    /// The level the composition records at: the highest of its documents. A component can turn
    /// audit on; none can turn it off.
    pub fn audit(&self) -> Audit {
        self.audit
    }

    /// Whether any component holds a rule with a domain.
    pub fn has_domain_rules(&self) -> bool {
        self.has_domain_rules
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

    /// Judges a flow to `destination`, of the verified name `name` where it has one. Where two
    /// addresses name the destination, a deny of either refuses it, and a document allows it by
    /// either: one document may know it as IPv4 and another as IPv6.
    pub fn judge_destination(
        &self,
        transport: FlowTransport,
        destination: &Destination,
        name: Option<&DomainName>,
    ) -> Verdict {
        let either = |judge: &dyn Fn(&Flow<'_>) -> bool| {
            flows(transport, destination, name).any(|flow| judge(&flow))
        };
        self.judge(
            |document| either(&|flow| document.denies_flow(flow)),
            |document| either(&|flow| document.allows_flow(flow)),
        )
    }

    /// Whether a document denies the alias `alias` that a verified name resolved through, for a
    /// flow to `destination`. An alias needs no rule that allows it.
    pub fn denies_alias(
        &self,
        transport: FlowTransport,
        destination: &Destination,
        alias: &DomainName,
    ) -> bool {
        self.documents().any(|document| {
            flows(transport, destination, Some(alias)).any(|flow| document.denies_flow(&flow))
        })
    }

    /// Whether a document denies the alias `alias` of a DNS answer that gives `destinations`,
    /// whatever flow would follow.
    pub fn denies_alias_of_answer(&self, alias: &DomainName, destinations: &[Destination]) -> bool {
        self.documents().any(|document| {
            let mut addresses = destinations.iter().flat_map(Destination::addresses);
            document.denies_query(alias)
                || addresses.any(|address| document.denies_answer(alias, address))
        })
    }

    /// Judges a DNS query name: the name must pass every layer.
    pub fn judge_query(&self, name: &DomainName) -> Verdict {
        self.judge(
            |document| document.denies_query(name),
            |document| document.passes_query(name),
        )
    }

    /// Judges one address of a DNS answer to the query `name`, as a (name, address) pair: where
    /// two addresses name it, as [`Composition::judge_destination`] does.
    pub fn judge_answer(&self, name: &DomainName, destination: &Destination) -> Verdict {
        self.judge(
            |document| {
                let mut addresses = destination.addresses();
                addresses.any(|address| document.denies_answer(name, address))
            },
            |document| {
                let mut addresses = destination.addresses();
                addresses.any(|address| document.allows_answer(name, address))
            },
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

/// The flow by each address that names `destination`. A translator turns ICMPv6 to an address that
/// embeds an IPv4 one into ICMP.
fn flows<'a>(
    transport: FlowTransport,
    destination: &Destination,
    name: Option<&'a DomainName>,
) -> impl Iterator<Item = Flow<'a>> {
    destination.addresses().map(move |address| {
        let transport = match transport {
            FlowTransport::Icmpv6 if address.is_ipv4() => FlowTransport::Icmp,
            other => other,
        };
        let flow = Flow::new(transport, address);
        match name {
            Some(name) => flow.with_verified_name(name),
            None => flow,
        }
    })
}

#[cfg(test)]
#[path = "composition.test.rs"]
mod tests;
