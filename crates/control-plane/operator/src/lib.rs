//! The Kubernetes operator (`agentrun-operator`): a cold-path intent adapter from Kubernetes
//! resources to the public API, with one tenant's bearer token. It never calls a node, never
//! joins placement, and Kubernetes holds no runtime state: a sandbox's truth is its node's.
//!
//! - [`crd`]: the `Sandbox` and `SandboxBatch` resources and their status.
//! - [`api`]: the public API behind a trait.
//! - [`connect`], [`secrets`]: how it is reached and whom to trust, with files that may change.
//! - [`reconcile`]: what one reconcile does: identity, creates, ends, pause, the finalizers.
//! - [`kubernetes`]: status, finalizer and event writes, and the controllers.
//! - [`manifests`]: the resource definitions as YAML.
//! - [`metrics`]: the metric families.

#![forbid(unsafe_code)]

pub mod api;
pub mod config;
pub mod connect;
pub mod crd;
mod error;
pub mod kubernetes;
pub mod manifests;
pub mod metrics;
pub mod reconcile;
pub mod secrets;

pub use error::{OperatorError, Result};
