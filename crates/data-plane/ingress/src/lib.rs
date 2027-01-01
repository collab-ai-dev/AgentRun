//! The public ingress (`agentrun-ingress`): the stateless proxy that lets a client reach a port of a
//! sandbox without knowing its node.
//!
//! It verifies the caller's ticket offline, finds the owner node from the sandbox ID, and forwards
//! the request to that node's owner ingress with signed forwarded metadata. It holds no tenant,
//! node or store credential and never changes any state: the owner node stays the authority for
//! whether it holds the sandbox. Its only calls to the control plane are two read-only routes.
//!
//! - [`PublicIngress`] runs the request flow ([`proxy`]): checks ([`checks`]), the two origins
//!   ([`IngressOrigin`], [`route`]), ticket checks, a place for each relay ([`Admission`]), the client's address
//!   ([`TrustedProxies`]), forwarded metadata, retries over at most three owner candidates, and
//!   upgrades bridged byte for byte.
//! - [`OwnerLookup`] finds owners: the route cache, the node table ([`NodeTable`],
//!   [`NodeTableFile`]), remembered refusals, the nodes that lately did not answer
//!   ([`PeerHealth`]) and one API question per sandbox and candidate set at a time
//!   ([`ControlPlane`], [`ApiClient`]).
//! - [`ClientBounds`] bound the client connections, all of them and those of one address that showed
//!   no ticket; [`descriptors_needed`] is what they ask of the process's file limit.
//! - [`Drain`] stops a replica: admission closes, relays finish for the drain time, what is left
//!   ends.

#![forbid(unsafe_code)]

pub mod admission;
mod api;
mod body;
mod cache;
pub mod checks;
mod config;
mod connection;
mod crowd;
mod descriptors;
mod drain;
mod error;
mod headers;
mod metrics;
mod node_table;
mod owner_client;
mod owners;
mod peers;
pub mod proxy;
mod refresh;
mod reload;
mod request_log;
pub mod route;
mod sdk;
mod server;
mod streams;

pub use admission::{Admission, AdmissionBound, AdmissionBounds, RelayPermit};
pub use agentrun_http_server::{TrustedProxies, X_FORWARDED_FOR};
pub use api::{AnswerClass, ApiClient, MAX_API_ANSWER_BYTES};
pub use body::{BodySlot, ClientBody, KEPT_BYTES, LentBody, client_body};
pub use cache::{Cache, SHARDS};
pub use config::{ControlPlaneConfig, IngressConfig, TicketKeyConfig, TlsConfig};
pub use connection::{ClientConnection, ConnectionBounds};
pub use crowd::ClientBounds;
pub use descriptors::{
    check_descriptors, count_descriptors, descriptors_needed, raise_descriptors,
};
pub use drain::{Drain, DrainGuard, END_WAIT, Phase, StopBounds, Stopped};
pub use error::{ApiError, IngressError, RequestError};
pub use metrics::{
    AnswerCode, ApiOutcome, CutSide, EVENTS, ForwardOutcome, IngressEvent, IngressMetrics,
    LookupSource, METRICS, REQUESTS, RequestPhase, SdkOutcome, TicketCheck, register_metrics,
};
pub use node_table::{NodeTable, NodeTableFile, normalize_origin};
pub use owner_client::{IDLE_PER_OWNER, IDLE_TIMEOUT, OwnerClients, POOLS, Sent};
pub use owners::{
    ABSENT_MEMORY, ARCHIVED_MEMORY, Attempts, Candidate, ControlPlane, GONE_MEMORY, LONGEST_MEMORY,
    LookupSettings, MAX_CANDIDATES, OwnerLookup, Refusal, TableAnswer,
};
pub use peers::{PeerHealth, PeerMark, SILENT_MEMORY, UNREACHABLE_MEMORY};
pub use proxy::{CAPABILITY_HEADER, IngressSettings, ProxyBody, PublicIngress};
pub use reload::{Live, Reloader};
pub use route::{Domains, IngressOrigin, Route};
pub use server::{
    BACKLOG, CLIENT_KEEPALIVE_IDLE, CLIENT_KEEPALIVE_INTERVAL, CLIENT_KEEPALIVE_PROBES,
    HEAD_TIMEOUT, MAX_HEADERS, READ_BUFFER_BYTES, listen, serve,
};
