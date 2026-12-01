//! The one error of the formats: a refusal that names the format and the field it is about.

use std::any::Any;
use std::fmt;

use agentrun_error::{ErrorExt, InternalCode, StatusCode};
use snafu::{Location, Snafu};

/// The file or record a refusal is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Format {
    /// The 4096-byte header of a local delta.
    DeltaHeader,
    /// The ownership map of a local delta and its CRC table.
    OwnershipMap,
    /// A whole local delta file.
    Delta,
    /// A stack of sealed deltas over a base.
    Chain,
    /// A chain index.
    ChainIndex,
    /// A read-only device descriptor.
    DeviceDescriptor,
    /// A device record.
    DeviceRecord,
    /// A memory run table.
    RunTable,
    /// A dirty set file of a dirty page round.
    DirtySet,
}

impl Format {
    /// The format's name in a message.
    pub const fn as_str(self) -> &'static str {
        match self {
            Format::DeltaHeader => "delta header",
            Format::OwnershipMap => "ownership map",
            Format::Delta => "delta",
            Format::Chain => "chain",
            Format::ChainIndex => "chain index",
            Format::DeviceDescriptor => "device descriptor",
            Format::DeviceRecord => "device record",
            Format::RunTable => "run table",
            Format::DirtySet => "dirty set",
        }
    }
}

impl fmt::Display for Format {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A refusal of bytes that break a format's rules, or of a value that cannot be encoded.
///
/// Every variant names the field or the rule it refuses ([`FormatError::refused`]).
#[agentrun_error::stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum FormatError {
    #[snafu(display("{format}: `{field}` needs {expected} bytes, the input holds {actual}"))]
    Length {
        format: Format,
        field: &'static str,
        expected: u64,
        actual: u64,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display(
        "{format}: the magic is \"{}\", not \"{}\"",
        found.escape_ascii(),
        expected.escape_ascii()
    ))]
    Magic {
        format: Format,
        found: [u8; 8],
        expected: [u8; 8],
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display(
        "{format}: version \"{}\" is not supported, only \"{}\"",
        found.escape_ascii(),
        expected.escape_ascii()
    ))]
    Version {
        format: Format,
        found: [u8; 8],
        expected: [u8; 8],
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display(
        "{format}: the CRC32C of `{field}` is {computed:#010x}, the file records {stored:#010x}"
    ))]
    Checksum {
        format: Format,
        field: &'static str,
        stored: u32,
        computed: u32,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("{format}: `{field}` is {value}: {reason}"))]
    Value {
        format: Format,
        field: &'static str,
        value: u64,
        reason: &'static str,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display("{format}: `{field}` is not a plain file name: {reason}"))]
    Name {
        format: Format,
        field: &'static str,
        reason: &'static str,
        #[snafu(implicit)]
        location: Location,
    },
    #[snafu(display(
        "{format}: run {index} starts at {first}, before the run before it ends at {end}"
    ))]
    Overlap {
        format: Format,
        index: u64,
        first: u64,
        end: u64,
        #[snafu(implicit)]
        location: Location,
    },
}

impl FormatError {
    /// The format the refusal is about.
    pub fn format(&self) -> Format {
        match self {
            FormatError::Length { format, .. }
            | FormatError::Magic { format, .. }
            | FormatError::Version { format, .. }
            | FormatError::Checksum { format, .. }
            | FormatError::Value { format, .. }
            | FormatError::Name { format, .. }
            | FormatError::Overlap { format, .. } => *format,
        }
    }

    /// The field or rule the refusal names, such as `header_crc`, `parent_name` or `overlap`.
    pub fn refused(&self) -> &'static str {
        match self {
            FormatError::Magic { .. } | FormatError::Version { .. } => "magic",
            FormatError::Overlap { .. } => "overlap",
            FormatError::Length { field, .. }
            | FormatError::Checksum { field, .. }
            | FormatError::Value { field, .. }
            | FormatError::Name { field, .. } => field,
        }
    }
}

impl ErrorExt for FormatError {
    fn status_code(&self) -> StatusCode {
        match self.format() {
            // A transient file the VMM writes: a refusal is the VMM's fault.
            Format::DirtySet => StatusCode::Internal(InternalCode::VmmFailed),
            // A node-local file this node cannot use: a create goes to another node.
            Format::DeltaHeader
            | Format::OwnershipMap
            | Format::Delta
            | Format::Chain
            | Format::ChainIndex
            | Format::DeviceDescriptor
            | Format::DeviceRecord
            | Format::RunTable => StatusCode::Internal(InternalCode::NotRestorable),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The result of every encoder and decoder of the crate.
pub type Result<T, E = FormatError> = std::result::Result<T, E>;

#[cfg(test)]
#[path = "error.test.rs"]
mod tests;
