//! The Kubernetes operator (`agentrun-operator`): a cold-path intent adapter from Kubernetes
//! resources to the public API, with one tenant's bearer token. It never calls a node, never
//! joins placement, and Kubernetes holds no runtime state: a sandbox's truth is its node's.
//!
//! - [`crd`]: the `Sandbox` and `SandboxBatch` resources and their status.
//! - [`api`]: the public API behind a trait.
//! - [`reconcile`]: what one reconcile does: identity, immutability, pause, the finalizer.
//! - [`kubernetes`]: status and finalizer writes, and the controllers.
//! - [`manifests`]: the resource definitions as YAML.

#![forbid(unsafe_code)]

pub mod api;
pub mod config;
pub mod crd;
mod error;
pub mod kubernetes;
pub mod manifests;
pub mod reconcile;

pub use error::{OperatorError, Result};
