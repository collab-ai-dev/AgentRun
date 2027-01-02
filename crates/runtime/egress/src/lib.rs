//! An egress worker: the process that carries the intercepted TCP and UDP and the pings of a
//! bounded group of VM executions under each admission's policy.
//!
//! - Judgment ([`Judge`], [`read_denials`], [`Policy`]): node-wide address denials before any
//!   protocol byte, then the admission's policy by what a flow proves: a DNS query name and its
//!   answers, an HTTP `Host`, a TLS server name, or the original destination alone.
//! - Recognition ([`recognize`]), the ClientHello ([`tls`]), HTTP/1 checks ([`http1`]) and DNS
//!   messages ([`dns`]): pure, bounded parsers.
//! - The resolver of claimed names and its cache ([`Resolver`], [`ResolverCache`]); a
//!   network's DNS servers and their order ([`servers`]).
//! - The audit ([`AuditLog`], [`AuditRecord`]) and the denial log's bound ([`DenialLog`]).
//! - Admissions, their forwards, their places among the worker's ([`WorkerPlaces`]) and usage
//!   ([`Admission`]); the worker's side of the network channel ([`Worker`], [`channel`]).
//! - The source ports of its UDP sessions ([`ports`]), and its guests' pings ([`echo`],
//!   [`icmp`]).
//! - The export server's names and tables ([`export`]), ONC RPC ([`rpc`]), its programs
//!   ([`nfs`]), the user-space EROFS reader of its images ([`erofs`]) and the reads inside them
//!   ([`images`]).
//! - The kernel side ([`sys`]): Linux only, a typed refusal elsewhere.

#![deny(unsafe_code)]

mod admission;
pub mod advert;
mod audit;
mod cache;
pub mod channel;
pub mod dns;
pub mod echo;
pub mod erofs;
mod error;
pub mod export;
pub mod exports;
pub mod flow;
pub mod http1;
mod hub;
pub mod icmp;
pub mod images;
mod inspected;
mod judge;
pub mod live;
mod metrics;
pub mod nfs;
pub mod part;
mod places;
mod policies;
pub mod ports;
mod recognize;
mod relay;
mod roster;
pub mod rpc;
mod serve;
pub mod servers;
mod settings;
pub mod sys;
pub mod tls;
pub mod udp;
mod worker;

pub use admission::{
    Admission, AdmissionKey, AdmitRefusal, Baseline, Binding, Budget, Counters, ExecutionKey,
    Forward, MAX_FORWARDS, QUERIES_PER_SANDBOX, Servers,
};
pub use audit::{
    AuditDecision, AuditEvent, AuditLog, AuditProtocol, AuditRecord, AuditSubject, DENIAL_BURST,
    DENIAL_REFILL, DENIAL_TOKEN, DenialLog, RECORDS_PER_WRITE, audit_path,
};
pub use cache::{
    CACHE_BYTES, CACHE_ENTRIES, CACHE_SHARDS, CacheKey, DnsTransport, MAX_TTL, ResolveFailure,
    Resolver, ResolverCache, SHARD_FLIGHTS,
};
pub use error::{EgressError, Result};
pub use judge::{Denial, Judge, Policy, content_of, read_denials, socket_of};
pub use metrics::{EgressMetrics, METRICS, Procedure};
pub use places::{Counted, FlowRefusal, Place, SandboxPlaces, WorkerPlaces};
pub use policies::DOCUMENTS_IN_WAIT;
pub use recognize::{RECOGNITION_BOUND, Recognition, recognize};
pub use relay::{Broken, Moved};
pub use roster::{Roster, RosterEntry, RosterWorker, Serving};
pub use serve::{HubBinder, MarkedDns, check_jail};
pub use settings::{WorkerSettings, version_digest};
pub use worker::{Binder, Binds, Bound, Worker, WorkerIdentity};

#[cfg(test)]
#[path = "fuzz.test.rs"]
mod fuzz;
#[cfg(test)]
#[path = "support.test.rs"]
mod support;
