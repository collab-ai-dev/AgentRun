//! The offline producers of templates and remote images.
//!
//! - `agentrun-oci-template` pulls an image from a registry into an OCI image layout
//!   ([`registry`]), resolves an image of a layout ([`layout`]) and builds it into a template's
//!   overlay root ([`template`]): its layers checked and applied, its loopback names written,
//!   its EROFS images and writable disk built, and a JSON report printed.
//! - `agentrun-remote-image` encodes an overlay root or a plain disk as remote images into a
//!   directory that is a complete-local origin, and states what a manifest binds ([`encode`]);
//!   it does the same with the whole disk of a Windows or macOS guest once its partition table
//!   is checked ([`disk`]), and takes in the qcow2 image such a disk is prepared from
//!   ([`qcow2`]);
//!   it uploads a template's objects to a durable origin and prints the registration body
//!   ([`publish`]); it uploads a tools release's images and guest kernels, each hashed against its
//!   attestation, and prints the release stage's body ([`tools`]).

#![forbid(unsafe_code)]

pub mod cli;
pub mod disk;
pub mod encode;
mod error;
pub mod layout;
pub mod oci;
pub mod publish;
pub mod qcow2;
pub mod registry;
pub mod template;
#[cfg(test)]
#[path = "testimage.test.rs"]
mod testimage;
pub mod tools;

pub use error::{Result, ToolError};
