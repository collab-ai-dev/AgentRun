//! The Firecracker API: every request as data ([`ApiCall`]), its bodies ([`model`]), and the
//! client that sends them over the VMM's Unix socket ([`ApiClient`]).

mod call;
mod client;
pub mod model;

pub use call::ApiCall;
pub use client::{Answer, ApiClient, ApiConnection};
