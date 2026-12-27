//! The judgment of a flow: node-wide address denials before any protocol byte, then the
//! admission's policy by what the flow can prove.
//!
//! | Kind | What it proves | Check |
//! |---|---|---|
//! | DNS | The query name | The name passes every layer; every answer address is judged as a (name, address) pair |
//! | HTTP | One normalized `Host`, agreeing with any absolute URI | Its port equals the original port; trusted resolution includes the original address |
//! | TLS | The ClientHello's server name (the outer one where it offers ECH) | It resolves through the node's resolver to the original address |
//! | Opaque TCP, UDP | The original destination | CIDR and port selectors only |

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentrun_network_policy::{
    Audit, CanonicalPolicy, Cidr, Composition, DenySet, Destination, DomainName, Flow,
    FlowTransport, Nat64Prefix, PolicyDigest, Verdict, canonical_address, parse_list,
};
use agentrun_node_channel::net::v1 as wire;

use crate::admission::FlowRefusal;
use crate::dns::{self, DnsRefusal, Query};
use crate::http1::{HttpClaim, RequestHost};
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
    pub dns_servers: Vec<SocketAddr>,
}

impl Policy {
    /// A policy that allows every flow the denials allow, inspecting, asking the node's
    /// resolver: an unnamed policy.
    pub fn allow_all() -> Self {
        Policy {
            digest: String::new(),
            composition: Composition::default(),
            inspection: true,
            dns_servers: Vec::new(),
        }
    }

    /// The policy of a binding, its components taken from `contents` by digest.
    pub fn from_binding(
        binding: &wire::PolicyBinding,
        contents: &HashMap<String, Arc<CanonicalPolicy>>,
    ) -> Result<Self, String> {
        let find = |digest: &String| {
            contents
                .get(digest)
                .cloned()
                .ok_or_else(|| format!("no prepared content {digest}"))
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
            .collect::<Option<Vec<_>>>()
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
            Denial::Unrecognized => "unrecognized",
            Denial::Flows(FlowRefusal::SandboxFlows) => "sandbox_flows",
            Denial::Flows(FlowRefusal::WorkerFlows) => "worker_flows",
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
        self.address(destination)?;
        verdict(
            self.policy
                .composition
                .judge_flow(&Flow::new(transport, canonical_address(destination))),
        )
    }

    /// An HTTP request: its port is the original port; a name resolves (`resolved`, through
    /// the node's resolver) to the original address, an address literal is it.
    pub fn http(
        &self,
        claim: &HttpClaim,
        original: SocketAddr,
        resolved: &[IpAddr],
    ) -> Result<Option<DomainName>, Denial> {
        self.address(original.ip())?;
        if claim.port != original.port() {
            return Err(Denial::Port);
        }
        let destination = canonical_address(original.ip());
        let transport = FlowTransport::Tcp(original.port());
        match &claim.host {
            RequestHost::Address(address) => {
                if canonical_address(*address) != destination {
                    return Err(Denial::Resolution);
                }
                verdict(
                    self.policy
                        .composition
                        .judge_flow(&Flow::new(transport, destination)),
                )?;
                Ok(None)
            }
            RequestHost::Name(name) => {
                self.named(name, transport, destination, resolved)?;
                Ok(Some(name.clone()))
            }
        }
    }

    /// A TLS flow: its server name resolves to the original address. A hello with no name is
    /// judged by the address alone.
    pub fn tls(
        &self,
        hello: &ClientHello,
        original: SocketAddr,
        resolved: &[IpAddr],
    ) -> Result<Option<DomainName>, Denial> {
        self.address(original.ip())?;
        let destination = canonical_address(original.ip());
        let transport = FlowTransport::Tcp(original.port());
        let Some(server_name) = &hello.server_name else {
            verdict(
                self.policy
                    .composition
                    .judge_flow(&Flow::new(transport, destination)),
            )?;
            return Ok(None);
        };
        let name =
            DomainName::parse(server_name).map_err(|_| Denial::Protocol("tls_server_name"))?;
        self.named(&name, transport, destination, resolved)?;
        Ok(Some(name))
    }

    fn named(
        &self,
        name: &DomainName,
        transport: FlowTransport,
        destination: IpAddr,
        resolved: &[IpAddr],
    ) -> Result<(), Denial> {
        if !resolved
            .iter()
            .any(|address| canonical_address(*address) == destination)
        {
            return Err(Denial::Resolution);
        }
        verdict(
            self.policy
                .composition
                .judge_flow(&Flow::new(transport, destination).with_verified_name(name)),
        )
    }

    /// Whether an established flow, proven by its destination and the name it verified (where
    /// it verified one), still passes: what a live update rechecks of each surviving connection,
    /// with no lookup again.
    pub fn established(
        &self,
        transport: FlowTransport,
        destination: IpAddr,
        name: Option<&DomainName>,
    ) -> Result<(), Denial> {
        self.address(destination)?;
        let destination = canonical_address(destination);
        let flow = Flow::new(transport, destination);
        let flow = match name {
            Some(name) => flow.with_verified_name(name),
            None => flow,
        };
        verdict(self.policy.composition.judge_flow(&flow))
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
    /// question, every address passing the denials and every layer for the name. Answers the
    /// bytes the guest gets: the answer, or on an inspecting binding the header and question
    /// alone where the answer holds an ECH configuration.
    pub fn dns_answer(
        &self,
        query_message: &[u8],
        query: &Query,
        name: &DomainName,
        answer: &[u8],
        udp: bool,
    ) -> Result<Vec<u8>, DnsRefusal> {
        if udp && answer.len() > query.udp_bound() {
            return Err(DnsRefusal::Size);
        }
        let response = dns::parse_response(answer)?;
        dns::check_answers(query, &response)?;
        dns::alias_chain(&query.question.name, &response.answers)?;
        for address in dns::answer_addresses(&response) {
            if self.denials.denies(address) {
                return Err(DnsRefusal::AnswerDenied);
            }
            if !self
                .policy
                .composition
                .judge_answer(name, canonical_address(address))
                .is_allowed()
            {
                return Err(DnsRefusal::AnswerDenied);
            }
        }
        if self.policy.inspection && response.ech {
            return Ok(dns::withheld(query_message, query, &response));
        }
        Ok(answer.to_vec())
    }
}

#[cfg(test)]
#[path = "judge.test.rs"]
mod tests;
