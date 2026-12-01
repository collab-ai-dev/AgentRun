//! The generator's error.

use std::any::Any;
use std::path::PathBuf;

use agentrun_error::{ErrorExt, PublicCode, StatusCode, stack_trace_debug};
use snafu::{Location, Snafu};

use crate::wire_json::WireError;

/// A result of the generator.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Why generation, a check or a vector check failed.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum Error {
    #[snafu(display("usage: {message}"))]
    Usage {
        message: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot read {}", path.display()))]
    Read {
        path: PathBuf,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot write {}", path.display()))]
    Write {
        path: PathBuf,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot make a temporary directory"))]
    TempDir {
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the vendored protoc is missing for this host"))]
    ProtocMissing {
        #[snafu(source)]
        error: protoc_bin_vendored::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot run the vendored protoc"))]
    ProtocRun {
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("protoc refused the schemas: {stderr}"))]
    ProtocFailed {
        stderr: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("protoc wrote a descriptor set that does not decode"))]
    DescriptorSet {
        #[snafu(source)]
        error: prost::DecodeError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the schemas have no file {file}"))]
    MissingSchema {
        file: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot generate the code of {package}"))]
    Generate {
        package: String,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("line {line} of a manifest is not `<sha256>  <label>`"))]
    ManifestLine {
        line: usize,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a manifest's labels are not sorted and unique at {label}"))]
    ManifestOrder {
        label: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display(
        "the generated files differ from what their inputs generate ({}): run code generation (npm run codegen)",
        files.join(", ")
    ))]
    Drift {
        files: Vec<String>,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the vector copy differs from its manifest: {}", problems.join("; ")))]
    VectorCopy {
        problems: Vec<String>,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{} is not the JSON of a vector file", path.display()))]
    VectorJson {
        path: PathBuf,
        #[snafu(source)]
        error: serde_json::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{file}: {name}: {detail}"))]
    VectorShape {
        file: String,
        name: String,
        detail: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{file}: {name}: the vector does not decode or encode"))]
    VectorWire {
        file: String,
        name: String,
        source: WireError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the schemas do not describe a protobuf schema this checker reads"))]
    Schema {
        source: WireError,
        #[snafu(implicit)]
        location: Location,
    },
}

impl Error {
    /// A refusal of the command line, naming the usage.
    #[track_caller]
    pub fn usage(message: impl Into<String>) -> Self {
        UsageSnafu {
            message: message.into(),
        }
        .build()
    }
}

impl ErrorExt for Error {
    fn status_code(&self) -> StatusCode {
        match self {
            Error::Usage { .. } => StatusCode::Public(PublicCode::InvalidRequest.answer()),
            Error::VectorWire { source, .. } | Error::Schema { source, .. } => source.status_code(),
            _ => StatusCode::Public(PublicCode::Internal.answer()),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
