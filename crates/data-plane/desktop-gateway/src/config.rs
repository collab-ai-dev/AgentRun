//! The gateway's settings: a TOML file, flags over it, and the checks every value passes before
//! the gateway serves. An unknown key, a value out of range or an incompatible combination fails
//! the start.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use agentrun_desktop_protocol::bounds::{MAX_FIRST_FRAME_BYTES, MAX_SOCKET_MESSAGE_BYTES};
use serde::Deserialize;
use snafu::{ResultExt, ensure};

use crate::capability::OwnerEndpoints;
use crate::error::{ParseSnafu, ReadSnafu, Result, SettingSnafu};

/// Where the gateway listens by default: loopback, behind the reverse proxy that terminates HTTPS.
pub const DEFAULT_LISTEN: &str = "127.0.0.1:2683";

/// Where the gateway serves its metrics by default.
pub const DEFAULT_METRICS_LISTEN: &str = "127.0.0.1:2684";

/// The connections a gateway admits at once by default.
pub const DEFAULT_MAX_CONNECTIONS: usize = 128;

/// The range a setting of the connections admitted at once may take.
pub const MAX_CONNECTIONS: std::ops::RangeInclusive<usize> = 1..=4_096;

/// The bounds of one connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Connections admitted at once.
    pub max_connections: usize,
    /// The largest WebSocket message and frame.
    pub message_bytes: usize,
    /// The largest write buffer of a WebSocket.
    pub write_buffer_bytes: usize,
    /// The largest RDP handshake each way: the first frame, and the guest's X.224 confirm and
    /// TLS handshake.
    pub handshake_bytes: usize,
    /// The deadline of each handshake read and of every write.
    pub io_timeout: Duration,
    /// How often the gateway pings a browser; a browser that answered nothing since the last ping
    /// is released.
    pub heartbeat: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_connections: DEFAULT_MAX_CONNECTIONS,
            message_bytes: MAX_SOCKET_MESSAGE_BYTES,
            write_buffer_bytes: 2 << 20,
            handshake_bytes: MAX_FIRST_FRAME_BYTES,
            io_timeout: Duration::from_secs(20),
            heartbeat: Duration::from_secs(20),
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
#[derive(Clone, Debug)]
pub struct Settings {
    /// The listener's address: loopback.
    pub listen: SocketAddr,
    /// The one browser origin served.
    pub browser_origin: BrowserOrigin,
    /// The owner endpoints a browser may name.
    pub owner_endpoints: OwnerEndpoints,
    /// The page's assets, loaded once at the start.
    pub assets_dir: PathBuf,
    /// A PEM bundle of the certificate authorities of https owner endpoints, in place of the
    /// host's roots.
    pub owner_ca_file: Option<PathBuf>,
    /// Where metrics are served.
    pub metrics_listen: SocketAddr,
    /// The bounds of each connection.
    pub limits: Limits,
}

/// The configuration file: every key optional here, required ones checked after flags apply.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileSettings {
    pub listen: Option<SocketAddr>,
    pub browser_origin: Option<String>,
    pub owner_endpoints: Option<Vec<String>>,
    pub assets_dir: Option<PathBuf>,
    pub owner_ca_file: Option<PathBuf>,
    pub metrics_listen: Option<SocketAddr>,
    pub max_connections: Option<usize>,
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
            assets_dir: over.assets_dir.or(self.assets_dir),
            owner_ca_file: over.owner_ca_file.or(self.owner_ca_file),
            metrics_listen: over.metrics_listen.or(self.metrics_listen),
            max_connections: over.max_connections.or(self.max_connections),
        }
    }

    /// Checks every value and every combination.
    pub fn settle(self) -> Result<Settings> {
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
        let Some(endpoints) = self.owner_endpoints else {
            return SettingSnafu {
                key: "owner_endpoints",
                reason: "it is required",
            }
            .fail();
        };
        let owner_endpoints = OwnerEndpoints::parse(&endpoints)?;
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
        let max_connections = self.max_connections.unwrap_or(DEFAULT_MAX_CONNECTIONS);
        ensure!(
            MAX_CONNECTIONS.contains(&max_connections),
            SettingSnafu {
                key: "max_connections",
                reason: format!("{max_connections} is outside 1 to 4,096"),
            }
        );
        Ok(Settings {
            listen,
            browser_origin,
            owner_endpoints,
            assets_dir,
            owner_ca_file: self.owner_ca_file,
            metrics_listen,
            limits: Limits {
                max_connections,
                ..Limits::default()
            },
        })
    }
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
