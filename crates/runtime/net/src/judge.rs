//! Judgments of destinations: the deny set and a sandbox's composition together, over the
//! canonical form of every destination, for a flow, a DNS query name and the addresses a DNS
//! answer gives that name.

use std::net::IpAddr;
use std::sync::Arc;

use agentrun_network_policy::{Composition, DomainName, Flow, FlowTransport, Verdict};

use crate::deny::{DenySet, Destination, Nat64Prefix};

/// The most aliases a DNS answer is followed through.
pub const MAX_ALIASES: usize = 16;

/// The most answer records a DNS answer is judged over.
pub const MAX_ANSWERS: usize = 256;

/// Why a destination is refused, or that it is not.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Judgment {
    /// Allowed.
    Allowed,
    /// The node's deny set holds the destination (or the address it embeds).
    NodeDenied,
    /// An explicit deny of the policy selects it.
    PolicyDenied,
    /// No grant of the policy allows it.
    NotAllowed,
}

impl Judgment {
    /// Whether the judgment allows.
    pub const fn is_allowed(self) -> bool {
        matches!(self, Judgment::Allowed)
    }

    /// The reason a refusal records.
    pub const fn reason(self) -> &'static str {
        match self {
            Judgment::Allowed => "allowed",
            Judgment::NodeDenied => "node_denied",
            Judgment::PolicyDenied => "denied",
            Judgment::NotAllowed => "not_allowed",
        }
    }

    fn of(verdict: Verdict) -> Judgment {
        match verdict {
            Verdict::Allowed => Judgment::Allowed,
            Verdict::Denied => Judgment::PolicyDenied,
            Verdict::NotAllowed => Judgment::NotAllowed,
        }
    }
}

/// One record of a DNS answer, as a parser reads it from the answer section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AnswerRecord {
    /// `owner` is an alias of `target` (CNAME).
    Alias {
        /// The alias.
        owner: DomainName,
        /// The name it stands for.
        target: DomainName,
    },
    /// `owner` has the address (A or AAAA).
    Address {
        /// The name.
        owner: DomainName,
        /// The address.
        address: IpAddr,
    },
}

/// What a DNS answer's judgment decides.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AnswerJudgment {
    /// Every address of the chain passes: the answer reaches the guest.
    Allowed {
        /// The addresses the chain gives the query name.
        addresses: Vec<IpAddr>,
    },
    /// An address is refused: the guest is answered `REFUSED`.
    Refused {
        /// The refused address.
        address: IpAddr,
        /// Why.
        judgment: Judgment,
    },
    /// The chain is longer than the bounds, or loops: the guest is answered `REFUSED`.
    Malformed {
        /// Why.
        reason: &'static str,
    },
}

/// The judge of one binding: the node's deny set, its NAT64 prefixes, and the sandbox's
/// composition.
#[derive(Clone, Debug)]
pub struct DestinationJudge {
    deny: Arc<DenySet>,
    nat64: Arc<[Nat64Prefix]>,
    composition: Arc<Composition>,
}

impl DestinationJudge {
    /// A judge.
    pub fn new(
        deny: Arc<DenySet>,
        nat64: Arc<[Nat64Prefix]>,
        composition: Arc<Composition>,
    ) -> Self {
        DestinationJudge {
            deny,
            nat64,
            composition,
        }
    }

    /// The canonical form of a destination.
    pub fn destination(&self, address: IpAddr) -> Destination {
        Destination::of(address, &self.nat64)
    }

    /// Whether the deny set holds the destination: a deny of either address wins.
    pub fn node_denies(&self, address: IpAddr) -> bool {
        self.deny.denies(&self.destination(address))
    }

    /// Judges a flow: the deny set first, then the composition, where an explicit deny of either
    /// address wins and an allow may match either.
    pub fn judge_flow(
        &self,
        transport: FlowTransport,
        address: IpAddr,
        verified_name: Option<&DomainName>,
    ) -> Judgment {
        if self.node_denies(address) {
            return Judgment::NodeDenied;
        }
        self.either(address, |candidate| {
            let flow = Flow::new(transport, candidate);
            let flow = match verified_name {
                Some(name) => flow.with_verified_name(name),
                None => flow,
            };
            self.composition.judge_flow(&flow)
        })
    }

    /// Judges a DNS query name against every layer, before anything is asked upstream.
    pub fn judge_query(&self, name: &DomainName) -> Judgment {
        Judgment::of(self.composition.judge_query(name))
    }

    /// Judges one answer address as a (name, address) pair.
    pub fn judge_answer(&self, name: &DomainName, address: IpAddr) -> Judgment {
        if self.node_denies(address) {
            return Judgment::NodeDenied;
        }
        self.either(address, |candidate| {
            self.composition.judge_answer(name, candidate)
        })
    }

    /// Judges a DNS answer to `query`: follows its aliases from the query name (at most
    /// [`MAX_ALIASES`], refusing a loop), and judges every address the chain gives as a pair
    /// with the query name. Records of other owners are not followed. More than
    /// [`MAX_ANSWERS`] records refuse the answer.
    pub fn judge_answers(&self, query: &DomainName, records: &[AnswerRecord]) -> AnswerJudgment {
        if records.len() > MAX_ANSWERS {
            return AnswerJudgment::Malformed {
                reason: "too many answer records",
            };
        }
        let mut chain: Vec<&DomainName> = vec![query];
        while let Some(current) = chain.last().copied() {
            let next = records.iter().find_map(|record| match record {
                AnswerRecord::Alias { owner, target } if owner == current => Some(target),
                _ => None,
            });
            let Some(next) = next else { break };
            if chain.contains(&next) {
                return AnswerJudgment::Malformed {
                    reason: "the aliases loop",
                };
            }
            if chain.len() > MAX_ALIASES {
                return AnswerJudgment::Malformed {
                    reason: "too many aliases",
                };
            }
            chain.push(next);
        }
        let mut addresses = Vec::new();
        for record in records {
            if let AnswerRecord::Address { owner, address } = record
                && chain.contains(&owner)
            {
                let judgment = self.judge_answer(query, *address);
                if !judgment.is_allowed() {
                    return AnswerJudgment::Refused {
                        address: *address,
                        judgment,
                    };
                }
                addresses.push(*address);
            }
        }
        AnswerJudgment::Allowed { addresses }
    }

    /// Judges by both addresses of a destination: a deny of either wins; an allow of either
    /// allows.
    fn either(&self, address: IpAddr, judge: impl Fn(IpAddr) -> Verdict) -> Judgment {
        let destination = self.destination(address);
        let verdicts: Vec<Verdict> = destination.addresses().map(judge).collect();
        if verdicts.contains(&Verdict::Denied) {
            Judgment::PolicyDenied
        } else if verdicts.contains(&Verdict::Allowed) {
            Judgment::Allowed
        } else {
            Judgment::NotAllowed
        }
    }
}

/// Checks a network's DNS server against the deny set: a server inside it, by its address or
/// by the address a NAT64 prefix embeds, is refused.
pub fn dns_server_allowed(deny: &DenySet, nat64: &[Nat64Prefix], server: IpAddr) -> bool {
    !deny.denies(&Destination::of(server, nat64))
}

#[cfg(test)]
#[path = "judge.test.rs"]
mod tests;
