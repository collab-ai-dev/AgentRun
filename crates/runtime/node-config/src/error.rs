//! The errors of this crate.

use std::any::Any;
use std::fmt;

use agentrun_error::{ErrorExt, PublicCode, StatusCode, stack_trace_debug};
use snafu::{Location, Snafu};

/// One rule a configuration breaks: the key, and the rule.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Violation {
    /// The key, dotted from the file's root (`capacity.memory.overcommit`).
    pub key: String,
    /// The rule it breaks.
    pub rule: String,
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.key, self.rule)
    }
}

/// The violations of one configuration, every one of them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Violations(pub Vec<Violation>);

impl fmt::Display for Violations {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, violation) in self.0.iter().enumerate() {
            if index > 0 {
                f.write_str("; ")?;
            }
            write!(f, "{violation}")?;
        }
        Ok(())
    }
}

/// An error of this crate.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum NodeConfigError {
    #[snafu(display("the node configuration is not valid TOML of the node file"))]
    Parse {
        #[snafu(source)]
        error: toml::de::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the node configuration breaks {} rule(s): {violations}", violations.0.len()))]
    Invalid {
        violations: Violations,
        #[snafu(implicit)]
        location: Location,
    },
}

impl NodeConfigError {
    /// The rules a valid TOML file breaks; empty for a parse error.
    pub fn violations(&self) -> &[Violation] {
        match self {
            NodeConfigError::Invalid { violations, .. } => &violations.0,
            NodeConfigError::Parse { .. } => &[],
        }
    }
}

impl ErrorExt for NodeConfigError {
    fn status_code(&self) -> StatusCode {
        // A configuration the node refuses never starts it: nothing degrades silently.
        StatusCode::Public(PublicCode::InvalidRequest.answer())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The result of this crate.
pub type Result<T, E = NodeConfigError> = std::result::Result<T, E>;
