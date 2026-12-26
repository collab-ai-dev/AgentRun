//! The desktop gateway (`agentrun-desktop-gateway`): it lets a browser reach a desktop guest's RDP
//! session over the data plane, and holds nothing a browser does not bring.
//!
//! - **The browser channel** ([`Gateway::router`]): the page's assets, loaded once before the
//!   gateway serves, and the WebSocket at `/connect`, admitted only from the configured browser
//!   origin and within the bounds of the sockets that negotiate.
//! - **The port capability** ([`PortCapability`]): the first frame, one RDCleanPath request of at
//!   most 16 KiB, names the desktop's RDP destination and carries the access: a sandbox, one of the
//!   allowed owner endpoints ([`Owners`]), a connect ticket, and the pin of the guest's listener.
//!   The owner verifies the ticket before it opens the guest port ([`SdkPortConnector`]); only then
//!   does the socket take a place among the sessions.
//! - **Pinned RDP TLS** ([`PinnedRdpTls`]): the gateway relays the X.224 request, requires
//!   network-level authentication, terminates the guest's TLS (1.2 or 1.3) pinned to the
//!   listener's certificate with handshake signatures verified, answers with the guest's chain,
//!   and relays bytes; CredSSP with the password runs in the browser.
//! - **Revocation**: a close or a fork deletes or replaces the guest's certificate, so a later
//!   connection with the old access fails the pin; the guest's end of a revoked transport ends the
//!   relay with a fixed close reason and no further byte.
//! - **Bounds** ([`Limits`]) of every wait and every buffer, and the phases of a stop
//!   ([`StopPhases`]).
//! - **Reload** ([`Reloader`]): the owner endpoints and the owners' CA change while sessions run.
//!
//! It never holds a tenant bearer, a node credential, a ticket seed, a store client, a desktop
//! password, or a decoded frame.

#![forbid(unsafe_code)]

mod admission;
mod assets;
mod capability;
mod config;
mod connector;
mod error;
pub mod metrics;
mod owners;
mod process;
mod refusal;
mod server;
mod session;
mod tls;
mod x224;

pub use agentrun_desktop_protocol::BrowserOrigin;
pub use assets::{Assets, MAX_ASSET_BYTES, MAX_ASSET_FILES};
pub use capability::{MAX_TICKET_BYTES, OwnerEndpoints, PortCapability};
pub use config::{
    DEFAULT_LISTEN, DEFAULT_MAX_CONNECTIONS, DEFAULT_METRICS_LISTEN, FileSettings, Limits,
    MAX_CONNECTIONS, Settings, StopPhases,
};
pub use connector::{OwnerRefusal, PortConnector, SdkPortConnector, owner_refusal};
pub use error::{Error, Result};
pub use owners::{OwnerSource, Owners};
pub use process::{Reloader, prepare, serve};
pub use refusal::Refusal;
pub use server::{Gateway, Peer, Phase};
pub use session::{GUEST_ADDRESS, RelayEnd};
pub use tls::{HandshakeBudget, PinnedRdpTls};
pub use x224::{
    ConnectionConfirm, ConnectionRequest, PROTOCOL_HYBRID, PROTOCOL_HYBRID_EX, PROTOCOL_SSL,
    X224Refusal, check_confirm, check_request,
};
