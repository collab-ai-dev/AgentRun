//! What a process may dial by the URL its operator wrote: TLS, or cleartext that stays on the
//! host or that something in front encrypts.

use std::fmt;
use std::net::IpAddr;
use std::str::FromStr;

use http::Uri;
use snafu::ensure;

use crate::error::{CleartextPeerSnafu, Error, InvalidDialSnafu, PeerUrlSnafu};

/// How a process reaches one peer. The bearer token of every call goes over it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DialMode {
    /// Mutual TLS: an `https://` URL.
    Tls,
    /// Cleartext to a loopback address.
    LoopbackCleartext,
    /// Cleartext to any address: something on the path encrypts it.
    TrustedProxy,
}

impl DialMode {
    /// The mode's name, as a configuration spells it.
    pub const fn as_str(self) -> &'static str {
        match self {
            DialMode::Tls => "tls",
            DialMode::LoopbackCleartext => "loopback-cleartext",
            DialMode::TrustedProxy => "trusted-proxy",
        }
    }

    /// The mode a peer's URL is dialed in. `stated` is what the configuration says of it; without
    /// it the scheme decides, so cleartext reaches a loopback address only. `identity` is whether
    /// the process has a certificate to show.
    pub fn of(url: &str, stated: Option<DialMode>, identity: bool) -> Result<DialMode, Error> {
        let refuse = |reason: &'static str| PeerUrlSnafu { url, reason }.fail();
        let Ok(uri) = url.parse::<Uri>() else {
            return refuse("it does not parse");
        };
        let Some(host) = uri.host().filter(|host| !host.is_empty()) else {
            return refuse("it names no host");
        };
        let tls = match uri.scheme_str() {
            Some("https") => true,
            Some("http") => false,
            _ => return refuse("it is not an http or https URL"),
        };
        let mode = stated.unwrap_or(if tls {
            DialMode::Tls
        } else {
            DialMode::LoopbackCleartext
        });
        match (mode, tls) {
            (DialMode::Tls, true) if !identity => refuse("https needs the process's certificate"),
            (DialMode::Tls, false) => refuse("the transport tls needs an https URL"),
            (DialMode::LoopbackCleartext | DialMode::TrustedProxy, true) => {
                refuse("a cleartext transport needs an http URL")
            }
            (DialMode::LoopbackCleartext, false) => {
                ensure!(is_loopback(host), CleartextPeerSnafu { url });
                Ok(mode)
            }
            _ => Ok(mode),
        }
    }
}

/// Whether `host` names this host itself, as a configuration writes it.
pub(crate) fn is_loopback(host: &str) -> bool {
    let address = host.trim_start_matches('[').trim_end_matches(']');
    host == "localhost"
        || address
            .parse::<IpAddr>()
            .is_ok_and(|address| address.is_loopback())
}

impl fmt::Display for DialMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for DialMode {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self, Error> {
        match text {
            "tls" => Ok(DialMode::Tls),
            "loopback-cleartext" => Ok(DialMode::LoopbackCleartext),
            "trusted-proxy" => Ok(DialMode::TrustedProxy),
            _ => InvalidDialSnafu { value: text }.fail(),
        }
    }
}

#[cfg(test)]
#[path = "dial.test.rs"]
mod tests;
