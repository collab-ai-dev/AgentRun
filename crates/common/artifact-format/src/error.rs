//! The errors of this crate: every refusal of a portable format.

use std::any::Any;
use std::fmt;

use agentrun_error::{ErrorExt, InternalCode, StatusCode, stack_trace_debug};
use agentrun_identity::IdentityError;
use snafu::{Location, Snafu};

/// Why bytes are not a valid portable format, as one word.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Refusal {
    /// Not compact JSON in its one spelling.
    Json,
    /// A key is unknown, missing, repeated or out of its order.
    Key,
    /// A field breaks a rule of its format.
    Invalid,
    /// Above a size limit.
    Size,
    /// Another length than the format's.
    Length,
    /// A CRC32C does not match.
    Crc,
    /// A text is not an identity of its kind.
    Identity,
    /// An unsupported version or major.
    Version,
    /// A publication root's copies are not sorted, unique, UUIDv7 or complete.
    Copies,
    /// A publication root's bundle lengths do not add up to the bytes after its body.
    BundleLength,
    /// A publication root's manifest digest is not its manifest's.
    ManifestDigest,
    /// The bytes do not re-encode to themselves.
    Encoding,
    /// A record of an unknown kind.
    Kind,
    /// A bitmap bit set past its page count.
    BitsPastEnd,
}

impl Refusal {
    /// The refusal as one lower-case word.
    pub const fn as_str(self) -> &'static str {
        match self {
            Refusal::Json => "json",
            Refusal::Key => "key",
            Refusal::Invalid => "invalid",
            Refusal::Size => "size",
            Refusal::Length => "length",
            Refusal::Crc => "crc",
            Refusal::Identity => "identity",
            Refusal::Version => "version",
            Refusal::Copies => "copies",
            Refusal::BundleLength => "bundle_length",
            Refusal::ManifestDigest => "manifest_digest",
            Refusal::Encoding => "encoding",
            Refusal::Kind => "kind",
            Refusal::BitsPastEnd => "bits_past_end",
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
pub enum FormatError {
    #[snafu(display("malformed JSON at byte {offset}: {reason}"))]
    Json {
        offset: usize,
        reason: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("expected key `{expected}` at byte {offset}, found {found}"))]
    Key {
        offset: usize,
        expected: &'static str,
        found: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what}: {reason}"))]
    Invalid {
        what: &'static str,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} is {actual} bytes, above its limit of {limit}"))]
    TooLarge {
        what: &'static str,
        actual: u64,
        limit: u64,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} is {actual} bytes, not {expected}"))]
    Length {
        what: &'static str,
        expected: u64,
        actual: u64,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the CRC32C of {what} does not match"))]
    Crc {
        what: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} is not an identity of its kind"))]
    Identity {
        what: &'static str,
        source: IdentityError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} has version {version}, which this reader does not read"))]
    Version {
        what: &'static str,
        version: u64,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the publication root's copies are refused: {reason}"))]
    Copies {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display(
        "the bundle names {named} bytes, but {carried} bytes follow the publication root's body"
    ))]
    BundleLength {
        named: u64,
        carried: u64,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the manifest digest is not the digest of the embedded manifest"))]
    ManifestDigest {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{what} does not re-encode to the bytes read"))]
    Encoding {
        what: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a chunk record of kind {kind:02x?}, neither CHNK nor FMTC"))]
    RecordKind {
        kind: [u8; 4],
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("bit {bit} is set past the bitmap's {pages} pages"))]
    BitsPastEnd {
        pages: u64,
        bit: u64,
        #[snafu(implicit)]
        location: Location,
    },
}

impl FormatError {
    /// The refusal this error stands for.
    pub fn refusal(&self) -> Refusal {
        match self {
            FormatError::Json { .. } => Refusal::Json,
            FormatError::Key { .. } => Refusal::Key,
            FormatError::Invalid { .. } => Refusal::Invalid,
            FormatError::TooLarge { .. } => Refusal::Size,
            FormatError::Length { .. } => Refusal::Length,
            FormatError::Crc { .. } => Refusal::Crc,
            FormatError::Identity { .. } => Refusal::Identity,
            FormatError::Version { .. } => Refusal::Version,
            FormatError::Copies { .. } => Refusal::Copies,
            FormatError::BundleLength { .. } => Refusal::BundleLength,
            FormatError::ManifestDigest { .. } => Refusal::ManifestDigest,
            FormatError::Encoding { .. } => Refusal::Encoding,
            FormatError::RecordKind { .. } => Refusal::Kind,
            FormatError::BitsPastEnd { .. } => Refusal::BitsPastEnd,
        }
    }
}

impl FormatError {
    /// Whether the bytes are damaged: another copy of the object may be sound. Every other
    /// refusal is of what the writer wrote, and every copy says the same.
    pub fn is_damage(&self) -> bool {
        matches!(
            self.refusal(),
            Refusal::Crc | Refusal::Length | Refusal::BundleLength | Refusal::BitsPastEnd
        )
    }
}

impl ErrorExt for FormatError {
    fn status_code(&self) -> StatusCode {
        StatusCode::Internal(match self {
            // A node of another build may read it.
            FormatError::Version { .. } => InternalCode::NodeInfeasible,
            _ if self.is_damage() => InternalCode::ArtifactUnavailable,
            _ => InternalCode::Unsupported,
        })
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The result of this crate.
pub type Result<T, E = FormatError> = std::result::Result<T, E>;

/// Refuses a field that breaks a rule of its format.
pub(crate) fn invalid<T>(what: &'static str, reason: impl Into<String>) -> Result<T> {
    InvalidSnafu {
        what,
        reason: reason.into(),
    }
    .fail()
}

/// Refuses `actual` above `limit`.
pub(crate) fn check_limit(what: &'static str, actual: u64, limit: u64) -> Result<()> {
    if actual > limit {
        return TooLargeSnafu {
            what,
            actual,
            limit,
        }
        .fail();
    }
    Ok(())
}

#[cfg(test)]
#[path = "error.test.rs"]
mod tests;
