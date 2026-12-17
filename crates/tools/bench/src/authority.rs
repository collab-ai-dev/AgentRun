//! The authority of a report: what its result counts for.

use serde::Serialize;

/// What a report counts for. The bench decides it from the build and the host; the operator only
/// attests the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Authority {
    /// A debug build, a host that is not Linux, a nested guest or a simulated VMM: the result
    /// counts for nothing but the run's own flow.
    NotAuthoritative,
    /// The host was not attested exclusive, its pressure stall could not be read or exceeded the
    /// baseline's, or another run was seen: the result is an upper bound.
    Shared,
    /// The operator attested the host, and its stall stayed within the baseline's: a result.
    Exclusive,
}

impl Authority {
    /// The authority's name in a report.
    pub const fn as_str(self) -> &'static str {
        match self {
            Authority::NotAuthoritative => "not_authoritative",
            Authority::Shared => "shared",
            Authority::Exclusive => "exclusive",
        }
    }

    /// Whether the result is authoritative: only an exclusive run is.
    pub const fn is_authoritative(self) -> bool {
        matches!(self, Authority::Exclusive)
    }
}

/// What the bench knows about the build and the host when it decides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Conditions {
    /// The binary was built with debug assertions.
    pub debug_build: bool,
    /// The host runs Linux.
    pub linux: bool,
    /// The host is itself a guest of a hypervisor; `None` when it could not be told.
    pub nested_guest: Option<bool>,
    /// A case drives a simulated VMM.
    pub simulated_vmm: bool,
    /// The operator attested the host exclusive.
    pub attested_exclusive: bool,
    /// The CPU and I/O pressure stall could be read at the start and at the end.
    pub pressure_readable: bool,
    /// Whether the stall stayed within the baseline's; `None` when no baseline of this host and
    /// level holds one yet, which leaves nothing to exceed: the first exclusive runs of a host are
    /// what its baseline is built from.
    pub stall_within_baseline: Option<bool>,
    /// Another VMM, node or bench ran on the host at the start or at the end.
    pub other_runs_seen: bool,
}

/// The authority and every reason that kept it from a higher one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision {
    pub authority: Authority,
    pub reasons: Vec<&'static str>,
}

/// Decides the authority. A condition that cannot be proven counts against the run; a stall
/// no baseline bounds yet is not such a condition.
pub fn decide(conditions: &Conditions) -> Decision {
    let mut reasons = Vec::new();
    if conditions.debug_build {
        reasons.push("a debug build");
    }
    if !conditions.linux {
        reasons.push("the host is not Linux");
    }
    match conditions.nested_guest {
        Some(true) => reasons.push("the host is a guest of a hypervisor"),
        None => reasons.push("whether the host is a guest of a hypervisor is unknown"),
        Some(false) => {}
    }
    if conditions.simulated_vmm {
        reasons.push("a simulated VMM");
    }
    if !reasons.is_empty() {
        return Decision {
            authority: Authority::NotAuthoritative,
            reasons,
        };
    }

    if !conditions.attested_exclusive {
        reasons.push("the host was not attested exclusive");
    }
    if !conditions.pressure_readable {
        reasons.push("no pressure stall information could be read");
    }
    if conditions.stall_within_baseline == Some(false) {
        reasons.push("the pressure stall exceeded the baseline's");
    }
    if conditions.other_runs_seen {
        reasons.push("another VMM, node or bench ran on the host");
    }
    let authority = if reasons.is_empty() {
        Authority::Exclusive
    } else {
        Authority::Shared
    };
    Decision { authority, reasons }
}

#[cfg(test)]
#[path = "authority.test.rs"]
mod tests;
