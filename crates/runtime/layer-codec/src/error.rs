//! The errors of this crate.

use std::any::Any;
use std::fmt;

use agentrun_artifact_format::FormatError;
use agentrun_error::{BoxError, ErrorExt, InternalCode, PublicCode, StatusCode, stack_trace_debug};
use snafu::{Location, Snafu};

/// Why layer bytes are refused, as one word.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Refusal {
    /// A record's magic is not its format's.
    Magic,
    /// A record's size field is not its format's.
    Size,
    /// A record's flags are not the ones its place needs.
    Flags,
    /// A segment mapping carries a tag on disk.
    Tag,
    /// The records disagree on the virtual size, or it is not whole sectors.
    VirtualSize,
    /// An index is outside its file or disagrees with what names it.
    Index,
    /// A segment mapping is out of order, out of the disk or out of the layer's data.
    Mapping,
    /// A ZFile record's CRC32C does not match.
    RecordCrc,
    /// A ZFile's geometry is not one a reader reads.
    Geometry,
    /// A ZFile's jump table CRC32C does not match.
    IndexCrc,
    /// A ZFile frame is too short or too long.
    FrameLength,
    /// A ZFile block's CRC32C does not match.
    BlockCrc,
    /// A ZFile decodes to another size than it names.
    OriginalSize,
    /// An LZ4 block does not decode.
    Lz4,
    /// A zstd block does not decode.
    Zstd,
    /// A codec this crate does not decode.
    Codec,
    /// A layer's bytes are not laid out as their object says.
    Layout,
    /// A read outside what the layer or disk holds.
    Range,
}

impl Refusal {
    /// The refusal as one lower-case word.
    pub const fn as_str(self) -> &'static str {
        match self {
            Refusal::Magic => "magic",
            Refusal::Size => "size",
            Refusal::Flags => "flags",
            Refusal::Tag => "tag",
            Refusal::VirtualSize => "virtual_size",
            Refusal::Index => "index",
            Refusal::Mapping => "mapping",
            Refusal::RecordCrc => "record_crc",
            Refusal::Geometry => "geometry",
            Refusal::IndexCrc => "index_crc",
            Refusal::FrameLength => "frame_length",
            Refusal::BlockCrc => "block_crc",
            Refusal::OriginalSize => "original_size",
            Refusal::Lz4 => "lz4",
            Refusal::Zstd => "zstd",
            Refusal::Codec => "codec",
            Refusal::Layout => "layout",
            Refusal::Range => "range",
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
pub enum LayerError {
    #[snafu(display("{what} refused ({refusal}): {detail}"))]
    Refused {
        what: &'static str,
        refusal: Refusal,
        detail: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a byte source failed"))]
    Source {
        source: BoxError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a chain document is refused"))]
    Document {
        source: FormatError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot write to the sink"))]
    Sink {
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the encoded layer passes its bound of {limit} bytes"))]
    SinkFull {
        limit: u64,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a compression thread did not start"))]
    Threads {
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("an encoder was given {detail}"))]
    Input {
        detail: String,
        #[snafu(implicit)]
        location: Location,
    },
}

impl LayerError {
    /// The refusal, if the bytes were refused.
    pub fn refusal(&self) -> Option<Refusal> {
        match self {
            LayerError::Refused { refusal, .. } => Some(*refusal),
            _ => None,
        }
    }
}

impl ErrorExt for LayerError {
    fn status_code(&self) -> StatusCode {
        match self {
            // Bytes that do not decode leave the artifact unreadable; a fetch of a sound copy
            // may succeed.
            LayerError::Refused { .. } => StatusCode::Internal(InternalCode::ArtifactUnavailable),
            LayerError::Source { source, .. } => source.status_code(),
            LayerError::Document { source, .. } => source.status_code(),
            LayerError::Sink { .. } => StatusCode::Internal(InternalCode::BackingFailed),
            LayerError::SinkFull { .. } => {
                StatusCode::Public(PublicCode::PublicationFailed.answer())
            }
            LayerError::Threads { .. } | LayerError::Input { .. } => {
                StatusCode::Public(PublicCode::Internal.answer())
            }
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The result of this crate.
pub type Result<T, E = LayerError> = std::result::Result<T, E>;

/// Refuses layer bytes.
pub(crate) fn refuse<T>(
    what: &'static str,
    refusal: Refusal,
    detail: impl Into<String>,
) -> Result<T> {
    RefusedSnafu {
        what,
        refusal,
        detail: detail.into(),
    }
    .fail()
}

/// Refuses an encoder's input.
pub(crate) fn bad_input<T>(detail: impl Into<String>) -> Result<T> {
    InputSnafu {
        detail: detail.into(),
    }
    .fail()
}
