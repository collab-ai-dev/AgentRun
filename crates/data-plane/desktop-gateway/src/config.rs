//! The gateway's settings: a TOML file, flags over it, and the checks every value passes before
//! the gateway serves. An unknown key, a value out of range or an incompatible combination fails
//! the start.

use std::net::SocketAddr;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::time::Duration;

use agentrun_desktop_protocol::bounds::{MAX_FIRST_FRAME_BYTES, MAX_SOCKET_MESSAGE_BYTES};
use agentrun_http_server::TrustedProxies;
use ipnet::IpNet;
use serde::Deserialize;
use snafu::{ResultExt, ensure};

use crate::capability::OwnerEndpoints;
use crate::error::{ParseSnafu, ReadSnafu, Result, SettingSnafu};
use crate::owners::OwnerSource;

/// Where the gateway listens by default: loopback, behind the reverse proxy that terminates HTTPS.
pub const DEFAULT_LISTEN: &str = "127.0.0.1:2683";

/// Where the gateway serves its metrics by default.
pub const DEFAULT_METRICS_LISTEN: &str = "127.0.0.1:2684";

/// The connections a gateway admits at once by default.
pub const DEFAULT_MAX_CONNECTIONS: usize = 128;

/// The range a setting of the connections admitted at once may take.
pub const MAX_CONNECTIONS: RangeInclusive<usize> = 1..=4_096;

/// The bounds of the sessions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Sessions whose tickets the owner accepted.
    pub max_connections: usize,
    /// Sockets that negotiate.
    pub max_negotiating: usize,
    /// Of those, the ones of one client's address, where a trusted proxy names it.
    pub negotiating_per_client: usize,
    /// Sessions of one sandbox.
    pub max_sessions_per_sandbox: usize,
    /// The largest WebSocket message and frame.
    pub message_bytes: usize,
    /// The largest write buffer of a WebSocket.
    pub write_buffer_bytes: usize,
    /// The largest RDP handshake each way: the first frame, and the guest's X.224 confirm and
    /// TLS handshake.
    pub handshake_bytes: usize,
    /// From the upgrade to the first frame: a page sends it at once.
    pub first_frame: Duration,
    /// The owner's answer, which comes after the wake of a paused sandbox.
    pub owner: Duration,
    /// The whole negotiation but the wait for the owner.
    pub negotiation: Duration,
    /// The deadline of every write.
    pub io_timeout: Duration,
    /// How often the gateway pings a browser.
    pub heartbeat: Duration,
    /// Without a word of the browser, an answer to a ping included. A ping waits behind the screen
    /// data that is on its way, so this is well above the time between two.
    pub silence: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_connections: DEFAULT_MAX_CONNECTIONS,
            max_negotiating: 64,
            negotiating_per_client: 4,
            max_sessions_per_sandbox: 4,
            message_bytes: MAX_SOCKET_MESSAGE_BYTES,
            write_buffer_bytes: 2 << 20,
            handshake_bytes: MAX_FIRST_FRAME_BYTES,
            first_frame: Duration::from_secs(5),
            owner: Duration::from_secs(60),
            negotiation: Duration::from_secs(20),
            io_timeout: Duration::from_secs(20),
            heartbeat: Duration::from_secs(20),
            silence: Duration::from_secs(90),
        }
    }
}

/// The phases of a stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StopPhases {
    /// Serving on, not ready: the balancer learns that the replica goes.
    pub lame_duck: Duration,
    /// Taking no new session and keeping those that run.
    pub drain: Duration,
    /// Over which the sessions still open are closed, in no order, so that their browsers do not
    /// all come back at one moment.
    pub spread: Duration,
    /// The longest the closes may take.
    pub close: Duration,
}

impl Default for StopPhases {
    fn default() -> Self {
        StopPhases {
            lame_duck: Duration::from_secs(5),
            drain: Duration::ZERO,
            spread: Duration::from_secs(3),
            close: Duration::from_secs(10),
        }
    }
}

/// The browser origin the gateway serves: `https://host[:port]` in its serialized form (lowercase,
/// no default port, no path), or `http://` for a loopback development origin. A request's
/// `Origin` must equal it byte for byte.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserOrigin {
    origin: String,
    socket: String,
}

impl BrowserOrigin {
    /// Checks an origin's text.
    pub fn parse(text: &str) -> Result<Self> {
        let refuse = |reason: &str| {
            SettingSnafu {
                key: "browser_origin",
                reason: format!("{text:?}: {reason}"),
            }
            .fail()
        };
        let (scheme, authority, socket_scheme) = if let Some(rest) = text.strip_prefix("https://") {
            ("https", rest, "wss")
        } else if let Some(rest) = text.strip_prefix("http://") {
            ("http", rest, "ws")
        } else {
            return refuse("it is neither https nor http");
        };
        if authority.is_empty()
            || !authority
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b".-:[]".contains(&b))
        {
            return refuse(
                "it is not a lowercase host and port, with no path, query or credential",
            );
        }
        let (host, port) = match authority.rfind(':') {
            Some(colon) if !authority[colon..].contains(']') => {
                (&authority[..colon], Some(&authority[colon + 1..]))
            }
            _ => (authority, None),
        };
        if host.is_empty() {
            return refuse("it names no host");
        }
        if let Some(port) = port {
            let default = if scheme == "https" { "443" } else { "80" };
            if port.parse::<u16>().is_err() || port.starts_with('0') || port == default {
                return refuse("its port is not a port in serialized form (no default port)");
            }
        }
        let loopback = host == "localhost"
            || host == "[::1]"
            || host
                .parse::<std::net::Ipv4Addr>()
                .is_ok_and(|address| address.is_loopback());
        if scheme == "http" && !loopback {
            return refuse("plain http serves only a loopback development origin");
        }
        Ok(BrowserOrigin {
            origin: text.to_string(),
            socket: format!("{socket_scheme}://{authority}"),
        })
    }

    /// The origin's text.
    pub fn as_str(&self) -> &str {
        &self.origin
    }

    /// The origin of the gateway's WebSocket (`wss://host[:port]`).
    pub fn socket_origin(&self) -> &str {
        &self.socket
    }

    /// Whether a request's `Origin` header value is exactly this origin.
    pub fn admits(&self, origin: &[u8]) -> bool {
        self.origin.as_bytes() == origin
    }
}

/// The settings the gateway serves with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// The listener's address: loopback.
    pub listen: SocketAddr,
    /// The one browser origin served.
    pub browser_origin: BrowserOrigin,
    /// The owner endpoints a browser may name.
    pub owners: OwnerSource,
    /// The page's assets, loaded once at the start.
    pub assets_dir: PathBuf,
    /// A PEM bundle of the certificate authorities of https owner endpoints, in place of the
    /// host's roots.
    pub owner_ca_file: Option<PathBuf>,
    /// Where metrics are served.
    pub metrics_listen: SocketAddr,
    /// The proxies whose word about a client's address counts.
    pub trusted_proxies: TrustedProxies,
    /// The bounds of the sessions.
    pub limits: Limits,
    /// The phases of a stop.
    pub stop: StopPhases,
}

/// The configuration file: every key optional here, required ones checked after flags apply.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileSettings {
    pub listen: Option<SocketAddr>,
    pub browser_origin: Option<String>,
    pub owner_endpoints: Option<Vec<String>>,
    pub owner_table_file: Option<PathBuf>,
    pub assets_dir: Option<PathBuf>,
    pub owner_ca_file: Option<PathBuf>,
    pub metrics_listen: Option<SocketAddr>,
    pub trusted_proxy_cidrs: Option<Vec<String>>,
    pub max_connections: Option<usize>,
    pub max_negotiating: Option<usize>,
    pub max_sessions_per_sandbox: Option<usize>,
    pub negotiation_timeout_secs: Option<u64>,
    pub owner_timeout_secs: Option<u64>,
    pub io_timeout_secs: Option<u64>,
    pub heartbeat_secs: Option<u64>,
    pub silence_secs: Option<u64>,
    pub lame_duck_secs: Option<u64>,
    pub session_drain_secs: Option<u64>,
}

impl FileSettings {
    /// Parses a configuration file's text.
    pub fn parse(text: &str) -> Result<Self> {
        toml::from_str(text).context(ParseSnafu)
    }

    /// Reads and parses a configuration file.
    pub fn read(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).context(ReadSnafu { path })?;
        FileSettings::parse(&text)
    }

    /// `over`'s values where it has them, this file's elsewhere.
    pub fn overlay(self, over: FileSettings) -> FileSettings {
        FileSettings {
            listen: over.listen.or(self.listen),
            browser_origin: over.browser_origin.or(self.browser_origin),
            owner_endpoints: over.owner_endpoints.or(self.owner_endpoints),
            owner_table_file: over.owner_table_file.or(self.owner_table_file),
            assets_dir: over.assets_dir.or(self.assets_dir),
            owner_ca_file: over.owner_ca_file.or(self.owner_ca_file),
            metrics_listen: over.metrics_listen.or(self.metrics_listen),
            trusted_proxy_cidrs: over.trusted_proxy_cidrs.or(self.trusted_proxy_cidrs),
            max_connections: over.max_connections.or(self.max_connections),
            max_negotiating: over.max_negotiating.or(self.max_negotiating),
            max_sessions_per_sandbox: over
                .max_sessions_per_sandbox
                .or(self.max_sessions_per_sandbox),
            negotiation_timeout_secs: over
                .negotiation_timeout_secs
                .or(self.negotiation_timeout_secs),
            owner_timeout_secs: over.owner_timeout_secs.or(self.owner_timeout_secs),
            io_timeout_secs: over.io_timeout_secs.or(self.io_timeout_secs),
            heartbeat_secs: over.heartbeat_secs.or(self.heartbeat_secs),
            silence_secs: over.silence_secs.or(self.silence_secs),
            lame_duck_secs: over.lame_duck_secs.or(self.lame_duck_secs),
            session_drain_secs: over.session_drain_secs.or(self.session_drain_secs),
        }
    }

    /// Checks every value and every combination.
    pub fn settle(self) -> Result<Settings> {
        let limits = self.limits()?;
        let listen = match self.listen {
            Some(listen) => listen,
            None => default_address(DEFAULT_LISTEN)?,
        };
        ensure!(
            listen.ip().is_loopback(),
            SettingSnafu {
                key: "listen",
                reason: format!(
                    "{listen} is not a loopback address; a reverse proxy terminates HTTPS in front"
                ),
            }
        );
        let Some(origin) = self.browser_origin else {
            return SettingSnafu {
                key: "browser_origin",
                reason: "it is required",
            }
            .fail();
        };
        let browser_origin = BrowserOrigin::parse(&origin)?;
        let owners = match (&self.owner_endpoints, &self.owner_table_file) {
            (Some(endpoints), None) => OwnerSource::List(OwnerEndpoints::parse(endpoints)?),
            (None, Some(path)) if path.is_absolute() => OwnerSource::Table(path.clone()),
            (None, Some(_)) => {
                return SettingSnafu {
                    key: "owner_table_file",
                    reason: "it is not an absolute path",
                }
                .fail();
            }
            _ => {
                return SettingSnafu {
                    key: "owner_endpoints",
                    reason: "it or owner_table_file is required, and not both",
                }
                .fail();
            }
        };
        let Some(assets_dir) = self.assets_dir else {
            return SettingSnafu {
                key: "assets_dir",
                reason: "it is required",
            }
            .fail();
        };
        ensure!(
            assets_dir.is_absolute(),
            SettingSnafu {
                key: "assets_dir",
                reason: "it is not an absolute path",
            }
        );
        if let Some(ca) = &self.owner_ca_file {
            ensure!(
                ca.is_absolute(),
                SettingSnafu {
                    key: "owner_ca_file",
                    reason: "it is not an absolute path",
                }
            );
        }
        let metrics_listen = match self.metrics_listen {
            Some(listen) => listen,
            None => default_address(DEFAULT_METRICS_LISTEN)?,
        };
        ensure!(
            metrics_listen != listen,
            SettingSnafu {
                key: "metrics_listen",
                reason: "it is the gateway's own listener",
            }
        );
        let nets = self.trusted_proxy_cidrs.iter().flatten().map(|text| {
            text.parse::<IpNet>().map_err(|_| {
                SettingSnafu {
                    key: "trusted_proxy_cidrs",
                    reason: format!("{text:?} is not a CIDR"),
                }
                .build()
            })
        });
        let trusted_proxies = TrustedProxies::new(nets.collect::<Result<_>>()?);
        let stop = StopPhases {
            lame_duck: secs("lame_duck_secs", self.lame_duck_secs, 5, 0..=300)?,
            drain: secs("session_drain_secs", self.session_drain_secs, 0, 0..=3_600)?,
            ..StopPhases::default()
        };
        Ok(Settings {
            listen,
            browser_origin,
            owners,
            assets_dir,
            owner_ca_file: self.owner_ca_file,
            metrics_listen,
            trusted_proxies,
            limits,
            stop,
        })
    }

    fn limits(&self) -> Result<Limits> {
        let standard = Limits::default();
        let limits = Limits {
            max_connections: count(
                "max_connections",
                self.max_connections,
                standard.max_connections,
                MAX_CONNECTIONS,
            )?,
            max_negotiating: count(
                "max_negotiating",
                self.max_negotiating,
                standard.max_negotiating,
                1..=1_024,
            )?,
            max_sessions_per_sandbox: count(
                "max_sessions_per_sandbox",
                self.max_sessions_per_sandbox,
                standard.max_sessions_per_sandbox,
                1..=64,
            )?,
            negotiation: secs(
                "negotiation_timeout_secs",
                self.negotiation_timeout_secs,
                20,
                5..=120,
            )?,
            owner: secs("owner_timeout_secs", self.owner_timeout_secs, 60, 5..=120)?,
            io_timeout: secs("io_timeout_secs", self.io_timeout_secs, 20, 5..=120)?,
            heartbeat: secs("heartbeat_secs", self.heartbeat_secs, 20, 5..=60)?,
            silence: secs("silence_secs", self.silence_secs, 90, 30..=600)?,
            ..standard
        };
        ensure!(
            limits.silence >= 2 * limits.heartbeat,
            SettingSnafu {
                key: "silence_secs",
                reason: "it is below twice heartbeat_secs: one lost ping would end a session",
            }
        );
        Ok(limits)
    }
}

fn within<T: PartialOrd + std::fmt::Display + Copy>(
    key: &'static str,
    value: T,
    range: &RangeInclusive<T>,
) -> Result<T> {
    ensure!(
        range.contains(&value),
        SettingSnafu {
            key,
            reason: format!("{value} is outside {} to {}", range.start(), range.end()),
        }
    );
    Ok(value)
}

fn count(
    key: &'static str,
    value: Option<usize>,
    standard: usize,
    range: RangeInclusive<usize>,
) -> Result<usize> {
    within(key, value.unwrap_or(standard), &range)
}

fn secs(
    key: &'static str,
    value: Option<u64>,
    standard: u64,
    range: RangeInclusive<u64>,
) -> Result<Duration> {
    within(key, value.unwrap_or(standard), &range).map(Duration::from_secs)
}

fn default_address(text: &str) -> Result<SocketAddr> {
    text.parse().map_err(|_| {
        SettingSnafu {
            key: "listen",
            reason: format!("the default {text} does not parse"),
        }
        .build()
    })
}

#[cfg(test)]
#[path = "config.test.rs"]
mod tests;
