//! The browser client of the desktop gateway, compiled for `wasm32-unknown-unknown`: the
//! protocol core of the gateway's page, with no I/O, clock or storage of its own.
//!
//! - **Launch** ([`BrowserClient::launch`]): the page's URL fragment carries the launch data
//!   (unpadded base64url of a `BrowserDesktop`); the client checks it and its ticket's expiry and
//!   tells the page to erase the fragment before any socket opens. Credentials stay in this
//!   value's memory: no cookie, no storage.
//! - **The first frame** ([`BrowserClient::socket_opened`]): one RDCleanPath request with the
//!   gateway's access (the connect ticket, the owner endpoint, the certificate pin) and the RDP
//!   client's X.224 connection request, to the WebSocket on the page's own origin
//!   ([`agentrun_desktop_protocol::BrowserOrigin::socket_url`]).
//! - **The answer** ([`BrowserClient::socket_message`]): the gateway's response is accepted only
//!   when the guest's certificate is the pinned one; only then are the credentials lent to the
//!   RDP client for CredSSP. A refusal says why; a close says whether a reconnect may reach the
//!   retained session.
//!
//! The pinned RDP client decodes frames and sends input; this crate never sees a pixel.

#![forbid(unsafe_code)]

mod client;
mod error;

pub use client::{Action, BrowserClient, Closure, Credentials, Event, Negotiated, Phase, Refusal};
pub use error::{Error, Result};
