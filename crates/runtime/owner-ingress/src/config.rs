//! The network process's settings, from the node file's network section, and its keys.

use std::path::Path;
use std::time::Duration;

use agentrun_node_config::{IngressSettings, NetSection};
use agentrun_ticket::{ForwardingKeys, IssuerKey, KeySet};
use snafu::ResultExt;

use crate::error::{KeyFileSnafu, Result, TicketKeysSnafu};
use crate::wake::WAKE_TIMEOUT;

/// How long the predecessor of a hot upgrade drains, unless the node file says otherwise.
pub const DEFAULT_STOP_DRAIN: Duration = Duration::from_secs(10);

/// The connections a node serves beside those that carry a session.
const SPARE_CONNECTIONS: u32 = 1_024;

/// What the network process's checks and relays are bounded by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IngressConfig {
    /// Sessions of the node.
    pub max_node_connections: u32,
    /// Connections beyond the sessions: those that carry none at the moment.
    pub spare_connections: u32,
    /// Sessions of one sandbox.
    pub max_sandbox_connections: u32,
    /// The handshake bound; it also bounds a wait for a route on its way to running and a
    /// guest's dial.
    pub handshake_timeout: Duration,
    /// The bound of a guest's response head, from the end of the request's body.
    pub response_header_timeout: Duration,
    /// A port stream's bound with no byte either way, and the bound between two frames of a
    /// request's body.
    pub stream_idle_timeout: Duration,
    /// The longest silence that the caller of a port stream may ask for.
    pub port_stream_idle_max: Duration,
    /// How long a silent agent stream peer is trusted.
    pub agent_silence: Duration,
    /// How far forwarded metadata's time may be from this node's clock.
    pub forwarded_max_age_secs: u32,
    /// The clock skew a ticket is allowed past its expiry.
    pub clock_skew_secs: u32,
    /// How long a draining predecessor keeps its sessions (`node.stop_drain_secs`).
    pub stop_drain: Duration,
    /// How long a request waits for a wake's answer.
    pub wake_timeout: Duration,
}

impl IngressConfig {
    /// The settings of `[network.ingress]`, with the node's drain and ticket skew.
    pub fn from_settings(
        settings: &IngressSettings,
        stop_drain_secs: u64,
        clock_skew_secs: u64,
    ) -> Self {
        IngressConfig {
            max_node_connections: settings.max_node_connections,
            spare_connections: SPARE_CONNECTIONS,
            max_sandbox_connections: settings.max_sandbox_connections,
            handshake_timeout: Duration::from_millis(settings.handshake_timeout_ms),
            response_header_timeout: Duration::from_millis(settings.response_header_timeout_ms),
            stream_idle_timeout: Duration::from_secs(settings.stream_idle_timeout_secs),
            port_stream_idle_max: Duration::from_secs(settings.port_stream_idle_max_secs),
            agent_silence: Duration::from_secs(settings.agent_silence_secs),
            forwarded_max_age_secs: u32::try_from(settings.forwarded_metadata_max_age_secs)
                .unwrap_or(u32::MAX),
            clock_skew_secs: u32::try_from(clock_skew_secs).unwrap_or(u32::MAX),
            stop_drain: Duration::from_secs(stop_drain_secs),
            wake_timeout: WAKE_TIMEOUT,
        }
    }

    /// The longest a request without a body waits for its answer's head: the wait for a route on
    /// its way, the wake, the wait for the route after it, the guest's dial, its forwarder's
    /// answer, and the guest's own head. The public ingress waits longer than this, or it would
    /// answer for a guest that still works.
    pub fn longest_head_wait(&self) -> Duration {
        self.handshake_timeout * 4 + self.wake_timeout + self.response_header_timeout
    }

    /// The settings of the network process's view of the node file.
    pub fn from_section(section: &NetSection<'_>) -> Self {
        IngressConfig::from_settings(
            &section.network.ingress,
            section.stop_drain_secs,
            section.ticket_clock_skew_secs,
        )
    }
}

impl Default for IngressConfig {
    fn default() -> Self {
        IngressConfig::from_settings(
            &IngressSettings::default(),
            DEFAULT_STOP_DRAIN.as_secs(),
            u64::from(agentrun_ticket::DEFAULT_CLOCK_SKEW_SECS),
        )
    }
}

/// Reads the ticket keys the section names: each a file of a public key. The network process
/// never reads a seed.
pub fn load_ticket_keys(section: &NetSection<'_>) -> Result<KeySet> {
    let keys = section
        .ticket_keys
        .iter()
        .map(|key| {
            let text = std::fs::read_to_string(&key.public_key_file).context(KeyFileSnafu {
                path: key.public_key_file.clone(),
            })?;
            IssuerKey::from_file_text(&key.kid, &text).context(TicketKeysSnafu)
        })
        .collect::<Result<Vec<_>>>()?;
    KeySet::new(keys).context(TicketKeysSnafu)
}

/// Reads the forwarded metadata keys: a secret file of one or two lines, the newer key first, each
/// 32 bytes as unpadded base64url.
pub fn load_forwarding_keys(path: &Path) -> Result<ForwardingKeys> {
    let bytes = agentrun_tls::read_secret_file(path).map_err(|error| {
        crate::error::IngressError::KeyFile {
            path: path.to_path_buf(),
            error: std::io::Error::other(error.to_string()),
            location: snafu::location!(),
        }
    })?;
    let text = String::from_utf8_lossy(&bytes);
    ForwardingKeys::from_key_text(&text).context(TicketKeysSnafu)
}
