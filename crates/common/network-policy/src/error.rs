//! The errors of policy parsing, validation, decoding and composition.

use std::any::Any;

use agentrun_error::{ErrorExt, InternalCode, PublicCode, StatusCode, stack_trace_debug};
use snafu::{Location, Snafu};

use crate::canonical::PolicyDigest;
use crate::rule::Transport;

/// An error of this crate.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum PolicyError {
    #[snafu(display("the serialized policy document is {size} bytes, over the limit of {limit}"))]
    DocumentTooLarge {
        size: usize,
        limit: usize,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the normalized policy is {size} bytes, over the limit of {limit}"))]
    NormalizedTooLarge {
        size: usize,
        limit: usize,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot parse the policy {what}"))]
    Parse {
        what: &'static str,
        #[snafu(source)]
        error: serde_json::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("allow rules must be present and nonempty exactly for the mode rules"))]
    AllowRules {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the {list} list holds {count} rules, over the limit of {limit}"))]
    TooManyRules {
        list: &'static str,
        count: usize,
        limit: usize,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a rule's {field} list holds {count} entries, over the limit of {limit}"))]
    ListTooLong {
        field: &'static str,
        count: usize,
        limit: usize,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a rule's {field} list is present but empty"))]
    EmptyList {
        field: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a rule names neither domains nor cidrs"))]
    NoDestination {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("ports restrict tcp and udp only, not {transport}"))]
    PortsTransport {
        transport: Transport,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("invalid port range {first}..={last}"))]
    InvalidPortRange {
        first: i64,
        last: i64,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("invalid domain {domain:?}: {reason}"))]
    InvalidDomain {
        domain: String,
        reason: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("invalid CIDR {cidr:?}: {reason}"))]
    InvalidCidr {
        cidr: String,
        reason: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("invalid {kind} {text:?}"))]
    InvalidName {
        kind: &'static str,
        text: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the selection names {count} references, over the limit of {limit}"))]
    TooManyReferences {
        count: usize,
        limit: usize,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the selection's {list} name {reference} twice"))]
    DuplicateReference {
        list: &'static str,
        reference: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("malformed canonical policy bytes at offset {offset}: {reason}"))]
    MalformedBytes {
        offset: usize,
        reason: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the canonical policy bytes are not in normalized form"))]
    NotCanonical {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the policy content has digest {actual}, not {expected}"))]
    DigestMismatch {
        expected: PolicyDigest,
        actual: PolicyDigest,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a packet-inspection binding cannot enforce {what}"))]
    PacketProfile {
        what: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the deny set is invalid: {reason}"))]
    InvalidDenySet {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a trusted direct selector is invalid: {reason}"))]
    InvalidDirectSelector {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for PolicyError {
    fn status_code(&self) -> StatusCode {
        match self {
            // Stored or carried content that fails its own format is a fault of this side.
            PolicyError::MalformedBytes { .. }
            | PolicyError::NotCanonical { .. }
            | PolicyError::DigestMismatch { .. } => {
                StatusCode::Public(PublicCode::Internal.answer())
            }
            PolicyError::PacketProfile { .. } => {
                StatusCode::Public(PublicCode::UnsupportedCombination.answer())
            }
            // The operator's lists are the node's own configuration.
            PolicyError::InvalidDenySet { .. } | PolicyError::InvalidDirectSelector { .. } => {
                StatusCode::Internal(InternalCode::InvalidRequest)
            }
            PolicyError::DocumentTooLarge { .. }
            | PolicyError::NormalizedTooLarge { .. }
            | PolicyError::Parse { .. }
            | PolicyError::AllowRules { .. }
            | PolicyError::TooManyRules { .. }
            | PolicyError::ListTooLong { .. }
            | PolicyError::EmptyList { .. }
            | PolicyError::NoDestination { .. }
            | PolicyError::PortsTransport { .. }
            | PolicyError::InvalidPortRange { .. }
            | PolicyError::InvalidDomain { .. }
            | PolicyError::InvalidCidr { .. }
            | PolicyError::InvalidName { .. }
            | PolicyError::TooManyReferences { .. }
            | PolicyError::DuplicateReference { .. } => {
                StatusCode::Public(PublicCode::InvalidRequest.answer())
            }
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The result of this crate.
pub type Result<T, E = PolicyError> = std::result::Result<T, E>;
