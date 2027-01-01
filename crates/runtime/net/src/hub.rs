//! The hub's rulesets: the `inet ar_hub` table that judges every guest frame and the
//! `netdev ar_steer` table that hands each reply to its slot's TAP. No slot has a chain or rule of
//! its own: a slot, a binding and an admission are elements of sets.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use agentrun_network_policy::{Cidr, DirectRoutes, DirectSelectors, Family};
use snafu::ensure;

use crate::deny::AddressRange;
use crate::direct;
use crate::error::{InvalidSettingSnafu, Result};
use crate::ipam::SlotGeneration;
use crate::marks::{AdmissionMark, GenerationMark, LOCAL_DELIVERY, MarkRange};
use crate::names::{HostNames, IfName, STEER, UPLINK_HUB};
use crate::nft::build::{
    AddressSource, PROTO_ICMP, PROTO_ICMPV6, PROTO_TCP, PROTO_UDP, RuleBuilder,
};
use crate::nft::expr::{
    CmpOp, CtKey, Expr, MetaKey, NAT_MAP_IPS, NAT_PROTO_SPECIFIED, NFPROTO_IPV4, NFPROTO_IPV6,
    NatKind, PayloadBase, REG_1, REG_2, SetRef, Verdict,
};
use crate::nft::model::{
    BaseChain, ChainType, Command, DataType, Hook, Item, Rule, SetDecl, TableRef, Transaction,
    Value,
};

/// The MAC every TAP presents as the guest's gateway.
pub const GATEWAY_MAC: [u8; 6] = [0x02, 0x53, 0x42, 0x00, 0x00, 0x01];
/// The guest's MAC.
pub const GUEST_MAC: [u8; 6] = [0x02, 0x53, 0x42, 0x00, 0x00, 0x02];
/// The uplink root end's MAC.
pub const UPLINK_ROOT_MAC: [u8; 6] = [0x02, 0x53, 0x42, 0x00, 0x00, 0x03];
/// The uplink hub end's MAC.
pub const UPLINK_HUB_MAC: [u8; 6] = [0x02, 0x53, 0x42, 0x00, 0x00, 0x04];

/// The hub's IPv4 listener address.
pub const LISTENER4: Ipv4Addr = Ipv4Addr::new(192, 0, 0, 8);
/// The hub's IPv6 listener address.
pub const LISTENER6: Ipv6Addr = Ipv6Addr::new(0x100, 0, 0, 0, 0, 0, 0, 1);

/// The hub's table.
pub const HUB_TABLE: &str = "ar_hub";
/// The steer table.
pub const STEER_TABLE: &str = "ar_steer";

/// The EUI-64 link-local address of a MAC.
pub fn link_local(mac: [u8; 6]) -> Ipv6Addr {
    let mut octets = [0u8; 16];
    octets[0] = 0xfe;
    octets[1] = 0x80;
    octets[8] = mac[0] ^ 0x02;
    octets[9] = mac[1];
    octets[10] = mac[2];
    octets[11] = 0xff;
    octets[12] = 0xfe;
    octets[13] = mac[3];
    octets[14] = mac[4];
    octets[15] = mac[5];
    Ipv6Addr::from(octets)
}

fn mac_text(mac: [u8; 6]) -> String {
    mac.iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(":")
}

/// The guest link of a family: the guest has the first usable address, the gateway the second.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GuestLink {
    /// The guest's address.
    pub guest: IpAddr,
    /// The gateway's address.
    pub gateway: IpAddr,
}

impl GuestLink {
    /// The guest link of a network: an IPv4 /30 or an IPv6 /126. The listener addresses are
    /// refused.
    pub fn of(network: Cidr) -> Result<Self> {
        let expected = match network.family() {
            Family::V4 => 30,
            Family::V6 => 126,
        };
        ensure!(
            network.prefix() == expected,
            InvalidSettingSnafu {
                reason: format!("the guest link {network} is not an IPv4 /30 or an IPv6 /126"),
            }
        );
        ensure!(
            !network.contains(IpAddr::V4(LISTENER4)) && !network.contains(IpAddr::V6(LISTENER6)),
            InvalidSettingSnafu {
                reason: format!("the guest link {network} holds a listener address"),
            }
        );
        let range = AddressRange::of(network);
        let at = |offset: u128| match network.family() {
            // IPv4 bits never exceed 32 bits.
            Family::V4 => IpAddr::V4(Ipv4Addr::from((range.first + offset) as u32)),
            Family::V6 => IpAddr::V6(Ipv6Addr::from(range.first + offset)),
        };
        Ok(GuestLink {
            guest: at(1),
            gateway: at(2),
        })
    }
}

/// The hub's limits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HubLimits {
    /// Fragments a second a TAP may send.
    pub fragments_per_second: u64,
    /// Their burst.
    pub fragment_burst: u32,
    /// ICMP errors a second a generation may receive.
    pub errors_per_second: u64,
    /// Their burst.
    pub error_burst: u32,
    /// New TCP connections a second a TAP may open, and as many new flows of every other
    /// protocol beside them.
    pub flows_per_second: u64,
    /// The burst of each of the two.
    pub flow_burst: u32,
    /// The direct flows a guest holds open at once; none counts them, which takes the kernel's
    /// `nft_connlimit`.
    pub direct_flows: Option<u32>,
    /// Echo requests a second a TAP may send to any address but its gateway's: each wakes the
    /// guest's egress worker.
    pub echoes_per_second: u64,
    /// Their burst.
    pub echo_burst: u32,
    /// Echo requests a second of all TAPs together, and their burst.
    pub all_echoes_per_second: u32,
}

impl Default for HubLimits {
    fn default() -> Self {
        HubLimits {
            fragments_per_second: 1_000,
            fragment_burst: 200,
            errors_per_second: 50,
            error_burst: 20,
            flows_per_second: 500,
            flow_burst: 2_000,
            direct_flows: Some(1_024),
            echoes_per_second: 10,
            echo_burst: 20,
            all_echoes_per_second: 1_000,
        }
    }
}

/// What the hub's tables are built from.
#[derive(Clone, Debug)]
pub struct HubSettings {
    /// The node's names.
    pub names: HostNames,
    /// The IPv4 guest link, where the profile carries IPv4.
    pub ipv4: Option<GuestLink>,
    /// The IPv6 guest link, where the profile carries IPv6.
    pub ipv6: Option<GuestLink>,
    /// The admission mark range.
    pub marks: MarkRange,
    /// The limits.
    pub limits: HubLimits,
    /// The destinations a guest reaches past its worker, where its policy permits them whole.
    pub direct: DirectSelectors,
    /// The node's own addresses, which a guest reaches through its worker alone: what comes of
    /// the hub's uplink to the node itself is dropped.
    pub node_addresses: Vec<IpAddr>,
}

/// A slot's part of the hub's elements.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotElements {
    /// The TAP.
    pub tap: IfName,
    /// The TAP's index in the hub.
    pub index: u32,
    /// The slot's generation.
    pub generation: SlotGeneration,
}

/// The set of the TAPs whose new flows were refused in the last minute.
pub const REFUSED_TAPS: &str = "refused";
/// The counter of the packets that would have opened a TCP connection past the rate.
pub const REFUSED_TCP: &str = "refused_tcp";
/// The counter of the packets that would have opened any other flow past the rate.
pub const REFUSED_DATAGRAMS: &str = "refused_datagrams";

/// The generations whose guest has a rate of its own for new TCP connections, and for new flows of
/// any other protocol: each element holds the rate.
const OWN_RATES: [&str; 2] = ["own_tcp", "own_datagrams"];

/// The seconds of a rate of new flows that may come at once.
const FLOW_BURST_SECS: u32 = 4;

/// What a generation is bound to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Binding {
    /// Whether its flows are inspected.
    pub inspected: bool,
    /// The selectors it reaches past its worker.
    pub direct: DirectRoutes,
}

/// A live binding, as the seal at start writes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LiveBinding {
    /// Its admission, whose gates stay open.
    pub admission: AdmissionMark,
    /// The generation of the slot its run holds.
    pub generation: GenerationMark,
    /// What it is bound to.
    pub binding: Binding,
    /// The new flows a second of its sandbox's own, where it has them.
    pub new_flows_per_sec: Option<u32>,
}

/// The hub's tables.
#[derive(Clone, Debug)]
pub struct HubTables {
    settings: HubSettings,
    hub: TableRef,
    steer: TableRef,
}

/// A base chain's type, hook, priority and whether its policy drops.
type ChainSpec = (ChainType, Hook, i32, bool);

const SLOT_MAPS: [(&str, bool); 12] = [
    ("slot_mark", true),
    ("slot_zone", true),
    ("snat4", true),
    ("snat6", true),
    ("listen_port", true),
    ("intercept_dns", false),
    ("intercept_inspected", false),
    (OWN_RATES[0], false),
    (OWN_RATES[1], false),
    ("guest_open", false),
    ("open", false),
    ("steer", true),
];

impl HubTables {
    /// The tables of `settings`.
    pub fn new(settings: HubSettings) -> Self {
        HubTables {
            settings,
            hub: TableRef::inet(HUB_TABLE),
            steer: TableRef::netdev(STEER_TABLE),
        }
    }

    /// The hub's table.
    pub fn hub(&self) -> &TableRef {
        &self.hub
    }

    /// The steer table.
    pub fn steer(&self) -> &TableRef {
        &self.steer
    }

    fn taps(&self) -> String {
        format!("{}*", self.settings.names.tap_prefix())
    }

    fn rule(&self, chain: &str, rule: Rule) -> Command {
        Command::AddRule {
            table: self.hub.clone(),
            chain: chain.into(),
            rule,
        }
    }

    /// The install, one transaction: chains are added then flushed; sets and maps are only
    /// added, so their elements survive. The permissions of the direct routes do not: a bit stands
    /// for a place in this start's list, and the seal writes them again.
    pub fn install(&self) -> Transaction {
        let mut tx = Transaction::new();
        let hub = self.hub.clone();
        tx.push(Command::AddTable {
            table: hub.clone(),
            comment: None,
        });
        let maps: [SetDecl; 11] = [
            SetDecl::set("guest_open", &[DataType::Mark], "type mark;"),
            SetDecl::set("open", &[DataType::Mark], "type mark;"),
            SetDecl::map(
                "slot_mark",
                &[DataType::IfName],
                DataType::Mark,
                "typeof iifname : meta mark;",
            ),
            SetDecl::map(
                "slot_zone",
                &[DataType::IfName],
                DataType::Zone,
                "typeof iifname : ct zone;",
            ),
            SetDecl::set("intercept_dns", &[DataType::Mark], "type mark;"),
            SetDecl::set("intercept_inspected", &[DataType::Mark], "type mark;"),
            SetDecl::map(
                "snat4",
                &[DataType::Mark],
                DataType::Ipv4,
                "type mark : ipv4_addr;",
            ),
            SetDecl::map(
                "snat6",
                &[DataType::Mark],
                DataType::Ipv6,
                "type mark : ipv6_addr;",
            ),
            SetDecl::map(
                "listen_port",
                &[DataType::Mark],
                DataType::InetService,
                "type mark : inet_service;",
            ),
            dynamic("fragments", DataType::IfIndex, "iface_index"),
            dynamic("errors", DataType::Mark, "mark"),
        ];
        for set in maps {
            tx.push(Command::AddSet {
                table: hub.clone(),
                set,
            });
        }
        tx.push(Command::AddSet {
            table: hub.clone(),
            set: dynamic("solicitations", DataType::IfIndex, "iface_index"),
        });
        tx.push(Command::AddSet {
            table: hub.clone(),
            set: dynamic("echoes", DataType::IfIndex, "iface_index"),
        });
        for (name, key, text) in [
            ("new_tcp", DataType::IfIndex, "iface_index"),
            ("new_datagrams", DataType::IfIndex, "iface_index"),
            (REFUSED_TAPS, DataType::IfName, "ifname"),
        ] {
            tx.push(Command::AddSet {
                table: hub.clone(),
                set: dynamic(name, key, text),
            });
        }
        for name in OWN_RATES {
            tx.push(Command::AddSet {
                table: hub.clone(),
                set: SetDecl {
                    dynamic: Some((DYNAMIC_SIZE, None)),
                    ..SetDecl::set(
                        name,
                        &[DataType::Mark],
                        &format!("type mark; size {DYNAMIC_SIZE}; flags dynamic;"),
                    )
                },
            });
        }
        for name in [REFUSED_TCP, REFUSED_DATAGRAMS] {
            tx.push(Command::AddCounter {
                table: hub.clone(),
                name: name.into(),
            });
        }
        tx.append(self.direct_sets());
        let chains: [(&str, Option<ChainSpec>); 14] = [
            (
                "bounds",
                Some((ChainType::Filter, Hook::Prerouting, -460, false)),
            ),
            (
                "slot",
                Some((ChainType::Filter, Hook::Prerouting, -450, false)),
            ),
            (
                "generation",
                Some((ChainType::Filter, Hook::Prerouting, -150, false)),
            ),
            (
                "datagrams",
                Some((ChainType::Filter, Hook::Prerouting, -149, false)),
            ),
            (
                "local_source",
                Some((ChainType::Nat, Hook::Input, 100, false)),
            ),
            (
                "interception",
                Some((ChainType::Nat, Hook::Prerouting, -100, false)),
            ),
            ("guest_icmp", None),
            ("guest_ping", None),
            ("dns", None),
            ("inspected", None),
            ("input", Some((ChainType::Filter, Hook::Input, 0, true))),
            ("forward", Some((ChainType::Filter, Hook::Forward, 0, true))),
            ("output", Some((ChainType::Filter, Hook::Output, 0, false))),
            (
                "toguest",
                Some((ChainType::Filter, Hook::Postrouting, 300, false)),
            ),
        ];
        for (name, base) in chains {
            tx.push(Command::AddChain {
                table: hub.clone(),
                name: name.into(),
                base: base
                    .map(|(kind, hook, priority, drop)| BaseChain::new(kind, hook, priority, drop)),
            });
            tx.push(Command::FlushChain {
                table: hub.clone(),
                name: name.into(),
            });
        }
        tx.append(self.direct_chains());
        for command in self.rules() {
            tx.push(command);
        }
        tx.append(self.install_steer());
        tx
    }

    /// The permissions of the direct routes, empty, and what counts their flows.
    fn direct_sets(&self) -> Transaction {
        let table = &self.hub;
        let mut commands = Vec::new();
        for name in direct::words(&self.settings.direct) {
            commands.push(Command::AddSet {
                table: table.clone(),
                set: direct::word_map(name),
            });
            commands.push(Command::FlushSet {
                table: table.clone(),
                name: (*name).into(),
                map: true,
            });
        }
        if self.counts_direct_flows() {
            let text = format!("type mark; size {DYNAMIC_SIZE}; flags dynamic;");
            commands.push(Command::AddSet {
                table: table.clone(),
                set: SetDecl {
                    dynamic: Some((DYNAMIC_SIZE, None)),
                    ..SetDecl::set(direct::OPEN_DIRECT, &[DataType::Mark], &text)
                },
            });
            commands.push(Command::AddCounter {
                table: table.clone(),
                name: direct::REFUSED_DIRECT.into(),
            });
        }
        transaction(commands)
    }

    /// The chains of the direct routes, without the rules of an earlier start; where the node has
    /// no such route now, they go.
    fn direct_chains(&self) -> Transaction {
        let source = BaseChain::new(ChainType::Nat, Hook::Postrouting, 100, false);
        let plain = direct::HUB_CHAINS.map(|name| (name, None));
        let chains = || {
            plain
                .iter()
                .cloned()
                .chain([(direct::SOURCE, Some(source.clone()))])
        };
        let mut commands = Vec::new();
        for (name, base) in chains() {
            commands.push(Command::AddChain {
                table: self.hub.clone(),
                name: name.into(),
                base,
            });
            commands.push(Command::FlushChain {
                table: self.hub.clone(),
                name: name.into(),
            });
        }
        if self.settings.direct.is_empty() {
            commands.extend(chains().map(|(name, _)| Command::DeleteChain {
                table: self.hub.clone(),
                name: name.into(),
            }));
        }
        transaction(commands)
    }

    fn counts_direct_flows(&self) -> bool {
        !self.settings.direct.is_empty() && self.settings.limits.direct_flows.is_some()
    }

    fn install_steer(&self) -> Transaction {
        let mut tx = Transaction::new();
        let steer = self.steer.clone();
        tx.push(Command::AddTable {
            table: steer.clone(),
            comment: None,
        });
        tx.push(Command::AddSet {
            table: steer.clone(),
            set: SetDecl::map(
                "steer",
                &[DataType::Mark],
                DataType::IfIndex,
                "type mark : iface_index;",
            ),
        });
        tx.push(Command::AddChain {
            table: steer.clone(),
            name: "egress".into(),
            base: Some(BaseChain {
                device: Some(STEER.into()),
                ..BaseChain::new(ChainType::Filter, Hook::Egress, 0, false)
            }),
        });
        tx.push(Command::FlushChain {
            table: steer.clone(),
            name: "egress".into(),
        });
        let rule = RuleBuilder::new()
            .word(format!("ether saddr set {}", mac_text(GATEWAY_MAC)))
            .expr(Expr::Immediate {
                dreg: REG_1,
                data: GATEWAY_MAC.to_vec(),
            })
            .expr(Expr::PayloadSet {
                base: PayloadBase::Link,
                offset: 6,
                len: 6,
                sreg: REG_1,
            })
            .word(format!("ether daddr set {}", mac_text(GUEST_MAC)))
            .expr(Expr::Immediate {
                dreg: REG_1,
                data: GUEST_MAC.to_vec(),
            })
            .expr(Expr::PayloadSet {
                base: PayloadBase::Link,
                offset: 0,
                len: 6,
                sreg: REG_1,
            })
            .word("fwd to meta mark map @steer")
            .expr(Expr::Meta {
                key: MetaKey::Mark,
                dreg: REG_1,
            })
            .expr(Expr::Lookup {
                set: SetRef::Named("steer".into()),
                sreg: REG_1,
                dreg: Some(REG_1),
                invert: false,
            })
            .expr(Expr::Fwd { sreg_dev: REG_1 })
            .build();
        tx.push(Command::AddRule {
            table: steer,
            chain: "egress".into(),
            rule,
        });
        tx
    }

    fn families(&self) -> Vec<(Family, GuestLink)> {
        self.settings
            .ipv4
            .map(|link| (Family::V4, link))
            .into_iter()
            .chain(self.settings.ipv6.map(|link| (Family::V6, link)))
            .collect()
    }

    fn rules(&self) -> Vec<Command> {
        let t = self.taps();
        let limits = self.settings.limits;
        let mut out = Vec::new();
        // bounds
        out.push(
            self.rule(
                "bounds",
                RuleBuilder::new()
                    .iifname(&t, false)
                    .verdict(Verdict::Return)
                    .build(),
            ),
        );
        out.push(
            self.rule(
                "bounds",
                RuleBuilder::new()
                    .nfproto(Family::V4)
                    .word("ip frag-off & 0x3fff != 0")
                    .expr(Expr::Payload {
                        base: PayloadBase::Network,
                        offset: 6,
                        len: 2,
                        dreg: REG_1,
                    })
                    .expr(Expr::Bitwise {
                        sreg: REG_1,
                        dreg: REG_1,
                        mask: vec![0x3f, 0xff],
                        xor: vec![0, 0],
                    })
                    .expr(Expr::Cmp {
                        op: CmpOp::Neq,
                        sreg: REG_1,
                        data: vec![0, 0],
                    })
                    .limit_over(
                        "fragments",
                        MetaKey::Iif,
                        limits.fragments_per_second,
                        limits.fragment_burst,
                    )
                    .verdict(Verdict::Drop)
                    .build(),
            ),
        );
        out.push(
            self.rule(
                "bounds",
                RuleBuilder::new()
                    .nfproto(Family::V6)
                    .word("exthdr frag exists")
                    .expr(Expr::ExthdrExists {
                        kind: 44,
                        dreg: REG_1,
                    })
                    .expr(Expr::Cmp {
                        op: CmpOp::Eq,
                        sreg: REG_1,
                        data: vec![1],
                    })
                    .limit_over(
                        "fragments",
                        MetaKey::Iif,
                        limits.fragments_per_second,
                        limits.fragment_burst,
                    )
                    .verdict(Verdict::Drop)
                    .build(),
            ),
        );
        // slot
        out.push(
            self.rule(
                "slot",
                RuleBuilder::new()
                    .iifname(&t, false)
                    .verdict(Verdict::Return)
                    .build(),
            ),
        );
        out.push(
            self.rule(
                "slot",
                RuleBuilder::new()
                    .expr(Expr::Meta {
                        key: MetaKey::IifType,
                        dreg: REG_1,
                    })
                    .expr(Expr::Cmp {
                        op: CmpOp::Eq,
                        sreg: REG_1,
                        data: 1u16.to_ne_bytes().to_vec(),
                    })
                    .word(format!("ether saddr != {}", mac_text(GUEST_MAC)))
                    .expr(Expr::Payload {
                        base: PayloadBase::Link,
                        offset: 6,
                        len: 6,
                        dreg: REG_1,
                    })
                    .expr(Expr::Cmp {
                        op: CmpOp::Neq,
                        sreg: REG_1,
                        data: GUEST_MAC.to_vec(),
                    })
                    .verdict(Verdict::Drop)
                    .build(),
            ),
        );
        match self.settings.ipv4 {
            Some(link) => out.push(
                self.rule(
                    "slot",
                    RuleBuilder::new()
                        .address_not_in_list(AddressSource::PacketSource, Family::V4, &[link.guest])
                        .verdict(Verdict::Drop)
                        .build(),
                ),
            ),
            None => out.push(
                self.rule(
                    "slot",
                    RuleBuilder::new()
                        .nfproto(Family::V4)
                        .verdict(Verdict::Drop)
                        .build(),
                ),
            ),
        }
        match self.settings.ipv6 {
            Some(link) => out.push(
                self.rule(
                    "slot",
                    RuleBuilder::new()
                        .address_not_in_list(
                            AddressSource::PacketSource,
                            Family::V6,
                            &[
                                link.guest,
                                IpAddr::V6(link_local(GUEST_MAC)),
                                IpAddr::V6(Ipv6Addr::UNSPECIFIED),
                            ],
                        )
                        .verdict(Verdict::Drop)
                        .build(),
                ),
            ),
            None => out.push(
                self.rule(
                    "slot",
                    RuleBuilder::new()
                        .nfproto(Family::V6)
                        .verdict(Verdict::Drop)
                        .build(),
                ),
            ),
        }
        out.push(
            self.rule(
                "slot",
                RuleBuilder::new()
                    .set_from_iifname_map("slot_mark", false)
                    .build(),
            ),
        );
        out.push(
            self.rule(
                "slot",
                RuleBuilder::new()
                    .set_from_iifname_map("slot_zone", true)
                    .build(),
            ),
        );
        out.push(
            self.rule(
                "slot",
                RuleBuilder::new()
                    .mark_in("guest_open", false)
                    .verdict(Verdict::Drop)
                    .build(),
            ),
        );
        // generation
        for (family, protos) in [
            (Family::V4, [PROTO_TCP, PROTO_UDP, PROTO_ICMP]),
            (Family::V6, [PROTO_TCP, PROTO_UDP, PROTO_ICMPV6]),
        ] {
            out.push(
                self.rule(
                    "generation",
                    RuleBuilder::new()
                        .iifname(&t, true)
                        .nfproto(family)
                        .l4proto_in(&protos, false)
                        .verdict(Verdict::Drop)
                        .build(),
                ),
            );
        }
        out.push(
            self.rule(
                "generation",
                RuleBuilder::new()
                    .iifname(&t, true)
                    .ct_mark_is(0)
                    .word("ct mark set meta mark")
                    .expr(Expr::Meta {
                        key: MetaKey::Mark,
                        dreg: REG_1,
                    })
                    .expr(Expr::CtSet {
                        key: CtKey::Mark,
                        direction: None,
                        sreg: REG_1,
                    })
                    .build(),
            ),
        );
        // datagrams
        out.push(
            self.rule(
                "datagrams",
                RuleBuilder::new()
                    .iifname(&t, false)
                    .verdict(Verdict::Return)
                    .build(),
            ),
        );
        out.push(
            self.rule(
                "datagrams",
                RuleBuilder::new()
                    .l4proto_in(&[PROTO_ICMP, PROTO_ICMPV6], true)
                    .verdict(Verdict::Jump("guest_icmp".into()))
                    .build(),
            ),
        );
        out.push(
            self.rule(
                "datagrams",
                RuleBuilder::new()
                    .l4proto(PROTO_UDP, false)
                    .verdict(Verdict::Return)
                    .build(),
            ),
        );
        for (family, _) in self.families() {
            let listener = listener(family);
            out.push(
                self.rule(
                    "datagrams",
                    RuleBuilder::new()
                        .address_in(
                            AddressSource::PacketDestination,
                            family,
                            &[AddressRange::one(listener)],
                            true,
                        )
                        .verdict(Verdict::Drop)
                        .build(),
                ),
            );
            for set in ["intercept_dns", "intercept_inspected"] {
                out.push(self.rule("datagrams", tproxy_rule(family, set)));
            }
        }
        out.push(self.rule(
            "datagrams",
            RuleBuilder::new().verdict(Verdict::Drop).build(),
        ));
        // guest_icmp: a guest's echo request goes to its egress worker. The gateway's ping goes on, and
        // so does what else the hub answers: the rest is dropped where it would be forwarded.
        for (family, link) in self.families() {
            let to = |address| {
                let destination = AddressSource::PacketDestination;
                RuleBuilder::new().address_in(
                    destination,
                    family,
                    &[AddressRange::one(address)],
                    true,
                )
            };
            let gateway = to(link.gateway).verdict(Verdict::Return);
            out.push(self.rule("guest_icmp", gateway.build()));
            let listener = to(listener(family)).verdict(Verdict::Drop);
            out.push(self.rule("guest_icmp", listener.build()));
            let v6 = family == Family::V6;
            let request = RuleBuilder::new().icmp_types(v6, &[echo_request(v6)], true);
            let ping = request.verdict(Verdict::Jump("guest_ping".into()));
            out.push(self.rule("guest_icmp", ping.build()));
        }
        // guest_ping: the guest's own rate first, so that one above it takes nothing of what all have.
        let guest = RuleBuilder::new().limit_over(
            "echoes",
            MetaKey::Iif,
            limits.echoes_per_second,
            limits.echo_burst,
        );
        out.push(self.rule("guest_ping", guest.verdict(Verdict::Drop).build()));
        let all = limits.all_echoes_per_second;
        let all = RuleBuilder::new().over(u64::from(all), all);
        out.push(self.rule("guest_ping", all.verdict(Verdict::Drop).build()));
        for set in ["intercept_dns", "intercept_inspected"] {
            let delivered = local_delivery(RuleBuilder::new().mark_in(set, true));
            out.push(self.rule("guest_ping", delivered.build()));
        }
        let unserved = RuleBuilder::new().verdict(Verdict::Drop);
        out.push(self.rule("guest_ping", unserved.build()));
        // interception
        out.push(
            self.rule(
                "interception",
                RuleBuilder::new()
                    .iifname(&t, false)
                    .verdict(Verdict::Return)
                    .build(),
            ),
        );
        // A guest's new flows, before anything is made for one: a nat chain sees the first packet
        // of each flow alone, and a packet dropped here leaves no entry. A filter chain would see
        // every packet of a flow nobody answers. TCP has a rate of its own, so a guest that spent
        // it still resolves names. The node's rate is keyed by the interface. A generation with a
        // rate of its own is judged by its element alone, and is looked up by the connection's
        // mark where the flow is no TCP: a datagram's packet mark is that of the local delivery by
        // now.
        for (tcp, own, set, counter) in [
            (true, OWN_RATES[0], "new_tcp", REFUSED_TCP),
            (false, OWN_RATES[1], "new_datagrams", REFUSED_DATAGRAMS),
        ] {
            let of = |own_rate: bool| {
                let rule = RuleBuilder::new().l4proto(PROTO_TCP, tcp);
                match tcp {
                    true => rule.mark_in(own, own_rate),
                    false => rule.ct_mark_in(own, own_rate),
                }
            };
            let refuse = |rule: RuleBuilder| {
                rule.note_iifname(REFUSED_TAPS)
                    .counted(counter)
                    .verdict(Verdict::Drop)
                    .build()
            };
            out.push(self.rule("interception", refuse(of(true))));
            let of_node = of(false).limit_over(
                set,
                MetaKey::Iif,
                self.settings.limits.flows_per_second,
                self.settings.limits.flow_burst,
            );
            out.push(self.rule("interception", refuse(of_node)));
        }
        if !self.settings.direct.is_empty() {
            out.extend(self.direct_rules());
        }
        out.push(
            self.rule(
                "interception",
                RuleBuilder::new()
                    .mark_in("intercept_inspected", true)
                    .verdict(Verdict::Jump("inspected".into()))
                    .build(),
            ),
        );
        out.push(
            self.rule(
                "interception",
                RuleBuilder::new()
                    .mark_in("intercept_dns", true)
                    .verdict(Verdict::Jump("dns".into()))
                    .build(),
            ),
        );
        out.push(
            self.rule(
                "inspected",
                RuleBuilder::new()
                    .verdict(Verdict::Jump("dns".into()))
                    .build(),
            ),
        );
        // dns
        for (family, link) in self.families() {
            out.push(self.rule("dns", dnat_listener_rule(family)));
            out.push(self.rule("dns", echo_rule(family, link.gateway)));
        }
        // local_source
        for (family, _) in self.families() {
            out.push(self.rule("local_source", local_source_rule(&t, family)));
        }
        // input
        out.push(
            self.rule(
                "input",
                RuleBuilder::new()
                    .iifname("lo", true)
                    .verdict(Verdict::Accept)
                    .build(),
            ),
        );
        out.push(
            self.rule(
                "input",
                RuleBuilder::new()
                    .ct_state(crate::policy::CT_ESTABLISHED_RELATED, "established,related")
                    .verdict(Verdict::Accept)
                    .build(),
            ),
        );
        out.push(
            self.rule(
                "input",
                RuleBuilder::new()
                    .iifname(&t, true)
                    .l4proto_in(&[PROTO_UDP, PROTO_ICMP, PROTO_ICMPV6], true)
                    .mark_is(LOCAL_DELIVERY)
                    .verdict(Verdict::Accept)
                    .build(),
            ),
        );
        out.push(
            self.rule(
                "input",
                RuleBuilder::new()
                    .iifname(UPLINK_HUB, true)
                    .icmp_types(
                        true,
                        &[(135, "nd-neighbor-solicit"), (136, "nd-neighbor-advert")],
                        true,
                    )
                    .verdict(Verdict::Accept)
                    .build(),
            ),
        );
        out.push(
            self.rule(
                "input",
                RuleBuilder::new()
                    .iifname(&t, true)
                    .ct_status(0x20, "dnat")
                    .verdict(Verdict::Accept)
                    .build(),
            ),
        );
        if self.settings.ipv6.is_some() {
            out.push(
                self.rule(
                    "input",
                    solicitation(&t)
                        .limit_over("solicitations", MetaKey::Iif, 1, 4)
                        .verdict(Verdict::Drop)
                        .build(),
                ),
            );
            out.push(self.rule("input", solicitation(&t).verdict(Verdict::Accept).build()));
        }
        // forward: nothing passes but what the direct routes do. Every other packet of a guest ends
        // here or in its worker's sockets.
        // output
        if self.settings.ipv6.is_some() {
            out.push(
                self.rule(
                    "output",
                    RuleBuilder::new()
                        .oifname(&t, true)
                        .icmp_types(true, &[(134, "nd-router-advert")], true)
                        .verdict(Verdict::Accept)
                        .build(),
                ),
            );
        }
        out.push(
            self.rule(
                "output",
                RuleBuilder::new()
                    .oifname(&t, true)
                    .verdict(Verdict::Drop)
                    .build(),
            ),
        );
        out.push(
            self.rule(
                "output",
                RuleBuilder::new()
                    .mark_masked(
                        self.settings.marks.mask(),
                        self.settings.marks.prefix(),
                        true,
                    )
                    .mark_in("open", false)
                    .verdict(Verdict::Drop)
                    .build(),
            ),
        );
        // The hub's own answer to an echo request it delivered: the worker sends the real one.
        out.push(
            self.rule(
                "output",
                RuleBuilder::new()
                    .mark_is(LOCAL_DELIVERY)
                    .l4proto_in(&[PROTO_ICMP, PROTO_ICMPV6], true)
                    .verdict(Verdict::Drop)
                    .build(),
            ),
        );
        out.push(
            self.rule(
                "output",
                RuleBuilder::new()
                    .icmp_types(
                        false,
                        &[
                            (3, "destination-unreachable"),
                            (11, "time-exceeded"),
                            (12, "parameter-problem"),
                        ],
                        true,
                    )
                    .limit_over(
                        "errors",
                        MetaKey::Mark,
                        limits.errors_per_second,
                        limits.error_burst,
                    )
                    .verdict(Verdict::Drop)
                    .build(),
            ),
        );
        out.push(
            self.rule(
                "output",
                RuleBuilder::new()
                    .icmp_types(
                        true,
                        &[
                            (1, "destination-unreachable"),
                            (2, "packet-too-big"),
                            (3, "time-exceeded"),
                            (4, "parameter-problem"),
                        ],
                        true,
                    )
                    .limit_over(
                        "errors",
                        MetaKey::Mark,
                        limits.errors_per_second,
                        limits.error_burst,
                    )
                    .verdict(Verdict::Drop)
                    .build(),
            ),
        );
        // toguest
        out.push(
            self.rule(
                "toguest",
                RuleBuilder::new()
                    .oifname(STEER, true)
                    .word("ct mark != 0x00000000")
                    .expr(Expr::Ct {
                        key: CtKey::Mark,
                        direction: None,
                        dreg: REG_1,
                    })
                    .expr(Expr::Cmp {
                        op: CmpOp::Neq,
                        sreg: REG_1,
                        data: vec![0; 4],
                    })
                    .word("meta mark set ct mark")
                    .expr(Expr::Ct {
                        key: CtKey::Mark,
                        direction: None,
                        dreg: REG_1,
                    })
                    .expr(Expr::MetaSet {
                        key: MetaKey::Mark,
                        sreg: REG_1,
                    })
                    .build(),
            ),
        );
        out.push(
            self.rule(
                "toguest",
                RuleBuilder::new()
                    .oifname(STEER, true)
                    .mark_in("guest_open", false)
                    .verdict(Verdict::Drop)
                    .build(),
            ),
        );
        out
    }

    /// The rules of the direct routes. The first is one of `interception`, after the rates of new
    /// flows and before what sends a flow to its worker.
    fn direct_rules(&self) -> Vec<Command> {
        let settings = &self.settings;
        let mut out = vec![self.rule("interception", direct::past_the_worker())];
        for rule in direct::hub_forward(&self.taps()) {
            out.push(self.rule("forward", rule));
        }
        for (family, _) in self.families() {
            out.push(self.rule(direct::SOURCE, direct::hub_source(family)));
        }
        let to_the_node = direct::except(&settings.direct, &settings.node_addresses);
        out.extend(to_the_node.map(|rule| self.rule(direct::DIRECT, rule)));
        let chained = direct::hub_rules(&settings.direct, settings.limits.direct_flows);
        out.extend(
            chained
                .into_iter()
                .map(|(chain, rule)| self.rule(chain, rule)),
        );
        out
    }

    /// The build of a slot: its TAP's mark and zone, its generation's translations, listener
    /// port and steer entry.
    pub fn build_slot(&self, slot: &SlotElements) -> Vec<Command> {
        let mark = slot.generation.mark();
        let mut out = vec![
            Command::AddElements {
                table: self.hub.clone(),
                set: "slot_mark".into(),
                items: vec![Item::entry(tap_value(&slot.tap), Value::mark(mark.get()))],
            },
            Command::AddElements {
                table: self.hub.clone(),
                set: "slot_zone".into(),
                items: vec![Item::entry(
                    tap_value(&slot.tap),
                    zone_value(slot.generation),
                )],
            },
        ];
        out.extend(self.generation_elements(slot));
        out
    }

    fn generation_elements(&self, slot: &SlotElements) -> Vec<Command> {
        let mark = slot.generation.mark();
        let mut out = Vec::new();
        if let Some(v4) = slot.generation.transit_v4 {
            out.push(Command::AddElements {
                table: self.hub.clone(),
                set: "snat4".into(),
                items: vec![Item::entry(
                    Value::mark(mark.get()),
                    Value::new(v4.octets(), v4.to_string()),
                )],
            });
        }
        if let Some(v6) = slot.generation.transit_v6 {
            out.push(Command::AddElements {
                table: self.hub.clone(),
                set: "snat6".into(),
                items: vec![Item::entry(
                    Value::mark(mark.get()),
                    Value::new(v6.octets(), v6.to_string()),
                )],
            });
        }
        let port = slot.generation.listener_port();
        out.push(Command::AddElements {
            table: self.hub.clone(),
            set: "listen_port".into(),
            items: vec![Item::entry(
                Value::mark(mark.get()),
                Value::new(port.to_be_bytes(), port.to_string()),
            )],
        });
        out.push(Command::AddElements {
            table: self.steer.clone(),
            set: "steer".into(),
            items: vec![Item::entry(
                Value::mark(mark.get()),
                Value::new(slot.index.to_ne_bytes(), format!("\"{}\"", slot.tap)),
            )],
        });
        out
    }

    /// One transaction of a slot's build.
    pub fn build(&self, slot: &SlotElements) -> Transaction {
        transaction(self.build_slot(slot))
    }

    /// A binding's elements: its interception, `intercept_inspected` for an inspecting binding and
    /// `intercept_dns` otherwise, and its permissions of the direct routes.
    pub fn bind(&self, generation: GenerationMark, binding: Binding) -> Transaction {
        let mut commands = vec![Command::AddElements {
            table: self.hub.clone(),
            set: interception_of(binding.inspected).into(),
            items: vec![Item::key(Value::mark(generation.get()))],
        }];
        commands.extend(self.permitted(generation, &binding.direct));
        transaction(commands)
    }

    /// The binding of a generation that is bound already: its element moves to the other set where
    /// the new binding inspects and the old one did not, or the other way round, and stays else.
    pub fn rebind(&self, generation: GenerationMark, from: Binding, to: Binding) -> Transaction {
        let mut moved = Transaction::new();
        if from.inspected != to.inspected {
            let mark = Value::mark(generation.get());
            moved.push(self.destroy(interception_of(from.inspected), mark.clone()));
            moved.push(Command::AddElements {
                table: self.hub.clone(),
                set: interception_of(to.inspected).into(),
                items: vec![Item::key(mark)],
            });
        }
        moved.append(self.permit(generation, &to.direct));
        moved
    }

    /// Gives a generation the permissions `routes` and no other, whatever it has: an open flow of
    /// one that goes ends at the guest's next packet.
    pub fn permit(&self, generation: GenerationMark, routes: &DirectRoutes) -> Transaction {
        let mut commands = self.forbid(generation);
        commands.extend(self.permitted(generation, routes));
        transaction(commands)
    }

    fn permitted(&self, generation: GenerationMark, routes: &DirectRoutes) -> Vec<Command> {
        let words = direct::permissions(&self.settings.direct, routes);
        let add = |(set, word): (&str, u32)| Command::AddElements {
            table: self.hub.clone(),
            set: set.into(),
            items: vec![Item::entry(
                Value::mark(generation.get()),
                Value::mark(word),
            )],
        };
        words.filter(|(_, word)| *word != 0).map(add).collect()
    }

    fn forbid(&self, generation: GenerationMark) -> Vec<Command> {
        let words = direct::words(&self.settings.direct).iter();
        let mark = || Value::mark(generation.get());
        words.map(|set| self.destroy(set, mark())).collect()
    }

    fn destroy(&self, set: &str, key: Value) -> Command {
        Command::DestroyElements {
            table: self.hub.clone(),
            set: set.into(),
            items: vec![Item::key(key)],
        }
    }

    fn retire_commands(&self, generation: &SlotGeneration) -> Vec<Command> {
        let mark = Value::mark(generation.mark().get());
        let mut out: Vec<Command> = [
            "intercept_dns",
            "intercept_inspected",
            "guest_open",
            "listen_port",
        ]
        .into_iter()
        .chain(OWN_RATES)
        .map(|set| self.destroy(set, mark.clone()))
        .collect();
        if generation.transit_v4.is_some() {
            out.push(self.destroy("snat4", mark.clone()));
        }
        if generation.transit_v6.is_some() {
            out.push(self.destroy("snat6", mark.clone()));
        }
        out.extend(self.forbid(generation.mark()));
        if self.counts_direct_flows() {
            out.push(self.destroy(direct::OPEN_DIRECT, mark.clone()));
        }
        out.push(Command::DestroyElements {
            table: self.steer.clone(),
            set: "steer".into(),
            items: vec![Item::key(mark)],
        });
        out
    }

    /// The retirement of a generation's elements.
    pub fn retire(&self, generation: &SlotGeneration) -> Transaction {
        transaction(self.retire_commands(generation))
    }

    /// The destroy of a slot: its TAP's mark and zone and its generation's elements, in one
    /// transaction (the TAP goes after it).
    pub fn destroy_slot(&self, slot: &SlotElements) -> Transaction {
        let mut commands = vec![
            self.destroy("slot_mark", tap_value(&slot.tap)),
            self.destroy("slot_zone", tap_value(&slot.tap)),
        ];
        commands.extend(self.retire_commands(&slot.generation));
        transaction(commands)
    }

    /// A recycle: in one transaction the TAP's keys move to the new generation, the new
    /// generation is built, and the old one retires. No key an earlier transaction removed is
    /// added.
    pub fn regenerate(&self, old: &SlotElements, next: &SlotGeneration) -> Transaction {
        let slot = SlotElements {
            tap: old.tap.clone(),
            index: old.index,
            generation: *next,
        };
        let mut commands = vec![
            self.destroy("slot_mark", tap_value(&old.tap)),
            self.destroy("slot_zone", tap_value(&old.tap)),
        ];
        commands.extend(self.build_slot(&slot));
        commands.extend(self.retire_commands(&old.generation));
        transaction(commands)
    }

    /// The elements that hold a generation to `rate` new flows a second, four seconds of them at
    /// once.
    fn own_rate(&self, generation: GenerationMark, rate: u32) -> Vec<Command> {
        let limited = |set: &str| Command::AddElements {
            table: self.hub.clone(),
            set: set.into(),
            items: vec![Item::Limited {
                key: Value::mark(generation.get()),
                rate,
                burst: rate.saturating_mul(FLOW_BURST_SECS),
            }],
        };
        OWN_RATES.map(limited).into()
    }

    /// The hub's open, one batch: the admission's mark in `open` and its generation in
    /// `guest_open`, with the rate of its own that the guest is held to, where it has one.
    pub fn open(
        &self,
        admission: AdmissionMark,
        generation: GenerationMark,
        new_flows_per_sec: Option<u32>,
    ) -> Transaction {
        let mut commands = match new_flows_per_sec {
            Some(rate) => self.own_rate(generation, rate),
            None => Vec::new(),
        };
        commands.extend([
            Command::AddElements {
                table: self.hub.clone(),
                set: "open".into(),
                items: vec![Item::key(Value::mark(admission.get()))],
            },
            Command::AddElements {
                table: self.hub.clone(),
                set: "guest_open".into(),
                items: vec![Item::key(Value::mark(generation.get()))],
            },
        ]);
        transaction(commands)
    }

    /// The hub's close: both elements destroyed, and then the generation's own rate.
    pub fn close(&self, admission: AdmissionMark, generation: GenerationMark) -> Transaction {
        let own = OWN_RATES.map(|set| self.destroy(set, Value::mark(generation.get())));
        let mut commands = vec![
            self.destroy("open", Value::mark(admission.get())),
            self.destroy("guest_open", Value::mark(generation.get())),
        ];
        commands.extend(own);
        transaction(commands)
    }

    /// The close of an admission whose slot no run holds any more: its mark alone, since what is
    /// keyed by the slot's generation went with the slot.
    pub fn close_mark(&self, admission: AdmissionMark) -> Transaction {
        transaction(vec![self.destroy("open", Value::mark(admission.get()))])
    }

    /// The hub's transfer of a live update: the old admission mark destroyed, the new added.
    pub fn transfer(&self, old: AdmissionMark, new: AdmissionMark) -> Transaction {
        transaction(vec![
            self.destroy("open", Value::mark(old.get())),
            Command::AddElements {
                table: self.hub.clone(),
                set: "open".into(),
                items: vec![Item::key(Value::mark(new.get()))],
            },
        ])
    }

    /// The seal at start, one batch: the slot maps, the interception sets, the gates and the rates
    /// of single guests flushed, then the build of every live and stocked slot, and the binding of
    /// every bound one with its rate and its gates, the elements of one set in one command. What a
    /// run left behind that ended meanwhile would be the next one's of its generation: its rate,
    /// and a gate that is open before the policy stands.
    pub fn seal(&self, slots: &[SlotElements], bound: &[LiveBinding]) -> Transaction {
        let mut tx = Transaction::new();
        for (name, map) in SLOT_MAPS {
            let table = if name == "steer" {
                self.steer.clone()
            } else {
                self.hub.clone()
            };
            tx.push(Command::FlushSet {
                table,
                name: name.into(),
                map,
            });
        }
        let builds = slots.iter().flat_map(|slot| self.build_slot(slot));
        let binds = bound.iter().flat_map(|live| {
            let mut commands = self.bind(live.generation, live.binding).commands().to_vec();
            let open = self.open(live.admission, live.generation, live.new_flows_per_sec);
            commands.extend_from_slice(open.commands());
            commands
        });
        for command in join_elements(builds.chain(binds)) {
            tx.push(command);
        }
        tx
    }
}

/// `commands` with the elements added to one set joined into the first command that adds to it:
/// a command's elements share messages, and the kernel acknowledges each message.
fn join_elements(commands: impl IntoIterator<Item = Command>) -> Vec<Command> {
    let mut joined: Vec<Command> = Vec::new();
    for command in commands {
        let Command::AddElements { table, set, items } = command else {
            joined.push(command);
            continue;
        };
        let first = joined.iter_mut().find_map(|earlier| match earlier {
            Command::AddElements {
                table: its_table,
                set: its_set,
                items,
            } if *its_table == table && *its_set == set => Some(items),
            _ => None,
        });
        match first {
            Some(earlier) => earlier.extend(items),
            None => joined.push(Command::AddElements { table, set, items }),
        }
    }
    joined
}

/// The claim table's install, one transaction: the table with its claim as comment, the `open`
/// set and the sets of a live update's evidence, whose elements all survive a later install, the `marks` output chain that drops a mark of the range not in `open`, and the `role`
/// output chain that drops an original-direction packet of the network account without one.
pub fn claim_install(names: &HostNames, claim: &crate::marks::Claim) -> Transaction {
    let table = TableRef::inet(names.claim_table());
    let mut tx = Transaction::new();
    tx.push(Command::AddTable {
        table: table.clone(),
        comment: Some(claim.comment()),
    });
    tx.push(Command::AddSet {
        table: table.clone(),
        set: SetDecl::set("open", &[DataType::Mark], "type mark;"),
    });
    for set in crate::evidence::evidence_sets(&table) {
        tx.push(set);
    }
    for (chain, priority) in [("marks", -300), ("role", -150)] {
        tx.push(Command::AddChain {
            table: table.clone(),
            name: chain.into(),
            base: Some(BaseChain::new(
                ChainType::Filter,
                Hook::Output,
                priority,
                false,
            )),
        });
        tx.push(Command::FlushChain {
            table: table.clone(),
            name: chain.into(),
        });
    }
    let range = claim.range;
    tx.push(Command::AddRule {
        table: table.clone(),
        chain: "marks".into(),
        rule: RuleBuilder::new()
            .mark_masked(range.mask(), range.prefix(), true)
            .mark_in("open", false)
            .verdict(Verdict::Drop)
            .build(),
    });
    tx.push(Command::AddRule {
        table,
        chain: "role".into(),
        rule: RuleBuilder::new()
            .skuid(claim.net_uid)
            .ct_direction(crate::nft::expr::CT_ORIGINAL)
            .mark_masked(range.mask(), range.prefix(), false)
            .verdict(Verdict::Drop)
            .build(),
    });
    tx
}

/// The host gates as the seal at start leaves them, one transaction: those of `open` stand, and
/// every other mark of the claim table's `open` set goes.
pub fn seal_host_gates(names: &HostNames, open: &[AdmissionMark]) -> Transaction {
    let table = TableRef::inet(names.claim_table());
    let mut tx = Transaction::new();
    tx.push(Command::FlushSet {
        table: table.clone(),
        name: "open".into(),
        map: false,
    });
    if !open.is_empty() {
        let item = |mark: &AdmissionMark| Item::key(Value::mark(mark.get()));
        tx.push(Command::AddElements {
            table,
            set: "open".into(),
            items: open.iter().map(item).collect(),
        });
    }
    tx
}

/// The host gate: an admission's mark in the claim table's `open` set, or out of it.
pub fn host_gate(names: &HostNames, mark: AdmissionMark, open: bool) -> Transaction {
    let table = TableRef::inet(names.claim_table());
    let items = vec![Item::key(Value::mark(mark.get()))];
    transaction(vec![if open {
        Command::AddElements {
            table,
            set: "open".into(),
            items,
        }
    } else {
        Command::DestroyElements {
            table,
            set: "open".into(),
            items,
        }
    }])
}

/// The set of the interception of a binding whose policy is `inspected`, or is not.
const fn interception_of(inspected: bool) -> &'static str {
    if inspected {
        "intercept_inspected"
    } else {
        "intercept_dns"
    }
}

fn transaction(commands: Vec<Command>) -> Transaction {
    let mut tx = Transaction::new();
    for command in commands {
        tx.push(command);
    }
    tx
}

/// The most elements of a set whose elements hold an expression.
const DYNAMIC_SIZE: u32 = 65_535;

fn dynamic(name: &str, key: DataType, key_text: &str) -> SetDecl {
    SetDecl {
        dynamic: Some((DYNAMIC_SIZE, Some(60_000))),
        text: format!("type {key_text}; size {DYNAMIC_SIZE}; flags dynamic,timeout; timeout 60s;"),
        ..SetDecl::set(name, &[key], "")
    }
}

fn tap_value(tap: &IfName) -> Value {
    Value::new(tap.key(), format!("\"{tap}\""))
}

fn zone_value(generation: SlotGeneration) -> Value {
    let zone = generation.zone.get();
    Value::new(zone.to_ne_bytes(), zone.to_string())
}

fn listener(family: Family) -> IpAddr {
    match family {
        Family::V4 => IpAddr::V4(LISTENER4),
        Family::V6 => IpAddr::V6(LISTENER6),
    }
}

fn tproxy_rule(family: Family, set: &str) -> Rule {
    let (keyword, nfproto, listener_text) = match family {
        Family::V4 => ("ip", NFPROTO_IPV4, LISTENER4.to_string()),
        Family::V6 => ("ip6", NFPROTO_IPV6, format!("[{LISTENER6}]")),
    };
    let redirected = RuleBuilder::new()
        .nfproto(family)
        .l4proto(PROTO_UDP, true)
        .mark_in(set, true)
        .word(format!(
            "tproxy {keyword} to {listener_text} : meta mark map @listen_port"
        ))
        .expr(Expr::Immediate {
            dreg: REG_1,
            data: crate::nft::build::address_bytes(listener(family)),
        })
        .expr(Expr::Meta {
            key: MetaKey::Mark,
            dreg: REG_2,
        })
        .expr(Expr::Lookup {
            set: SetRef::Named("listen_port".into()),
            sreg: REG_2,
            dreg: Some(REG_2),
            invert: false,
        })
        .expr(Expr::Tproxy {
            family: nfproto,
            addr: Some(REG_1),
            port: Some(REG_2),
        });
    local_delivery(redirected).build()
}

/// `rule` hands its packet to the hub's own stack.
fn local_delivery(rule: RuleBuilder) -> RuleBuilder {
    rule.word(format!("meta mark set {LOCAL_DELIVERY:#010x}"))
        .expr(Expr::Immediate {
            dreg: REG_1,
            data: LOCAL_DELIVERY.to_ne_bytes().to_vec(),
        })
        .expr(Expr::MetaSet {
            key: MetaKey::Mark,
            sreg: REG_1,
        })
        .verdict(Verdict::Accept)
}

/// The type of an echo request, and its name.
fn echo_request(v6: bool) -> (u8, &'static str) {
    (if v6 { 128 } else { 8 }, "echo-request")
}

fn dnat_listener_rule(family: Family) -> Rule {
    let (keyword, nfproto, listener_text) = match family {
        Family::V4 => ("ip", NFPROTO_IPV4, LISTENER4.to_string()),
        Family::V6 => ("ip6", NFPROTO_IPV6, format!("[{LISTENER6}]")),
    };
    RuleBuilder::new()
        .nfproto(family)
        .l4proto(PROTO_TCP, true)
        .word(format!(
            "dnat {keyword} to {listener_text} : meta mark map @listen_port"
        ))
        .expr(Expr::Immediate {
            dreg: REG_1,
            data: crate::nft::build::address_bytes(listener(family)),
        })
        .expr(Expr::Meta {
            key: MetaKey::Mark,
            dreg: REG_2,
        })
        .expr(Expr::Lookup {
            set: SetRef::Named("listen_port".into()),
            sreg: REG_2,
            dreg: Some(REG_2),
            invert: false,
        })
        .expr(Expr::Nat {
            kind: NatKind::Dnat,
            family: nfproto,
            addr: Some(REG_1),
            proto: Some(REG_2),
            flags: NAT_MAP_IPS | NAT_PROTO_SPECIFIED,
        })
        .build()
}

fn echo_rule(family: Family, gateway: IpAddr) -> Rule {
    let (keyword, nfproto, listener_text, v6) = match family {
        Family::V4 => ("ip", NFPROTO_IPV4, LISTENER4.to_string(), false),
        Family::V6 => ("ip6", NFPROTO_IPV6, format!("[{LISTENER6}]"), true),
    };
    RuleBuilder::new()
        .address_in(
            AddressSource::PacketDestination,
            family,
            &[AddressRange::one(gateway)],
            true,
        )
        .icmp_types(v6, &[echo_request(v6)], true)
        .word(format!("dnat {keyword} to {listener_text}"))
        .expr(Expr::Immediate {
            dreg: REG_1,
            data: crate::nft::build::address_bytes(listener(family)),
        })
        .expr(Expr::Nat {
            kind: NatKind::Dnat,
            family: nfproto,
            addr: Some(REG_1),
            proto: None,
            flags: NAT_MAP_IPS,
        })
        .build()
}

/// What the hub's own stack takes of a guest comes from its generation's transit address, by which
/// a reply finds the guest.
fn local_source_rule(taps: &str, family: Family) -> Rule {
    let icmp = match family {
        Family::V4 => PROTO_ICMP,
        Family::V6 => PROTO_ICMPV6,
    };
    RuleBuilder::new()
        .iifname(taps, true)
        .nfproto(family)
        .l4proto_in(&[PROTO_UDP, icmp], true)
        .mark_is(LOCAL_DELIVERY)
        .snat_by_ct_mark(family, false)
        .build()
}

fn solicitation(taps: &str) -> RuleBuilder {
    RuleBuilder::new()
        .iifname(taps, true)
        .nfproto(Family::V6)
        .word("ip6 saddr :: ip6 daddr ff02::2 ip6 hoplimit 255")
        .expr(Expr::Payload {
            base: PayloadBase::Network,
            offset: 8,
            len: 16,
            dreg: REG_1,
        })
        .expr(Expr::Cmp {
            op: CmpOp::Eq,
            sreg: REG_1,
            data: vec![0; 16],
        })
        .expr(Expr::Payload {
            base: PayloadBase::Network,
            offset: 24,
            len: 16,
            dreg: REG_1,
        })
        .expr(Expr::Cmp {
            op: CmpOp::Eq,
            sreg: REG_1,
            data: Ipv6Addr::new(0xff02, 0, 0, 0, 0, 0, 0, 2).octets().to_vec(),
        })
        .expr(Expr::Payload {
            base: PayloadBase::Network,
            offset: 7,
            len: 1,
            dreg: REG_1,
        })
        .expr(Expr::Cmp {
            op: CmpOp::Eq,
            sreg: REG_1,
            data: vec![255],
        })
        .icmp_types(true, &[(133, "nd-router-solicit")], true)
}

#[cfg(test)]
#[path = "hub.test.rs"]
mod tests;
