//! The public ingress's configuration file (`ingress.toml`): the listener and the scheme it seals,
//! the trusted proxies, the ticket keys, the forwarding key file, the bounds, the SDK domain, the
//! control plane it reads the owners from, where those owners may be, and the transport identity
//! for `https` peers. Every
//! unknown key, value out of range and incompatible combination is refused at start; a check
//! reads no secret.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use agentrun_relay::HeadBounds;
use agentrun_telemetry::ExportSection;
use agentrun_ticket::{ForwardedScheme, IssuerKey, KeySet};
use agentrun_tls::{AddressRule, IdentityFiles};
use ipnet::IpNet;
use serde::Deserialize;
use snafu::ResultExt;

use crate::admission::AdmissionBounds;
use crate::connection::ConnectionBounds;
use crate::crowd::ClientBounds;
use crate::drain::StopBounds;
use crate::error::{IngressError, InvalidConfigSnafu, KeySnafu, ParseConfigSnafu, ReadConfigSnafu};
use crate::route::Domains;
use crate::server::HEAD_TIMEOUT;

/// The configuration file.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IngressConfig {
    /// The public listener (HTTP/1.1).
    pub listen: SocketAddr,
    /// The scheme the clients use, sealed into the forwarded metadata.
    #[serde(default = "default_scheme")]
    pub public_scheme: String,
    /// Peers whose `X-Forwarded-For` is trusted.
    #[serde(default)]
    pub trusted_proxy_cidrs: Vec<String>,
    /// The public half of every ticket key; at least one.
    pub ticket_keys: Vec<TicketKeyConfig>,
    /// The forwarding key shared with every owner: a secret file.
    pub metadata_key_file: PathBuf,
    /// Relays (requests to owners and bridged upgrades) at once.
    #[serde(default = "default_max_connections")]
    pub max_connections: usize,
    /// The relays of one tenant, in percent of `max_connections`, once `tenant_share_from_percent`
    /// of them are open. 100 for a cell of one tenant.
    #[serde(default = "default_tenant_share_percent")]
    pub tenant_share_percent: usize,
    /// The relays, in percent of `max_connections`, below which no tenant has a bound.
    #[serde(default = "default_tenant_share_from_percent")]
    pub tenant_share_from_percent: usize,
    /// The relays of one sandbox. Without it 1,024, or a quarter of `max_connections` where that is
    /// less, and at least 64.
    #[serde(default)]
    pub max_connections_per_sandbox: Option<usize>,
    /// Client connections at once, idle ones included; the next ones wait to be accepted.
    #[serde(default = "default_max_client_connections")]
    pub max_client_connections: usize,
    /// The connections of one client address (an IPv6 network of 64 bits) that carried no request
    /// with a valid ticket; 0 for no bound. A proxy that hides its clients' addresses belongs in
    /// `trusted_proxy_cidrs`, or all its clients share this bound.
    #[serde(default = "default_max_client_connections_per_address")]
    pub max_client_connections_per_address: usize,
    /// The wait for a connection to an owner, its TLS handshake included: past it nothing was
    /// sent, and the next candidate is tried.
    #[serde(default = "default_owner_connect_timeout_ms")]
    pub owner_connect_timeout_ms: u64,
    /// The longest time between two frames of a request's body that has not ended.
    #[serde(default = "default_request_idle_timeout_ms")]
    pub request_idle_timeout_ms: u64,
    /// The longest time from the end of a request's body to the owner's response head. It is above
    /// the sum of the owner's own waits, so that the owner's answer reaches the client.
    #[serde(default = "default_response_header_timeout_ms")]
    pub response_header_timeout_ms: u64,
    /// How long a client's connection stays open between two requests. A balancer or proxy in
    /// front keeps its idle connections for less, or it uses one that was just closed.
    #[serde(default = "default_client_idle_timeout_secs")]
    pub client_idle_timeout_secs: u64,
    /// How long an answer or a tunnel stays open without a byte either way; 0 waits for ever. It
    /// is above the owner's own bound for a silent stream, which then ends it first.
    #[serde(default = "default_relay_idle_timeout_secs")]
    pub relay_idle_timeout_secs: u64,
    /// How long a stopping replica serves on while it answers that it is not ready, so that the
    /// balancer sends new connections elsewhere before they are refused.
    #[serde(default = "default_lame_duck_secs")]
    pub lame_duck_secs: u64,
    /// How long a stop lets relays finish.
    #[serde(default = "default_drain_secs")]
    pub drain_secs: u64,
    /// How far past `exp` a ticket is still taken.
    #[serde(default = "default_clock_skew_secs")]
    pub clock_skew_secs: u32,
    /// The domain of the SDK origin, `<port>-<sandbox_id>.<sdk_domain>`; none serves no SDK origin.
    #[serde(default)]
    pub sdk_domain: Option<String>,
    /// The domain of the browser origin, `<port>-<sandbox_id>.<browser_domain>`, which gives each
    /// port of each sandbox a browser origin of its own. A browser that opens a path URL is sent
    /// there. None serves no such origin, and the pages of all sandboxes share one.
    #[serde(default)]
    pub browser_domain: Option<String>,
    /// The control plane the owners are read from.
    pub control_plane: ControlPlaneConfig,
    /// What is asked of the addresses that the owners stated to the control plane.
    #[serde(default)]
    pub node_addresses: NodeAddressConfig,
    /// The transport identity for `https` API servers and TLS owners.
    #[serde(default)]
    pub tls: Option<TlsConfig>,
    /// The files the metrics are written to: once at exit, and every interval.
    #[serde(default)]
    pub metrics: ExportSection,
}

/// One ticket key.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TicketKeyConfig {
    /// The key ID.
    pub kid: String,
    /// The Ed25519 public key, 32 bytes as unpadded base64url.
    pub public_key: String,
}

/// `[control_plane]`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ControlPlaneConfig {
    /// API server origins (`http://` or `https://`); at least one.
    pub endpoints: Vec<String>,
    /// The data plane role's token: a secret file.
    pub service_token_file: PathBuf,
    /// Where the last node table is kept: a replica that starts while no API server answers routes
    /// by it.
    pub node_table_file: PathBuf,
    /// The node table's refresh period.
    #[serde(default = "default_node_table_refresh_secs")]
    pub node_table_refresh_secs: u64,
    /// The shortest wait between two refreshes for an unknown tag.
    #[serde(default = "default_unknown_tag_refresh_ms")]
    pub unknown_tag_refresh_ms: u64,
    /// Owners the route cache keeps at most.
    #[serde(default = "default_route_cache_entries")]
    pub route_cache_entries: usize,
    /// The bound of a control-plane read, however many API servers it asks.
    #[serde(default = "default_lookup_timeout_ms")]
    pub lookup_timeout_ms: u64,
}

/// `[node_addresses]`: where the owners may be. Each stated its address itself, and the requests of
/// tenants with their tickets go there.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct NodeAddressConfig {
    /// Whether an `http://` address off this host is refused. Absent, it is where every API server
    /// is reached over TLS.
    pub require_tls: Option<bool>,
    /// The networks the nodes are in; without any, every address but loopback, link-local,
    /// multicast and unspecified ones.
    pub allowed_cidrs: Vec<String>,
}

/// `[tls]`: the files of the process's transport identity.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TlsConfig {
    /// The certificate chain, PEM, leaf first.
    pub certificate: PathBuf,
    /// The private key, PEM: a secret file.
    pub key: PathBuf,
    /// The CA the peers' certificates chain to, PEM.
    pub ca: PathBuf,
}

impl TlsConfig {
    /// The identity's files.
    pub fn files(&self) -> IdentityFiles {
        IdentityFiles {
            certificate: self.certificate.clone(),
            key: self.key.clone(),
            ca: self.ca.clone(),
        }
    }
}

fn default_scheme() -> String {
    "https".to_owned()
}
/// The API servers one replica asks.
const MAX_ENDPOINTS: usize = 16;

fn default_max_connections() -> usize {
    16_384
}
fn default_owner_connect_timeout_ms() -> u64 {
    // Inside one data centre a connection opens within 5 ms; the time left over is the next
    // candidate's.
    300
}
fn default_request_idle_timeout_ms() -> u64 {
    620_000
}
fn default_response_header_timeout_ms() -> u64 {
    120_000
}
fn default_client_idle_timeout_secs() -> u64 {
    // Most balancers keep a connection to a backend for 60 s.
    75
}
fn default_relay_idle_timeout_secs() -> u64 {
    620
}
fn default_tenant_share_percent() -> usize {
    25
}
fn default_tenant_share_from_percent() -> usize {
    50
}
fn default_max_client_connections() -> usize {
    32_768
}
fn default_max_client_connections_per_address() -> usize {
    256
}
fn default_lame_duck_secs() -> u64 {
    5
}
fn default_drain_secs() -> u64 {
    10
}
fn default_clock_skew_secs() -> u32 {
    agentrun_ticket::DEFAULT_CLOCK_SKEW_SECS
}
fn default_node_table_refresh_secs() -> u64 {
    // A new node does not wait for it: its tag is unknown and asks for a refresh.
    30
}
fn default_unknown_tag_refresh_ms() -> u64 {
    1_000
}
fn default_route_cache_entries() -> usize {
    65_536
}
fn default_lookup_timeout_ms() -> u64 {
    2_000
}

fn refuse<T>(reason: String) -> Result<T, IngressError> {
    InvalidConfigSnafu { reason }.fail()
}

fn networks(key: &str, texts: &[String]) -> Result<Vec<IpNet>, IngressError> {
    let read = |text: &String| match text.parse::<IpNet>() {
        Ok(network) => Ok(network),
        Err(_) => refuse(format!("{key}: {text:?} is not a CIDR")),
    };
    texts.iter().map(read).collect()
}

fn in_range(
    key: &str,
    value: u64,
    range: std::ops::RangeInclusive<u64>,
) -> Result<(), IngressError> {
    if range.contains(&value) {
        return Ok(());
    }
    refuse(format!(
        "{key} is {} to {}, not {value}",
        range.start(),
        range.end()
    ))
}

/// Checks an origin URL: `http://` or `https://`, an authority, and no path beyond `/`.
pub(crate) fn check_origin_url(what: &str, url: &str) -> Result<http::Uri, String> {
    let uri: http::Uri = url
        .parse()
        .map_err(|_| format!("{what} {url:?} does not parse"))?;
    match uri.scheme_str() {
        Some("http" | "https") => {}
        _ => return Err(format!("{what} {url:?} is not an http or https URL")),
    }
    if uri.authority().is_none() {
        return Err(format!("{what} {url:?} names no host"));
    }
    if !matches!(uri.path(), "" | "/") || uri.query().is_some() {
        return Err(format!("{what} {url:?} is an origin, with no path"));
    }
    Ok(uri)
}

impl IngressConfig {
    /// Parses and checks the text of a configuration file.
    pub fn parse(text: &str, path: &Path) -> Result<Self, IngressError> {
        let config: IngressConfig = toml::from_str(text).context(ParseConfigSnafu { path })?;
        config.validate()?;
        Ok(config)
    }

    /// Reads, parses and checks a configuration file. It reads no secret.
    pub fn load(path: &Path) -> Result<Self, IngressError> {
        let text = std::fs::read_to_string(path).context(ReadConfigSnafu { path })?;
        Self::parse(&text, path)
    }

    /// Checks the whole configuration.
    pub fn validate(&self) -> Result<(), IngressError> {
        self.scheme()?;
        self.trusted_proxies()?;
        self.owner_addresses()?;
        self.key_set()?;
        let count = |name, value: usize, range| {
            in_range(name, u64::try_from(value).unwrap_or(u64::MAX), range)
        };
        count("max_connections", self.max_connections, 1..=1_000_000)?;
        count(
            "max_client_connections",
            self.max_client_connections,
            1..=1_000_000,
        )?;
        if self.max_client_connections < self.max_connections {
            return refuse(format!(
                "max_client_connections ({}) is at least max_connections ({}): each relay has a client",
                self.max_client_connections, self.max_connections
            ));
        }
        count(
            "max_client_connections_per_address",
            self.max_client_connections_per_address,
            0..=1_000_000,
        )?;
        count("tenant_share_percent", self.tenant_share_percent, 1..=100)?;
        count(
            "tenant_share_from_percent",
            self.tenant_share_from_percent,
            0..=100,
        )?;
        if let Some(bound) = self.max_connections_per_sandbox {
            count("max_connections_per_sandbox", bound, 1..=1_000_000)?;
        }
        in_range(
            "owner_connect_timeout_ms",
            self.owner_connect_timeout_ms,
            1..=5_000,
        )?;
        in_range(
            "request_idle_timeout_ms",
            self.request_idle_timeout_ms,
            100..=3_600_000,
        )?;
        in_range(
            "response_header_timeout_ms",
            self.response_header_timeout_ms,
            100..=3_600_000,
        )?;
        in_range("lame_duck_secs", self.lame_duck_secs, 0..=60)?;
        in_range("drain_secs", self.drain_secs, 1..=300)?;
        in_range("clock_skew_secs", u64::from(self.clock_skew_secs), 0..=300)?;
        in_range(
            "client_idle_timeout_secs",
            self.client_idle_timeout_secs,
            1..=3_600,
        )?;
        if self.relay_idle_timeout_secs != 0 {
            in_range(
                "relay_idle_timeout_secs, unless 0,",
                self.relay_idle_timeout_secs,
                60..=86_400,
            )?;
        }
        if self.owner_connect_timeout_ms >= self.response_header_timeout_ms {
            return refuse(format!(
                "owner_connect_timeout_ms ({}) is below response_header_timeout_ms ({})",
                self.owner_connect_timeout_ms, self.response_header_timeout_ms
            ));
        }
        for (name, domain) in [
            ("sdk_domain", &self.sdk_domain),
            ("browser_domain", &self.browser_domain),
        ] {
            if let Some(domain) = domain
                && !is_domain(domain)
            {
                return refuse(format!(
                    "{name} {domain:?} is not a lower-case DNS name of two labels or more"
                ));
            }
        }
        if self.browser_domain.is_some() && self.browser_domain == self.sdk_domain {
            return refuse("browser_domain and sdk_domain are not the same domain".to_owned());
        }
        let cp = &self.control_plane;
        if cp.endpoints.is_empty() {
            return refuse("control_plane.endpoints names at least one API server".to_owned());
        }
        if cp.endpoints.len() > MAX_ENDPOINTS {
            return refuse(format!(
                "control_plane.endpoints names at most {MAX_ENDPOINTS} API servers"
            ));
        }
        let mut origins: Vec<&str> = cp
            .endpoints
            .iter()
            .map(|e| e.trim_end_matches('/'))
            .collect();
        origins.sort_unstable();
        origins.dedup();
        if origins.len() < cp.endpoints.len() {
            return refuse("control_plane.endpoints names an API server twice".to_owned());
        }
        let mut https = false;
        for endpoint in &cp.endpoints {
            let uri = check_origin_url("control_plane.endpoints", endpoint)
                .map_err(|reason| InvalidConfigSnafu { reason }.build())?;
            https |= uri.scheme_str() == Some("https");
        }
        if https && self.tls.is_none() {
            return refuse("an https API server needs [tls]".to_owned());
        }
        in_range(
            "control_plane.node_table_refresh_secs",
            cp.node_table_refresh_secs,
            1..=3_600,
        )?;
        in_range(
            "control_plane.unknown_tag_refresh_ms",
            cp.unknown_tag_refresh_ms,
            100..=60_000,
        )?;
        count(
            "control_plane.route_cache_entries",
            cp.route_cache_entries,
            64..=10_000_000,
        )?;
        in_range(
            "control_plane.lookup_timeout_ms",
            cp.lookup_timeout_ms,
            100..=30_000,
        )?;
        if let Err(error) = self.metrics.settings() {
            return refuse(format!("[metrics]: {error:?}"));
        }
        Ok(())
    }

    /// The first key, if any, that differs from `held` and that only a restart can change: a socket, a
    /// bound that is counted against, or a name that URLs in use carry.
    pub fn needs_restart(&self, held: &Self) -> Option<&'static str> {
        // Every key is named here, so that a new one does not compile until it is on a side.
        let IngressConfig {
            listen,
            public_scheme,
            trusted_proxy_cidrs: _,
            ticket_keys: _,
            metadata_key_file: _,
            max_connections,
            tenant_share_percent,
            tenant_share_from_percent,
            max_connections_per_sandbox,
            max_client_connections,
            max_client_connections_per_address,
            owner_connect_timeout_ms: _,
            request_idle_timeout_ms: _,
            response_header_timeout_ms: _,
            client_idle_timeout_secs: _,
            relay_idle_timeout_secs: _,
            lame_duck_secs: _,
            drain_secs: _,
            clock_skew_secs: _,
            sdk_domain,
            browser_domain,
            control_plane:
                ControlPlaneConfig {
                    endpoints: _,
                    service_token_file: _,
                    node_table_file,
                    node_table_refresh_secs: _,
                    unknown_tag_refresh_ms: _,
                    route_cache_entries,
                    lookup_timeout_ms: _,
                },
            node_addresses: _,
            tls: _,
            metrics,
        } = self;
        let cp = &held.control_plane;
        [
            ("listen", *listen != held.listen),
            ("public_scheme", *public_scheme != held.public_scheme),
            ("max_connections", *max_connections != held.max_connections),
            (
                "tenant_share_percent",
                *tenant_share_percent != held.tenant_share_percent,
            ),
            (
                "tenant_share_from_percent",
                *tenant_share_from_percent != held.tenant_share_from_percent,
            ),
            (
                "max_connections_per_sandbox",
                *max_connections_per_sandbox != held.max_connections_per_sandbox,
            ),
            (
                "max_client_connections",
                *max_client_connections != held.max_client_connections,
            ),
            (
                "max_client_connections_per_address",
                *max_client_connections_per_address != held.max_client_connections_per_address,
            ),
            ("sdk_domain", *sdk_domain != held.sdk_domain),
            ("browser_domain", *browser_domain != held.browser_domain),
            (
                "control_plane.node_table_file",
                *node_table_file != cp.node_table_file,
            ),
            (
                "control_plane.route_cache_entries",
                *route_cache_entries != cp.route_cache_entries,
            ),
            ("[metrics]", *metrics != held.metrics),
        ]
        .into_iter()
        .find_map(|(key, differs)| differs.then_some(key))
    }

    /// The bounds of a client's connection. An exchange is silent too while an owner works on its
    /// answer, so the bound on silence is never below the waits for the head.
    pub fn connection_bounds(&self) -> ConnectionBounds {
        let waits = self.head_bounds();
        let silence = Duration::from_secs(self.relay_idle_timeout_secs);
        ConnectionBounds {
            head: HEAD_TIMEOUT,
            idle: Duration::from_secs(self.client_idle_timeout_secs),
            silence: (!silence.is_zero()).then(|| silence.max(waits.head).max(waits.body_idle)),
        }
    }

    /// The domains with a host for each port of a sandbox.
    pub fn domains(&self) -> Domains {
        Domains {
            browser: self.browser_domain.clone(),
            sdk: self.sdk_domain.clone(),
        }
    }

    /// The scheme sealed into the forwarded metadata.
    pub fn scheme(&self) -> Result<ForwardedScheme, IngressError> {
        ForwardedScheme::parse(&self.public_scheme).map_err(|_| {
            InvalidConfigSnafu {
                reason: format!(
                    "public_scheme is http or https, not {:?}",
                    self.public_scheme
                ),
            }
            .build()
        })
    }

    /// The trusted proxies' networks.
    pub fn trusted_proxies(&self) -> Result<Vec<IpNet>, IngressError> {
        networks("trusted_proxy_cidrs", &self.trusted_proxy_cidrs)
    }

    /// Where the owners may be.
    pub fn owner_addresses(&self) -> Result<AddressRule, IngressError> {
        let section = &self.node_addresses;
        let allowed = networks("node_addresses.allowed_cidrs", &section.allowed_cidrs)?;
        let servers = self.control_plane.endpoints.iter().map(String::as_str);
        Ok(AddressRule::beside(servers, section.require_tls, allowed))
    }

    /// The ticket keys.
    pub fn key_set(&self) -> Result<KeySet, IngressError> {
        if self.ticket_keys.is_empty() {
            return refuse("ticket_keys names at least one key".to_owned());
        }
        let keys = self
            .ticket_keys
            .iter()
            .map(|k| IssuerKey::parse(&k.kid, &k.public_key))
            .collect::<Result<Vec<_>, _>>()
            .context(KeySnafu)?;
        KeySet::new(keys).context(KeySnafu)
    }

    /// The bounds of the wait for an owner's response head.
    pub fn head_bounds(&self) -> HeadBounds {
        HeadBounds {
            body_idle: Duration::from_millis(self.request_idle_timeout_ms),
            head: Duration::from_millis(self.response_header_timeout_ms),
        }
    }

    /// The token for the API servers: one line of 16 to 4,096 visible characters. Another one could
    /// not stand in a header, and every call would fail where the start should have.
    pub fn check_service_token(&self, token: &str) -> Result<(), IngressError> {
        if (16..=4_096).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_graphic()) {
            return Ok(());
        }
        refuse(format!(
            "{} holds no token: one line of 16 to 4,096 visible ASCII characters",
            self.control_plane.service_token_file.display()
        ))
    }

    /// The bound of a connection to an owner.
    pub fn owner_connect_timeout(&self) -> Duration {
        Duration::from_millis(self.owner_connect_timeout_ms)
    }

    /// The bounds of relays.
    pub fn admission_bounds(&self) -> AdmissionBounds {
        let relays = self.max_connections;
        AdmissionBounds {
            relays,
            share_from: relays * self.tenant_share_from_percent / 100,
            tenant_share: (relays * self.tenant_share_percent).div_ceil(100),
            sandbox: self
                .max_connections_per_sandbox
                .unwrap_or_else(|| (relays / 4).clamp(64, 1_024)),
        }
    }

    /// The bounds of client connections.
    pub fn client_bounds(&self) -> ClientBounds {
        ClientBounds {
            connections: self.max_client_connections,
            per_address: self.max_client_connections_per_address,
        }
    }

    /// How long the phases of a stop last.
    pub fn stop_bounds(&self) -> StopBounds {
        StopBounds {
            lame_duck: Duration::from_secs(self.lame_duck_secs),
            drain: Duration::from_secs(self.drain_secs),
        }
    }
}

/// Whether `domain` is a lower-case DNS name of two labels or more, short enough for the label
/// `<port>-<sandbox_id>` before it.
fn is_domain(domain: &str) -> bool {
    domain.len() <= 253 - 64
        && domain.contains('.')
        && domain.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                && !label.starts_with('-')
                && !label.ends_with('-')
        })
}

#[cfg(test)]
#[path = "config.test.rs"]
mod tests;
