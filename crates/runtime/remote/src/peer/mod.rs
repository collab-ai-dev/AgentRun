//! The peer endpoint: one per node, in the remote process. It dials the providers the node
//! reads from and, where the node serves its peers, listens on TCP. Each connection is HTTP/2
//! on TLS 1.3, each end proving an Ed25519 key as an RFC 7250 raw public key.

pub mod admission;
pub mod authorize;
pub mod client;
pub mod identity;
pub mod import;
mod objects;
pub mod provider;
pub mod server;
pub mod wire;

pub use admission::{AdmissionLimits, Admitted, ProviderAdmission, ServePlace};
pub use authorize::{Authorization, Member, MemberView, Verdict};
pub use client::{ClientSettings, PeerClient, PeerFailure, PeerSet, PeerSource, ReadContext};
pub use identity::RangeIdentity;
pub use import::{PeerImports, peer_of};
pub use provider::{HeldBytes, LocalHeld, OPEN_FOR};
pub use server::{PeerServer, ProviderSettings};
