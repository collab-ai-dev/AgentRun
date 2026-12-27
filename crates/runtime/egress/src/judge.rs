//! The judgment of a flow: node-wide address denials before any protocol byte, then the
//! admission's policy by what the flow can prove.
//!
//! | Kind | What it proves | Check |
//! |---|---|---|
//! | DNS | The query name | The name passes every layer; every answer address is judged as a (name, address) pair |
//! | HTTP | One normalized `Host`, agreeing with any absolute URI | Its port equals the original port; trusted resolution includes the original address |
//! | TLS | The ClientHello's server name (the outer one where it offers ECH) | It resolves through the node's resolver to the original address |
//! | Opaque TCP, UDP | The original destination | CIDR and port selectors only |
//!
//! A claimed name is judged as a query of the guest is before anything is asked about it: a lookup
//! tells whoever serves the name's zone what the guest wrote there. The aliases that a name went
//! through need no rule that allows them, and every rule that denies one counts.
//!
//! Where a NAT64 prefix gives a destination a second address, both are judged: a deny of either
//! refuses it, and a document allows it by either.

use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentrun_network_policy::{
    Audit, CanonicalPolicy, Cidr, Composition, DenySet, Destination, DomainName, FlowTransport,
    Nat64Prefix, PolicyDigest, Verdict, canonical_address, parse_list,
};
use agentrun_node_channel::net::v1 as wire;

use crate::cache::Resolution;
use crate::dns::{self, DnsRefusal, Query};
use crate::http1::{HttpClaim, RequestHost};
use crate::places::FlowRefusal;
use crate::settings::WorkerSettings;
use crate::tls::ClientHello;

/// The node-wide address denials as a worker judges them: the node's deny set, and the NAT64
/// prefixes under which a destination also names the IPv4 address it embeds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Denials {
    set: DenySet,
    nat64: Vec<Nat64Prefix>,
}

impl Denials {
    /// The denials of `set`, judged under `nat64`.
    pub fn new(set: DenySet, nat64: Vec<Nat64Prefix>) -> Self {
        Denials { set, nat64 }
    }

    /// The node's deny set of the operator's lists' text, judged under the well-known NAT64
    /// prefix: `allowed` opens parts of the private ranges, `denied` adds ranges and wins.
    pub fn of_lists(allowed: &str, denied: &str) -> Result<Self, String> {
        let list = |text| parse_list(text).map_err(|error| error.to_string());
        let set =
            DenySet::new(&list(allowed)?, &list(denied)?).map_err(|error| error.to_string())?;
        let nat64 = Cidr::parse(Nat64Prefix::WELL_KNOWN)
            .and_then(Nat64Prefix::new)
            .map_err(|error| error.to_string())?;
        Ok(Denials::new(set, vec![nat64]))
    }

    /// The denials of the operator's files a worker's settings name, read once at its start:
    /// the internal allow file, then each deny file.
    pub fn read(settings: &WorkerSettings) -> Result<Self, String> {
        Denials::read_files(
            settings.internal_allow_file.as_deref(),
            &settings.deny_files,
        )
    }

    fn read_files(allow_file: Option<&Path>, deny_files: &[PathBuf]) -> Result<Self, String> {
        let read = |path: &Path| {
            std::fs::read_to_string(path)
                .map_err(|error| format!("cannot read {}: {error}", path.display()))
        };
        let allowed = match allow_file {
            Some(path) => read(path)?,
            None => String::new(),
        };
        let mut denied = String::new();
        for path in deny_files {
            denied.push_str(&read(path)?);
            denied.push('\n');
        }
        Denials::of_lists(&allowed, &denied)
    }

    /// The canonical form of a destination under the node's NAT64 prefixes.
    pub fn destination(&self, address: IpAddr) -> Destination {
        Destination::of(address, &self.nat64)
    }

    /// Whether `address` is denied, by itself or by the IPv4 address a NAT64 prefix embeds.
    pub fn denies(&self, address: IpAddr) -> bool {
        self.set.denies(&self.destination(address))
    }
}

/// The policy an admission runs under: the composition of its binding, whether the binding
/// inspects, and the DNS servers it asks.
#[derive(Clone, Debug)]
pub struct Policy {
    /// The binding's digest.
    pub digest: String,
    /// The resolved composition.
    pub composition: Composition,
    /// Whether the binding inspects flows (reads names).
    pub inspection: bool,
    /// The network's DNS servers, in order; none asks the node's resolver.
    pub dns_servers: Arc<[SocketAddr]>,
}

impl Policy {
    /// A policy that allows every flow the denials allow, inspecting, asking the node's
    /// resolver: an unnamed policy.
    pub fn allow_all() -> Self {
        Policy {
            digest: String::new(),
            composition: Composition::default(),
            inspection: true,
            dns_servers: Arc::default(),
        }
    }

    /// The policy of a binding, its components found by `document` from their digests.
    pub fn from_binding(
        binding: &wire::PolicyBinding,
        document: impl Fn(&str) -> Option<Arc<CanonicalPolicy>>,
    ) -> Result<Self, String> {
        let find = |digest: &String| {
            document(digest).ok_or_else(|| format!("no prepared content {digest}"))
        };
        let restrictions = binding
            .restrictions
            .iter()
            .map(find)
            .collect::<Result<Vec<_>, _>>()?;
        let grants = if binding.has_grants {
            Some(
                binding
                    .grants
                    .iter()
                    .map(find)
                    .collect::<Result<Vec<_>, _>>()?,
            )
        } else {
            None
        };
        let composition = Composition::new(restrictions, grants, None, None)
            .map_err(|error| error.to_string())?;
        let dns_servers = binding
            .dns
            .iter()
            .map(socket_of)
            .collect::<Option<Arc<[_]>>>()
            .ok_or("a DNS server is not an address and a port")?;
        Ok(Policy {
            digest: binding.digest.clone(),
            composition,
            inspection: binding.inspection,
            dns_servers,
        })
    }

    /// The level the policy records at.
    pub fn audit(&self) -> Audit {
        self.composition.audit()
    }
}

/// The content of a `PolicyContent`, checked against its digest.
pub fn content_of(content: &wire::PolicyContent) -> Result<CanonicalPolicy, String> {
    let digest = PolicyDigest::parse(&content.digest).map_err(|error| error.to_string())?;
    CanonicalPolicy::from_canonical_bytes_checked(&content.canonical, &digest)
        .map_err(|error| error.to_string())
}

/// The socket address of a channel listener: four or sixteen bytes and a port.
pub fn socket_of(listener: &wire::Listener) -> Option<SocketAddr> {
    let port = u16::try_from(listener.port).ok()?;
    let address = match listener.address.len() {
        4 => IpAddr::from(<[u8; 4]>::try_from(listener.address.as_slice()).ok()?),
        16 => IpAddr::from(<[u8; 16]>::try_from(listener.address.as_slice()).ok()?),
        _ => return None,
    };
    Some(SocketAddr::new(address, port))
}

/// Why a flow is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Denial {
    /// The node-wide denials.
    DenySet,
    /// An explicit deny rule of the policy.
    PolicyDenied,
    /// No rule of the policy allows it.
    NotAllowed,
    /// An HTTP request's port is not the original port.
    Port,
    /// The claimed name does not resolve to the original address.
    Resolution,
    /// The policy denies an alias that the claimed name resolves through.
    Alias,
    /// A flow that is not address-authorized and was not recognized in time.
    Unrecognized,
    /// No flow place: of the sandbox, or of the worker.
    Flows(FlowRefusal),
    /// The request itself (HTTP or TLS checks).
    Protocol(&'static str),
    /// An address the node holds.
    NodeAddress,
}

impl Denial {
    /// The denial's text, as an audit record's reason.
    pub const fn as_str(self) -> &'static str {
        match self {
            Denial::DenySet => "deny_set",
            Denial::PolicyDenied => "policy_denied",
            Denial::NotAllowed => "not_allowed",
            Denial::Port => "port_mismatch",
            Denial::Resolution => "resolution_mismatch",
            Denial::Alias => "alias_denied",
            Denial::Unrecognized => "unrecognized",
            Denial::Flows(refusal) => refusal.as_str(),
            Denial::Protocol(reason) => reason,
            Denial::NodeAddress => "node_address",
        }
    }
}

fn verdict(verdict: Verdict) -> Result<(), Denial> {
    match verdict {
        Verdict::Allowed => Ok(()),
        Verdict::Denied => Err(Denial::PolicyDenied),
        Verdict::NotAllowed => Err(Denial::NotAllowed),
    }
}

/// A name that a flow verified resolves to its destination.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedName {
    /// The name.
    pub name: DomainName,
    /// The aliases it went through.
    pub aliases: Arc<[DomainName]>,
}

/// An answer to a guest's DNS query as the guest gets it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answered {
    /// The message.
    pub message: Vec<u8>,
    /// The addresses in it.
    pub addresses: Vec<IpAddr>,
}

/// The judge of one admission's flows.
#[derive(Clone, Debug)]
pub struct Judge {
    /// The node-wide denials.
    pub denials: Arc<Denials>,
    /// The admission's policy.
    pub policy: Arc<Policy>,
}

impl Judge {
    /// The node-wide denials, judged before any protocol byte.
    pub fn address(&self, destination: IpAddr) -> Result<(), Denial> {
        if self.denials.denies(destination) {
            Err(Denial::DenySet)
        } else {
            Ok(())
        }
    }

    /// Whether the original destination alone authorizes a flow: what an opaque flow is
    /// judged by, and whether a flow may connect upstream before it is recognized.
    pub fn by_address(&self, transport: FlowTransport, destination: IpAddr) -> Result<(), Denial> {
        self.established(transport, destination, None)
    }

    /// Whether anything may be asked about a name that a flow claims.
    fn claimed(&self, name: &DomainName) -> Result<(), Denial> {
        verdict(self.policy.composition.judge_query(name))
    }

    /// What an HTTP request claims, before its name is resolved: its port is the original port.
    pub fn claimed_http(&self, claim: &HttpClaim, original: SocketAddr) -> Result<(), Denial> {
        if claim.port != original.port() {
            return Err(Denial::Port);
        }
        match &claim.host {
            RequestHost::Address(_) => Ok(()),
            RequestHost::Name(name) => self.claimed(name),
        }
    }

    /// The name that a ClientHello claims, before it is resolved.
    pub fn claimed_tls(&self, hello: &ClientHello) -> Result<Option<DomainName>, Denial> {
        let Some(name) = &hello.server_name else {
            return Ok(None);
        };
        let name = DomainName::parse(name).map_err(|_| Denial::Protocol("tls_server_name"))?;
        self.claimed(&name)?;
        Ok(Some(name))
    }

    /// An HTTP request whose claim passed: its name resolves (`resolved`, through the node's
    /// resolver) to the original address, or its address literal is it.
    pub fn http(
        &self,
        claim: &HttpClaim,
        original: SocketAddr,
        resolved: &Resolution,
    ) -> Result<Option<VerifiedName>, Denial> {
        match &claim.host {
            RequestHost::Address(address) => {
                let same = canonical_address(*address) == canonical_address(original.ip());
                let transport = FlowTransport::Tcp(original.port());
                self.address(original.ip())?;
                match same {
                    true => self.by_address(transport, original.ip()).map(|()| None),
                    false => Err(Denial::Resolution),
                }
            }
            RequestHost::Name(name) => self.named(Some(name), original, resolved),
        }
    }

    /// A flow that claims `name`, which resolves to its original address. A ClientHello without
    /// a name is judged by the address alone.
    pub fn named(
        &self,
        name: Option<&DomainName>,
        original: SocketAddr,
        resolved: &Resolution,
    ) -> Result<Option<VerifiedName>, Denial> {
        let transport = FlowTransport::Tcp(original.port());
        let Some(name) = name else {
            return self.by_address(transport, original.ip()).map(|()| None);
        };
        self.address(original.ip())?;
        let destination = canonical_address(original.ip());
        let mut addresses = resolved.addresses.iter();
        if !addresses.any(|address| canonical_address(*address) == destination) {
            return Err(Denial::Resolution);
        }
        let verified = VerifiedName {
            name: name.clone(),
            aliases: Arc::clone(&resolved.aliases),
        };
        self.established(transport, original.ip(), Some(&verified))?;
        Ok(Some(verified))
    }

    /// Whether a flow, proven by its destination and the name it verified (where it verified
    /// one), passes: what a live update rechecks of each surviving connection, with no lookup
    /// again.
    pub fn established(
        &self,
        transport: FlowTransport,
        destination: IpAddr,
        verified: Option<&VerifiedName>,
    ) -> Result<(), Denial> {
        self.address(destination)?;
        let composition = &self.policy.composition;
        let destination = self.denials.destination(destination);
        let mut aliases = verified.iter().flat_map(|verified| verified.aliases.iter());
        if aliases.any(|alias| composition.denies_alias(transport, &destination, alias)) {
            return Err(Denial::Alias);
        }
        let name = verified.map(|verified| &verified.name);
        verdict(composition.judge_destination(transport, &destination, name))
    }

    /// A DNS query: the name passes every layer.
    pub fn dns_query(&self, query: &Query) -> Result<DomainName, DnsRefusal> {
        let name = DomainName::parse(&query.question.name).map_err(|_| DnsRefusal::Name)?;
        match self.policy.composition.judge_query(&name) {
            Verdict::Allowed => Ok(name),
            Verdict::Denied | Verdict::NotAllowed => Err(DnsRefusal::QueryDenied),
        }
    }

    /// A DNS answer to `query` (of `name`): within the size the query offers (UDP), the same
    /// question, no alias denied, every address of any section passing the denials and every layer
    /// for the name. Answers what the guest gets: the answer, or on an inspecting binding the
    /// header and question alone where the answer holds an ECH configuration.
    pub fn dns_answer(
        &self,
        query_message: &[u8],
        query: &Query,
        name: &DomainName,
        answer: Vec<u8>,
        udp: bool,
    ) -> Result<Answered, DnsRefusal> {
        if udp && answer.len() > query.udp_bound() {
            return Err(DnsRefusal::Size);
        }
        let response = dns::parse_response(&answer)?;
        dns::check_answers(query, &response)?;
        let composition = &self.policy.composition;
        let addresses = response.addresses.iter();
        let destinations: Vec<_> = addresses
            .map(|address| self.denials.destination(*address))
            .collect();
        for alias in &dns::alias_chain(&query.question.name, &response.answers)?[1..] {
            // What is no domain name is in no rule.
            let alias = DomainName::parse(alias).ok();
            if alias.is_some_and(|alias| composition.denies_alias_of_answer(&alias, &destinations))
            {
                return Err(DnsRefusal::AliasDenied);
            }
        }
        for destination in &destinations {
            let allowed = !self.denials.set.denies(destination)
                && composition.judge_answer(name, destination).is_allowed();
            if !allowed {
                return Err(DnsRefusal::AnswerDenied);
            }
        }
        if self.policy.inspection && response.ech {
            return Ok(Answered {
                message: dns::withheld(query_message, query, &response),
                addresses: Vec::new(),
            });
        }
        Ok(Answered {
            message: answer,
            addresses: response.addresses,
        })
    }
}

#[cfg(test)]
#[path = "judge.test.rs"]
mod tests;
