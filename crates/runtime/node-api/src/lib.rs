//! Every interface the control process serves, as transports over the engine.
//!
//! - [`NodeApi`] composes them over one [`agentrun_node::Engine`]: the control listener's router
//!   ([`NodeApi::control_router`]) and the fact listener's gRPC router ([`NodeApi::fact_router`]).
//!   Every engine call runs in its lane ([`agentrun_node::Lanes`]): a request waits for a place
//!   on the async side and runs on a blocking thread.
//! - [`ControlVerbs`]: the node control routes (`/internal/v1/...`) with the cell's control
//!   token. Every journaled mutation names its operation and digest; a replay under the same
//!   digest answers the recorded outcome with `Idempotency-Replayed: true`.
//! - [`OperatorRoutes`]: the node admin routes (`/v1/drain`, `/v1/info`, `/v1/templates/...`)
//!   with the admin token, and the health routes (`/livez`, `/readyz`) with none.
//! - [`PublicRoutes`]: the public API's shape on a standalone node, with tenant bearers; what a
//!   standalone node cannot do answers `unsupported_combination`. Tickets are signed by the
//!   standalone signer.
//! - [`FactStreamServer`]: `NodeFacts.Subscribe`, the inventory, state reports, the roster
//!   ([`RosterFeed`]) as deltas and resets, and beats.
//! - [`PlacementServer`]: `NodePlacement`: the placement channel (hello, wait tickets, ready
//!   offers, settled creates, the node's facts) and the unary create calls.
//! - [`cell`]: the bodies of the node-to-cell calls of an archive, from what the node holds.
//! - [`publish`]: the node's template publications from running sandboxes, each on a thread of its
//!   own, answered from memory while they run and from the journal once they ended.
//!
//! Every error answers the node's wire answer of its closed code ([`node_answer`]): the
//! internal error body with its status and `Retry-After`. Every route but health answers `503`
//! until the engine's inventory ended. Handlers take generated models only: a body enters
//! through the generated boundary validation.

#![forbid(unsafe_code)]

mod admin;
mod answer;
mod auth;
mod boundary;
pub mod cell;
mod control;
mod disk_versions;
mod distribution;
mod error;
mod facts;
pub mod metrics;
pub mod mobility;
pub mod objects;
mod placement;
mod prepare;
mod profiles;
mod public;
pub mod publish;
mod reads;
mod record;
mod resolve;
mod server;
mod settings;
mod sources;
mod start;
pub mod startups;
mod take;
mod targets;
pub mod toolkits;
mod tools_push;

pub use admin::OperatorRoutes;
pub use answer::{IDEMPOTENCY_REPLAYED, WireAnswer, node_answer, public_answer};
pub use auth::Credentials;
pub use control::ControlVerbs;
pub use error::{NodeApiError, Result};
pub use facts::{
    FactStreamServer, FeedState, FeedStream, Holding, Holdings, NetworkReach,
    ProviderInventorySource, RosterFeed, StateFeed, TemplateHoldings,
};
pub use placement::PlacementServer;
pub use public::PublicRoutes;
pub use resolve::{ArtifactResolver, PublishedResolver};
pub use server::{NodeApi, WeakNodeApi};
pub use settings::{HostFacts, NodeApiSettings, PeerEndpointSource, PeerKey, PlacementBounds};
pub use start::{PolicyMiss, PolicyRead, PolicySync};
