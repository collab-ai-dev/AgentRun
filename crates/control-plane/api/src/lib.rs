//! The API server (`agentrun-api-server`): one binary serves every route of a cell's API on one
//! listener, and every replica is the same as every other.
//!
//! - The configuration file and the rules that refuse a start or a reload live in [`config`].
//! - Who a token proves the caller is lives in [`keyring`]; the tenant policy snapshot each tenant
//!   request is authorized against in [`policy`]; both together, swapped by a reload, in [`auth`].
//! - `TenantRate`, each tenant's request budgets in this replica's memory, is [`rate`].
//! - The peers (the control store and the nodes' control routes) are reached through
//!   [`transport`], [`store`] and [`nodes`].
//! - `OwnerResolution` (local view, directory, tag node, anchor) is [`owner`].
//! - `CreateBoundary`, the synchronous create, is [`create`] over the placement step of
//!   [`placement`] and the approximate quota of [`quota`].
//! - `TicketIssue` is [`tickets`].
//! - Every native operation, shared by the native routes and the E2B facade, is in [`service`],
//!   with the pause in [`pause`]; the store-backed tenant resources in [`resources`].
//! - The routers are [`routes`], each behind the gate of its callers, and [`body`] reads what a
//!   request sends once its gate has let it in; the facade's backend is [`facade`].
//! - `ApiServer` (boot, readiness and `Reload`) is [`server`] and its background tasks [`tasks`];
//!   the file it starts from while the store is away is [`boot`], and what it owes the store of its
//!   configuration [`push`].

#![forbid(unsafe_code)]

pub mod addresses;
pub mod answer;
pub mod audit;
pub mod auth;
pub mod body;
pub mod boot;
pub mod builds;
pub mod catalog;
pub mod census;
pub mod clock;
pub mod config;
pub mod convert;
pub mod create;
pub mod data_disk;
pub mod derived;
pub mod discovery;
mod error;
pub mod events;
pub mod facade;
pub mod facts;
pub mod fence;
mod guests;
mod handoff;
pub mod keyring;
pub mod kill;
pub mod list;
pub mod listen;
pub mod metrics;
pub mod migration;
pub mod nodes;
mod obsolete;
pub mod owner;
pub mod pause;
pub mod placement;
pub mod policy;
pub mod policy_catalog;
pub mod profiles;
pub mod proofs;
pub mod push;
pub mod quota;
pub mod rate;
pub mod registry;
pub mod releases;
pub mod replicas;
pub mod requests;
pub mod resources;
pub(crate) mod restores;
mod resume;
pub mod routes;
pub mod sdk_calls;
pub mod server;
pub mod service;
pub mod slots;
mod sources;
pub mod store;
pub mod targets;
pub mod tasks;
pub mod template_catalog;
pub mod tickets;
pub mod times;
pub mod toolkits;
pub mod tools;
pub mod transport;

#[cfg(test)]
mod testkit;

pub use error::{ApiError, Peer, Result, generic_message, native, peer_status};
