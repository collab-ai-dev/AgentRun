//! The collector (`agentrun-collector`): the only process that deletes from a durable origin.
//!
//! It never reads an object body and keeps no state of its own: its state is its origin's tenure,
//! its condemnations and the copy rows in the control store, which it reaches only through the
//! store API's models ([`ControlStore`]); the nodes it asks to hold a condemnation are reached
//! through their control API ([`NodeFleet`]).
//!
//! - [`Collector`] runs one round at a time ([`Collector::round`]): tenure, condemn, deliver,
//!   decide, delete (in `enforce`), tell. A delete names one physical copy, behind a fresh read of
//!   the tenure before each batch, and takes only the copies the condemnation's listing took, so a
//!   republication's new copy is never reached ([`OriginListing`]).
//! - The mode ([`Mode`]) is the operator's: `dry_run` records a ledger, `observe` runs the protocol
//!   without deleting, `enforce` deletes. A switch to a lower mode gives up an unfinished
//!   condemnation of a higher one without deleting.
//! - [`CollectorConfig`] is the configuration file; [`HttpStore`] and [`HttpNodes`] are the HTTP
//!   seams, and a node is called with its own control token of [`NodeTokens`]; [`METRICS`] the
//!   collector's families.

#![forbid(unsafe_code)]

mod config;
mod copies;
mod error;
mod http;
mod keyring;
mod metrics;
mod nodes;
mod round;
mod store;
mod tenure;

/// The collection mode: the store API's condemnation mode.
pub use agentrun_internal_api::models::CondemnationMode as Mode;
pub use config::{
    CollectionSettings, CollectorConfig, DEFAULT_STORE_URL, LEASE_TTL_SECS_RANGE,
    MAX_CANDIDATES_LIMIT, MetricsSettings, TlsSettings,
};
pub use copies::{ListedCopy, OriginListing, object_key};
pub use error::{CallError, CollectorError};
pub use http::{HttpCaller, MAX_ANSWER_BYTES};
pub use keyring::{NodeTokens, TOKEN_MAX_BYTES, TOKEN_MIN_BYTES};
pub use metrics::{CollectorMetrics, METRICS, RoundLabel, mode_value};
pub use nodes::{HttpNodes, NodeFleet};
pub use round::{Collector, RoundOutcome, RoundReport};
pub use store::{AdmittedNode, ControlStore, HttpStore, REACH_BATCH, TENURE_PREFIX, tenure_name};
pub use tenure::{
    Claimed, Clock, HeldTenure, LEASE_SKEW_MAX, Lost, StoreTenure, SystemClock, TenureKeeper,
    from_unix_ms, judge, unix_ms,
};
