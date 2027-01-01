//! The HTTP/1.1 server of the listeners that are not a process's main one: a page's files, health
//! and metrics.
//!
//! | A connection | Bound |
//! |---|---|
//! | at all | [`ServeBounds::connections`]: the next one waits in the kernel's backlog |
//! | that began the head of a request | [`ServeBounds::head`] for the whole head, of [`ServeBounds::head_bytes`] at most |
//! | with no request open | [`ServeBounds::idle`] since the last byte |
//! | with one open | [`ServeBounds::stuck`] without a byte either way |
//!
//! A stop has two steps ([`Stop`]): the first accepts nothing more and lets what is open end, the
//! second cuts the rest. An upgraded connection leaves the server at its upgrade: whoever took it
//! bounds and ends it.
//!
//! An answer that was given before the request's body was read reaches a client that is still sending:
//! [`LingerIo`] ends the connection so, here and on the listeners of the other processes.
//!
//! [`TrustedProxies`] tells the client's address behind the proxies in front. [`check_framing`] and
//! [`check_segments`] refuse a request that two servers in a row could read differently.

#![forbid(unsafe_code)]

mod activity;
mod client;
mod head;
mod linger;
mod metrics;
mod server;

pub use client::{TrustedProxies, X_FORWARDED_FOR};
pub use head::{check_framing, check_segments};
pub use linger::{LINGER, LINGER_QUIET, LingerIo, Unread, UnreadBody};
pub use metrics::{Cut, METRICS, ServerMetrics};
pub use server::{ServeBounds, Stop, serve};
