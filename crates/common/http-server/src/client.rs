//! The client's address: the peer's, or, when the peer is a trusted proxy, the last hop of
//! `X-Forwarded-For` that is not one.

use std::net::{IpAddr, SocketAddr};

use http::HeaderMap;
use ipnet::IpNet;

/// The `X-Forwarded-For` header.
pub const X_FORWARDED_FOR: &str = "x-forwarded-for";

/// The peers whose `X-Forwarded-For` is trusted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrustedProxies {
    nets: Vec<IpNet>,
}

/// One hop's address: an IP address, with or without a port.
fn parse_hop(text: &str) -> Option<IpAddr> {
    let text = text.trim();
    if let Ok(ip) = text.parse::<IpAddr>() {
        return Some(ip.to_canonical());
    }
    if let Ok(socket) = text.parse::<SocketAddr>() {
        return Some(socket.ip().to_canonical());
    }
    let unbracketed = text.strip_prefix('[').and_then(|t| t.strip_suffix(']'))?;
    unbracketed
        .parse::<IpAddr>()
        .ok()
        .map(|ip| ip.to_canonical())
}

impl TrustedProxies {
    /// The proxies of these networks.
    pub fn new(nets: Vec<IpNet>) -> Self {
        TrustedProxies { nets }
    }

    /// Whether `ip` is a trusted proxy.
    pub fn trusts(&self, ip: IpAddr) -> bool {
        let ip = ip.to_canonical();
        self.nets.iter().any(|net| net.contains(&ip))
    }

    /// Whether a trusted proxy left open which address the client has: it sent no
    /// `X-Forwarded-For`, more than one line of it, or a hop that is no address.
    pub fn is_ambiguous(&self, peer: IpAddr, headers: &HeaderMap) -> bool {
        if !self.trusts(peer) {
            return false;
        }
        let mut lines = headers.get_all(X_FORWARDED_FOR).iter();
        let (Some(line), None) = (lines.next(), lines.next()) else {
            return true;
        };
        !line
            .to_str()
            .is_ok_and(|line| line.split(',').all(|hop| parse_hop(hop).is_some()))
    }

    /// The client of a request from `peer`. Walking `X-Forwarded-For` from its last hop, each
    /// trusted hop passes the question to the one before it; the first untrusted hop is the
    /// client. A hop that does not parse stops the walk at the last hop that did.
    pub fn client(&self, peer: IpAddr, headers: &HeaderMap) -> IpAddr {
        let peer = peer.to_canonical();
        if !self.trusts(peer) {
            return peer;
        }
        let hops: Vec<&str> = headers
            .get_all(X_FORWARDED_FOR)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .flat_map(|v| v.split(','))
            .map(str::trim)
            .filter(|h| !h.is_empty())
            .collect();
        let mut client = peer;
        for hop in hops.iter().rev() {
            let Some(ip) = parse_hop(hop) else {
                return client;
            };
            client = ip;
            if !self.trusts(ip) {
                return ip;
            }
        }
        client
    }
}

#[cfg(test)]
#[path = "client.test.rs"]
mod tests;
