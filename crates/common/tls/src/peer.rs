//! Where a hop may go when the peer said itself where it is.
//!
//! A node states its addresses at its registration, and the cell's credentials follow it there: a
//! wrong or hostile one could send them in cleartext, or to a host that only the control plane
//! reaches. [`HopOrigin`] is the one spelling of such an address, [`AddressRule`] says which are
//! dialled, and [`PeerGuard`] asks it of the address a name resolved to, as the connection is
//! made: a name whose answer changes after a check gains nothing.

use std::fmt;
use std::future::Future;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::pin::Pin;
use std::str::FromStr;
use std::sync::Arc;
use std::task::{Context, Poll};

use http::Uri;
use hyper_util::client::legacy::connect::dns::Name;
use ipnet::IpNet;
use rustls::pki_types::CertificateDer;
use snafu::{ResultExt, ensure};
use tower::Service;

use crate::der::{Der, SEQUENCE, after_issuer};
use crate::error::{AddressDeniedSnafu, ConnectSnafu, Error, PeerOriginSnafu};

/// What the URI name of a node's certificate begins with; the node's ID follows.
pub const NODE_NAME: &str = "agentrun-node:";

/// A scheme, a host and a port: all that a peer may say of where it is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct HopOrigin {
    text: String,
    host: String,
    tls: bool,
}

impl HopOrigin {
    /// Reads `http://host[:port]` or `https://host[:port]`. A user part, a path, a query or a
    /// fragment is refused: a caller puts its own after the origin.
    pub fn parse(origin: &str) -> Result<Self, Error> {
        let refuse = |reason: &'static str| PeerOriginSnafu { origin, reason }.fail();
        let Ok(uri) = origin.parse::<Uri>() else {
            return refuse("it does not parse");
        };
        let tls = match uri.scheme_str() {
            Some("https") => true,
            Some("http") => false,
            _ => return refuse("it is no http or https URL"),
        };
        let Some(authority) = uri.authority() else {
            return refuse("it names no host");
        };
        let host = authority
            .host()
            .trim_start_matches('[')
            .trim_end_matches(']')
            .to_ascii_lowercase();
        if host.is_empty() {
            return refuse("it names no host");
        }
        if authority.as_str().contains('@') {
            return refuse("it names a user");
        }
        // A port that is no number of a port reads as none, and the scheme's own would be dialled.
        let after = authority.as_str().rsplit(']').next().unwrap_or_default();
        if after.contains(':') && authority.port_u16().is_none_or(|port| port == 0) {
            return refuse("its port is not 1 to 65,535");
        }
        let scheme = if tls { "https" } else { "http" };
        let text = format!("{scheme}://{}", authority.as_str().to_ascii_lowercase());
        let given = origin.strip_suffix('/').unwrap_or(origin);
        if !given.eq_ignore_ascii_case(&text) {
            return refuse("it is more than a scheme, a host and a port");
        }
        Ok(HopOrigin { text, host, tls })
    }

    /// The origin in its one spelling: lower case, with no slash at its end.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// Whether it is dialled over TLS.
    pub fn is_tls(&self) -> bool {
        self.tls
    }

    /// Its host: a name or an address, an IPv6 one without brackets.
    pub fn host(&self) -> &str {
        &self.host
    }

    /// Its host where that is an address.
    pub fn address(&self) -> Option<IpAddr> {
        self.host.parse().ok()
    }
}

impl FromStr for HopOrigin {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self, Error> {
        HopOrigin::parse(text)
    }
}

impl fmt::Display for HopOrigin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

/// Which addresses a process dials among those its peers state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AddressRule {
    /// Whether cleartext off this host is refused.
    pub require_tls: bool,
    /// The networks the peers are in. Without any, every address but those that lead back to a
    /// host or to nobody: loopback, link-local, multicast, broadcast and unspecified ones.
    pub allowed: Vec<IpNet>,
    /// Whether the peers may be on this process's own host: loopback addresses are dialled then.
    pub own_host: bool,
}

impl AddressRule {
    /// Whether a peer may be at `address`.
    pub fn admits(&self, address: IpAddr) -> bool {
        let address = address.to_canonical();
        if address.is_loopback() && self.own_host {
            return true;
        }
        if !self.allowed.is_empty() {
            return self.allowed.iter().any(|net| net.contains(&address));
        }
        let leads_nowhere = match address {
            IpAddr::V4(v4) => v4.is_link_local() || v4 == Ipv4Addr::BROADCAST,
            IpAddr::V6(v6) => v6.is_unicast_link_local(),
        };
        !(leads_nowhere
            || address.is_loopback()
            || address.is_multicast()
            || address.is_unspecified())
    }

    /// Refuses an origin this rule does not admit as it is written: its scheme, and its address
    /// where it names one. A name is asked again as it is dialled.
    pub fn check(&self, origin: &HopOrigin) -> Result<(), Error> {
        let refuse = |reason: &'static str| PeerOriginSnafu {
            origin: origin.as_str(),
            reason,
        };
        let address = origin.address();
        let stays = self.own_host && address.is_some_and(|a| a.to_canonical().is_loopback());
        ensure!(
            origin.is_tls() || !self.require_tls || stays,
            refuse("its scheme is http and this cell's hops are TLS")
        );
        ensure!(
            address.is_none_or(|address| self.admits(address)),
            refuse("this cell has no peer at that address")
        );
        Ok(())
    }
}

/// What a dial asks of one peer beside a certificate of the CA.
#[derive(Clone, Debug)]
pub struct PeerDemand {
    /// Where the peer may be.
    pub addresses: Arc<AddressRule>,
    /// The URI name its certificate must carry; none asks for no name.
    pub name: Option<String>,
}

/// Which peers a dial asks more of: those that said themselves where they are.
pub trait PeerGuard: fmt::Debug + Send + Sync + 'static {
    /// What is asked of the peer at `origin`; none where this process's operator named it.
    fn demand(&self, origin: &Uri) -> Option<PeerDemand>;
}

/// The addresses of `host` that `rule` admits, in the resolver's order.
pub(crate) async fn admitted(
    host: &str,
    port: u16,
    rule: &AddressRule,
) -> Result<Vec<SocketAddr>, Error> {
    let found = tokio::net::lookup_host((host, port))
        .await
        .context(ConnectSnafu { host, port })?;
    let addresses: Vec<SocketAddr> = found.filter(|found| rule.admits(found.ip())).collect();
    ensure!(!addresses.is_empty(), AddressDeniedSnafu { host });
    Ok(addresses)
}

/// The system's resolver, answering only addresses of a rule: for an HTTP client that dials
/// cleartext. Such a client asks no resolver about a host that is an address, so its caller
/// checks those ([`AddressRule::check`]).
#[derive(Clone, Debug)]
pub struct GuardedResolver {
    rule: Arc<AddressRule>,
}

impl GuardedResolver {
    /// The resolver of `rule`.
    pub fn new(rule: Arc<AddressRule>) -> Self {
        GuardedResolver { rule }
    }
}

impl Service<Name> for GuardedResolver {
    type Response = std::vec::IntoIter<SocketAddr>;
    type Error = Error;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Error>> + Send>>;

    fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<Result<(), Error>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, name: Name) -> Self::Future {
        let rule = Arc::clone(&self.rule);
        Box::pin(async move {
            // The connector puts the port of its request in place of this one.
            admitted(name.as_str(), 0, &rule).await.map(Vec::into_iter)
        })
    }
}

const OBJECT: u8 = 0x06;
const BOOLEAN: u8 = 0x01;
const OCTETS: u8 = 0x04;
/// The two unique IDs of a certificate, and its extensions.
const UNIQUE_IDS: [u8; 2] = [0x81, 0x82];
const EXTENSIONS: u8 = 0xa3;
/// A name of a subject that is a URI.
const URI_NAME: u8 = 0x86;
/// 2.5.29.17, the names of a subject.
const SUBJECT_NAMES: &[u8] = &[0x55, 0x1d, 0x11];

/// Whether `certificate` names its subject by the URI `name`.
pub(crate) fn carries_name(certificate: &CertificateDer<'_>, name: &str) -> bool {
    has_uri(certificate, name.as_bytes()).unwrap_or(false)
}

fn has_uri(certificate: &[u8], name: &[u8]) -> Option<bool> {
    let mut signed = after_issuer(certificate)?;
    signed.take(SEQUENCE)?; // the times
    signed.take(SEQUENCE)?; // the subject
    signed.take(SEQUENCE)?; // the key
    for id in UNIQUE_IDS {
        signed.take_if(id);
    }
    let mut extensions = Der(Der(signed.take(EXTENSIONS)?).take(SEQUENCE)?);
    while let Some(extension) = extensions.take(SEQUENCE) {
        let mut extension = Der(extension);
        if extension.take(OBJECT)? != SUBJECT_NAMES {
            continue;
        }
        extension.take_if(BOOLEAN); // whether it is critical
        let mut names = Der(Der(extension.take(OCTETS)?).take(SEQUENCE)?);
        while let Some(tag) = names.tag() {
            if names.take(tag)? == name && tag == URI_NAME {
                return Some(true);
            }
        }
    }
    Some(false)
}

#[cfg(test)]
#[path = "peer.test.rs"]
mod tests;
