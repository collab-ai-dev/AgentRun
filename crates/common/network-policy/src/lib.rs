//! Pure network policy: documents, canonical bytes and digests, selection, matching.
//!
//! - [`PolicyDocument`] parses, validates and normalizes a tenant's policy document;
//!   [`CanonicalBytes`] and [`PolicyDigest`] are its content identity.
//! - [`MatchRule`] is a normalized rule and judges a [`Flow`]; a document judges flows, DNS
//!   query names and DNS answers ([`Verdict`]).
//! - [`Selection`] names exact [`PolicyVersion`]s; [`Composition`] judges the resolved content of
//!   a selection together with the tenant's ceiling.
//! - [`CanonicalPolicy`] is the content a node pins and judges by, decoded from canonical bytes
//!   or parsed from a document.
//! - [`DenySet`] is what no guest reaches whatever its policy allows, judged on a
//!   [`Destination`] in its canonical form under the node's [`Nat64Prefix`]es.
//! - [`DirectSelectors`] are the destinations a node forwards past its workers, and
//!   [`Composition::direct_routes`] tells which of them a composition permits whole.
//!
//! Nothing here performs I/O.

#![forbid(unsafe_code)]

mod canonical;
mod cidr;
mod composition;
mod deny;
mod direct;
mod document;
mod domain;
mod egress;
mod error;
mod rule;
mod selection;
mod version;

pub use canonical::{CanonicalBytes, CanonicalPolicy, HEADER, PolicyDigest};
pub use cidr::{Cidr, Family, canonical_address};
pub use composition::Composition;
pub use deny::{
    AddressRange, DenySet, Destination, FORWARD_SOURCE, MULTICAST_RANGES, NODE_RANGES, Nat64Prefix,
    PRIVATE_RANGES, bits as address_bits, merge as merge_ranges, overlaps, parse_list,
};
pub use direct::{
    DIRECT_WORDS, DirectRoutes, DirectSelector, DirectSelectors, MAX_DIRECT_PORTS,
    MAX_DIRECT_SELECTORS,
};
pub use document::{
    Allow, AllowMode, Audit, MAX_DOCUMENT_BYTES, MAX_RULES, PolicyDocument, Verdict,
};
pub use domain::{DomainKind, DomainName, DomainPattern, MAX_LABEL_LEN, MAX_NAME_LEN};
pub use egress::{EgressMode, InspectionProfile};
pub use error::{PolicyError, Result};
pub use rule::{
    Flow, FlowTransport, MAX_CIDRS, MAX_DOMAINS, MAX_PORT_RANGES, MatchRule, PortRange, Transport,
    UnknownTransport,
};
pub use selection::{MAX_REFERENCES, PolicyId, PolicyReference, PolicyVersion, Selection};
pub use version::{
    MAX_TENANT_CHANGES, MAX_TENANT_CONTENTS, MAX_TENANT_VERSIONS, PublishOutcome, VersionRecord,
    VersionState,
};
