//! The node's policy table, `ar_policy_<node id>`, in the host's own namespace. It is static: the
//! start writes it whole in one transaction and nothing writes it again. It holds what is so for
//! every sandbox: nothing of the hub's reaches the node, nothing of it is forwarded but to the
//! node's trusted selectors, and no egress worker sends to a denied address. A tenant's rules are its worker's to judge, so no create, update or
//! release touches this table, and its cost does not grow with the policies in use.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use agentrun_network_policy::{DirectSelectors, FORWARD_SOURCE, Family};

use crate::deny::{AddressRange, DenySet};
use crate::direct;
use crate::marks::MarkRange;
use crate::names::{HostNames, LOOPBACK};
use crate::nft::build::{AddressSource, PROTO_ICMPV6, PROTO_TCP, PROTO_UDP, RuleBuilder};
use crate::nft::expr::Verdict;
use crate::nft::model::{BaseChain, ChainType, Command, Hook, Rule, TableRef, Transaction};

/// `established,related`.
pub const CT_ESTABLISHED_RELATED: u32 = 0x2 | 0x4;
/// `invalid,untracked`.
pub const CT_INVALID_UNTRACKED: u32 = 0x1 | 0x40;

/// The counter of the packets an egress worker sent to a destination of the deny set: above 0 a
/// worker's verdict was wrong, or a worker of an earlier start serves on under the lists of then.
pub const DENIED_DIALS: &str = "denied_dials";

/// What the policy table is built from.
#[derive(Clone, Debug)]
pub struct PolicyTableSettings {
    /// The node's names.
    pub names: HostNames,
    /// The transit pools: addresses of the hub's inside, which no other interface carries.
    pub pools: Vec<agentrun_network_policy::Cidr>,
    /// The node's deny set.
    pub deny: Arc<DenySet>,
    /// The node's admission marks: what is sent with one is an egress worker's.
    pub marks: MarkRange,
    /// The node's own resolver, which the workers ask wherever it is.
    pub resolver: SocketAddr,
    /// The destinations a guest may reach past its worker: which guest does is the hub's to judge.
    pub direct: DirectSelectors,
}

/// The policy table of one node.
#[derive(Debug)]
pub struct PolicyTable {
    settings: PolicyTableSettings,
    table: TableRef,
}

impl PolicyTable {
    /// The table of `settings`.
    pub fn new(settings: PolicyTableSettings) -> Self {
        let table = TableRef::inet(settings.names.policy_table());
        PolicyTable { settings, table }
    }

    fn rule(&self, chain: &str, rule: Rule) -> Command {
        Command::AddRule {
            table: self.table.clone(),
            chain: chain.into(),
            rule,
        }
    }

    /// The install, one transaction: whatever an earlier start left is deleted, and the table is
    /// written whole.
    pub fn install(&self) -> Transaction {
        let mut tx = Transaction::new();
        let add = || Command::AddTable {
            table: self.table.clone(),
            comment: None,
        };
        tx.push(add());
        tx.push(Command::DeleteTable {
            table: self.table.clone(),
        });
        tx.push(add());
        for (name, hook, priority) in [
            ("input", Hook::Input, -500),
            ("forward", Hook::Forward, -500),
            ("output", Hook::Output, -300),
        ] {
            tx.push(Command::AddChain {
                table: self.table.clone(),
                name: name.into(),
                base: Some(BaseChain::new(ChainType::Filter, hook, priority, false)),
            });
        }
        tx.push(Command::AddChain {
            table: self.table.clone(),
            name: "from_hub".into(),
            base: None,
        });
        if !self.settings.direct.is_empty() {
            let leaves = BaseChain::new(ChainType::Nat, Hook::Postrouting, 100, false);
            for (name, base) in [(direct::DIRECT, None), (direct::LEAVES, Some(leaves))] {
                tx.push(Command::AddChain {
                    table: self.table.clone(),
                    name: name.into(),
                    base,
                });
            }
        }
        tx.push(Command::AddCounter {
            table: self.table.clone(),
            name: DENIED_DIALS.into(),
        });
        let rules = self.input().into_iter();
        for command in rules.chain(self.forward()).chain(self.output()) {
            tx.push(command);
        }
        tx
    }

    /// What reaches the node itself: of the hub's packets the answers to the node's own and IPv6
    /// neighbour discovery, and from no other interface one that names a transit address.
    fn input(&self) -> Vec<Command> {
        let uplink = format!("{}*", self.settings.names.uplink_prefix());
        let discovery = [(135, "nd-neighbor-solicit"), (136, "nd-neighbor-advert")];
        let mut rules = vec![
            (
                "from_hub",
                RuleBuilder::new()
                    .ct_state(CT_ESTABLISHED_RELATED, "established,related")
                    .verdict(Verdict::Accept),
            ),
            (
                "from_hub",
                RuleBuilder::new()
                    .l4proto(PROTO_ICMPV6, true)
                    .icmp_types(true, &discovery, false)
                    .verdict(Verdict::Accept),
            ),
            ("from_hub", RuleBuilder::new().verdict(Verdict::Drop)),
            (
                "input",
                RuleBuilder::new()
                    .iifname(&uplink, true)
                    .verdict(Verdict::Jump("from_hub".into())),
            ),
        ];
        for pool in &self.settings.pools {
            for end in [
                AddressSource::PacketSource,
                AddressSource::PacketDestination,
            ] {
                let range = [AddressRange::of(*pool)];
                let strays = RuleBuilder::new()
                    .iifname(LOOPBACK, false)
                    .address_in(end, pool.family(), &range, true)
                    .verdict(Verdict::Drop);
                rules.push(("input", strays));
            }
        }
        rules
            .into_iter()
            .map(|(chain, rule)| self.rule(chain, rule.build()))
            .collect()
    }

    /// Nothing is forwarded from the hub or to it, since the workers carry what a guest sends: but
    /// for the direct routes, where the node has any.
    fn forward(&self) -> Vec<Command> {
        let uplink = format!("{}*", self.settings.names.uplink_prefix());
        let selectors = &self.settings.direct;
        if selectors.is_empty() {
            let closed = [
                RuleBuilder::new().iifname(&uplink, true),
                RuleBuilder::new().oifname(&uplink, true),
            ];
            let closed = closed.into_iter();
            return closed
                .map(|rule| self.rule("forward", rule.verdict(Verdict::Drop).build()))
                .collect();
        }
        let rules = direct::host_rules(selectors, &uplink, &self.settings.pools).into_iter();
        rules.map(|(chain, rule)| self.rule(chain, rule)).collect()
    }

    /// What an egress worker may not reach whatever it judged: a second line behind its own
    /// verdict, which a fault of the worker does not cross. The first rule is all that the host's
    /// own packets pay. It holds no tenant's rule, and a worker of an older version meets the
    /// deny set of the node's present start here.
    fn output(&self) -> Vec<Command> {
        let settings = &self.settings;
        let mut rules = vec![
            RuleBuilder::new()
                .mark_masked(settings.marks.mask(), settings.marks.prefix(), false)
                .verdict(Verdict::Return),
        ];
        let resolver = settings.resolver;
        if settings.deny.denies(resolver.ip()) {
            let only = AddressRange::one(resolver.ip());
            rules.push(
                RuleBuilder::new()
                    .address_in(AddressSource::PacketDestination, only.family, &[only], true)
                    .l4proto_in(&[PROTO_TCP, PROTO_UDP], true)
                    .destination_port(resolver.port())
                    .verdict(Verdict::Accept),
            );
        }
        for family in [Family::V4, Family::V6] {
            let denied = settings.deny.on_the_wire(family);
            let mut rule = RuleBuilder::new().address_in(
                AddressSource::PacketDestination,
                family,
                &denied,
                true,
            );
            // The servers of live mounts are on loopback. By its source and not by its
            // destination, or a wrong verdict would reach the servers of every sandbox.
            if family == Family::V4 {
                let forwards = [IpAddr::V4(FORWARD_SOURCE)];
                rule = rule.address_not_in_list(AddressSource::PacketSource, family, &forwards);
            }
            rules.push(rule.counted(DENIED_DIALS).verdict(Verdict::Drop));
        }
        let rules = rules.into_iter();
        rules
            .map(|rule| self.rule("output", rule.build()))
            .collect()
    }
}

#[cfg(test)]
#[path = "policy.test.rs"]
mod tests;
