//! Protobuf code generation behind `npm run codegen`, and the vector copy check.
//!
//! - [`output::write`] generates every wire crate's code from the canonical schemas with the
//!   vendored `protoc` and writes it into the crate's checked-in directory with its manifest;
//!   [`output::check`] regenerates into a temporary directory and compares byte for byte.
//! - [`vectors::VectorCopy`] checks the vector copy against its manifest.
//! - [`protobuf_vectors`] checks every protobuf vector with a decoder driven by the compiled
//!   schemas alone ([`wire_json`]).

#![forbid(unsafe_code)]

use std::path::PathBuf;

pub mod error;
pub mod generate;
pub mod manifest;
pub mod output;
pub mod protobuf_vectors;
pub mod vectors;
pub mod wire_json;

pub use error::{Error, Result};

/// The root of the repository this generator was built from.
pub fn default_root() -> PathBuf {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..");
    root.canonicalize().unwrap_or(root)
}
