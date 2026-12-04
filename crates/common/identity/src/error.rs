//! The errors of identity parsing and derivation.

use std::any::Any;
use std::fmt;

use agentrun_error::{ErrorExt, InternalCode, PublicCode, StatusCode, stack_trace_debug};
use snafu::{Location, Snafu};

/// Why a text is not an identity of its kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Refusal {
    /// The text has another length than the kind's.
    InvalidLength,
    /// A separator or a fixed part is missing or misplaced.
    InvalidFormat,
    /// A character outside the kind's alphabet, upper case included.
    InvalidCharacter,
    /// A value outside the kind's range.
    OutOfRange,
    /// A UUID of another version than the kind requires.
    InvalidVersion,
}

impl Refusal {
    /// The refusal's text, as the vectors spell it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Refusal::InvalidLength => "invalid_length",
            Refusal::InvalidFormat => "invalid_format",
            Refusal::InvalidCharacter => "invalid_character",
            Refusal::OutOfRange => "out_of_range",
            Refusal::InvalidVersion => "invalid_version",
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// An error of this crate.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum IdentityError {
    #[snafu(display("not a valid {kind}: {refusal}"))]
    Invalid {
        kind: &'static str,
        refusal: Refusal,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a request body holds a floating-point number"))]
    FloatInBody {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the {what} counter overflows"))]
    Overflow {
        what: &'static str,
        #[snafu(implicit)]
        location: Location,
    },
}

impl IdentityError {
    /// The refusal of a text that is not an identity, if this is one.
    pub fn refusal(&self) -> Option<Refusal> {
        match self {
            IdentityError::Invalid { refusal, .. } => Some(*refusal),
            IdentityError::FloatInBody { .. } | IdentityError::Overflow { .. } => None,
        }
    }
}

impl ErrorExt for IdentityError {
    fn status_code(&self) -> StatusCode {
        match self {
            IdentityError::Invalid { .. } | IdentityError::FloatInBody { .. } => {
                StatusCode::Public(PublicCode::InvalidRequest.answer())
            }
            // A counter that cannot move refuses the transition that would move it.
            IdentityError::Overflow { .. } => StatusCode::Internal(InternalCode::Conflict),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The result of this crate.
pub type Result<T, E = IdentityError> = std::result::Result<T, E>;

pub(crate) fn refuse<T>(kind: &'static str, refusal: Refusal) -> Result<T> {
    InvalidSnafu { kind, refusal }.fail()
}
