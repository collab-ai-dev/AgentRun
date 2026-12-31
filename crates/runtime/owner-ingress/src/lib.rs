//! The network process: owner ingress, the final authority on whether this node holds a sandbox.
//!
//! - [`RouteTable`]: the projection of every sandbox row the control process sends, in 64
//!   shards; a request that meets a route on its way to running waits for the next.
//! - [`Ingress`]: the order of checks, from the ticket ([`agentrun_ticket::OfflineVerifier`]) to
//!   the relay, with sessions bounded per node and per sandbox and bound to the run they reach.
//! - [`Wakes`]: a request for a paused sandbox asks the control process to resume it.
//! - [`ChannelServer`]: the network channel's server side.
//! - [`server::serve`]: the data-plane listener, HTTP/1.1 and HTTP/2 with extended CONNECT.
//! - [`upgrade`]: the hot upgrade, the one module that starts a process.
//!
//! The process holds no durable state and reads no store.

#![deny(unsafe_code)]

mod body;
mod channel;
mod clock;
mod config;
mod control;
pub mod desktop;
mod dialing;
mod error;
mod exchange;
mod forward;
pub mod guest;
pub mod headers;
mod metrics;
pub mod process;
mod program;
mod refusal;
pub mod relay;
pub mod request;
mod route;
pub mod sdk;
mod sdk_calls;
pub mod server;
mod service;
mod session;
#[cfg(test)]
#[path = "support.test.rs"]
mod support;
mod table;
mod unit;
pub mod upgrade;
mod wake;

pub use body::{Body, BodyError};
pub use channel::{BEAT_INTERVAL, ChannelServer};
pub use config::{DEFAULT_STOP_DRAIN, IngressConfig, load_forwarding_keys, load_ticket_keys};
pub use control::{ControlLink, OUTBOUND_QUEUE};
pub use error::{IngressError, Result};
pub use metrics::{
    EVENTS, IngressMetrics, METRICS, NetEvent, REQUESTS, register as register_metrics,
};
pub use refusal::{Answer, Refusal, RefusalReason};
pub use route::{
    DataPlane, DesktopSystem, Lifecycle, Meets, ResumeMode, Route, RouteRefusal, SdkRoute,
};
pub use service::{Ingress, OpenedForwarded, Stops};
pub use session::{LimitHit, SessionLimits, SessionPermit};
pub use table::{ROUTE_SHARDS, RouteTable};
pub use unit::{Unit, bind_once_closed};
pub use wake::{WAKE_TIMEOUT, WakeOutcome, Wakes};
