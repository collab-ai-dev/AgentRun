//! The control store: the cluster state that cannot be rebuilt from anything else.
//!
//! One logic layer ([`logic`]) runs over both backends through one transaction interface
//! ([`backend::Tx`]): PostgreSQL in production, SQLite for development and drills. Each call is one
//! transaction ([`call`]), run on a blocking thread within the call bounds and run again inside the
//! call when it meets a concurrent one. The anchor's seven transitions are pure functions
//! ([`anchor`]). The store API ([`http`]) admits each caller to its role's routes.

#![forbid(unsafe_code)]

pub mod anchor;
pub mod backend;
pub mod call;
pub mod config;
mod connections;
pub mod error;
pub mod http;
pub mod logic;
pub mod maintenance;
pub mod metrics;
pub mod policy;
pub mod schema;
pub mod serve;
pub mod watch;

pub use call::{CallBounds, CallClass, Store};
pub use error::{Refusal, StoreError};
