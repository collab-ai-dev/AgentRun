//! A rule builder: each step appends the text nft reads and the expressions nft 1.0.9 sends for
//! it, with the dependencies nft adds (a port match after its protocol, an address match after
//! its family).

use std::net::IpAddr;

use agentrun_network_policy::{Cidr, Family, PortRange};

use crate::deny::AddressRange;
use crate::nft::expr::{
    CT_ORIGINAL, CmpOp, CtKey, Expr, MetaKey, PayloadBase, REG_1, REG_VERDICT, Reg, SetRef, Verdict,
};
use crate::nft::model::{AnonymousSet, DataType, Item, Rule};

/// `IPPROTO_ICMP`.
pub const PROTO_ICMP: u8 = 1;
/// `IPPROTO_TCP`.
pub const PROTO_TCP: u8 = 6;
/// `IPPROTO_UDP`.
pub const PROTO_UDP: u8 = 17;
/// `IPPROTO_ICMPV6`.
pub const PROTO_ICMPV6: u8 = 58;

/// The name nft gives a protocol.
pub fn proto_name(proto: u8) -> &'static str {
    match proto {
        PROTO_ICMP => "icmp",
        PROTO_TCP => "tcp",
        PROTO_UDP => "udp",
        PROTO_ICMPV6 => "ipv6-icmp",
        _ => "unknown",
    }
}

/// An interface name as nft compares it: an exact name with its NUL, a wildcard by its prefix.
fn ifname_bytes(name: &str) -> Vec<u8> {
    match name.strip_suffix('*') {
        Some(prefix) => prefix.as_bytes().to_vec(),
        None => {
            let mut bytes = name.as_bytes().to_vec();
            bytes.push(0);
            bytes
        }
    }
}

/// Address bytes in network order.
pub fn address_bytes(address: IpAddr) -> Vec<u8> {
    match address {
        IpAddr::V4(v4) => v4.octets().to_vec(),
        IpAddr::V6(v6) => v6.octets().to_vec(),
    }
}

/// The `meta nfproto` value and name of a family.
pub fn nfproto(family: Family) -> (u8, &'static str) {
    match family {
        Family::V4 => (2, "ipv4"),
        Family::V6 => (10, "ipv6"),
    }
}

/// The address keyword of a family.
pub fn family_keyword(family: Family) -> &'static str {
    match family {
        Family::V4 => "ip",
        Family::V6 => "ip6",
    }
}

/// Where a destination address is read from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddressSource {
    /// The packet's source address.
    PacketSource,
    /// The packet's destination address.
    PacketDestination,
    /// The connection's original destination.
    CtOriginalDestination,
}

/// A rule under construction.
#[derive(Clone, Debug, Default)]
pub struct RuleBuilder {
    words: Vec<String>,
    exprs: Vec<Expr>,
    sets: Vec<AnonymousSet>,
}

impl RuleBuilder {
    /// An empty rule.
    pub fn new() -> Self {
        RuleBuilder::default()
    }

    /// Appends text.
    pub fn word(mut self, text: impl Into<String>) -> Self {
        self.words.push(text.into());
        self
    }

    /// Appends an expression.
    pub fn expr(mut self, expr: Expr) -> Self {
        self.exprs.push(expr);
        self
    }

    /// Adds an anonymous set; answers its index.
    pub fn anonymous(&mut self, set: AnonymousSet) -> usize {
        self.sets.push(set);
        self.sets.len() - 1
    }

    /// The rule.
    pub fn build(self) -> Rule {
        Rule {
            text: self.words.join(" "),
            exprs: self.exprs,
            sets: self.sets,
        }
    }

    fn load_meta(self, key: MetaKey) -> Self {
        self.expr(Expr::Meta { key, dreg: REG_1 })
    }

    fn cmp(self, op: CmpOp, data: Vec<u8>) -> Self {
        self.expr(Expr::Cmp {
            op,
            sreg: REG_1,
            data,
        })
    }

    /// `iifname "<name>"` or `iifname != "<name>"`; a trailing `*` is a wildcard.
    pub fn iifname(self, name: &str, equal: bool) -> Self {
        self.ifname(MetaKey::IifName, "iifname", name, equal)
    }

    /// `oifname "<name>"` or `oifname != "<name>"`.
    pub fn oifname(self, name: &str, equal: bool) -> Self {
        self.ifname(MetaKey::OifName, "oifname", name, equal)
    }

    fn ifname(self, key: MetaKey, keyword: &str, name: &str, equal: bool) -> Self {
        let op = if equal { CmpOp::Eq } else { CmpOp::Neq };
        let text = if equal {
            format!("{keyword} \"{name}\"")
        } else {
            format!("{keyword} != \"{name}\"")
        };
        self.word(text).load_meta(key).cmp(op, ifname_bytes(name))
    }

    /// `meta nfproto <family>`.
    pub fn nfproto(self, family: Family) -> Self {
        let (value, name) = nfproto(family);
        self.word(format!("meta nfproto {name}"))
            .load_meta(MetaKey::NfProto)
            .cmp(CmpOp::Eq, vec![value])
    }

    /// `meta l4proto <proto>` or `!=`.
    pub fn l4proto(self, proto: u8, equal: bool) -> Self {
        let op = if equal { CmpOp::Eq } else { CmpOp::Neq };
        let text = if equal {
            format!("meta l4proto {}", proto_name(proto))
        } else {
            format!("meta l4proto != {}", proto_name(proto))
        };
        self.word(text)
            .load_meta(MetaKey::L4Proto)
            .cmp(op, vec![proto])
    }

    /// `meta l4proto { <protos> }` or `!= { … }`.
    pub fn l4proto_in(mut self, protos: &[u8], equal: bool) -> Self {
        let names: Vec<&str> = protos.iter().map(|p| proto_name(*p)).collect();
        let index = self.anonymous(AnonymousSet {
            key: vec![DataType::InetProto],
            interval: false,
            items: protos
                .iter()
                .map(|proto| {
                    Item::key(crate::nft::model::Value::new(
                        vec![*proto],
                        proto_name(*proto),
                    ))
                })
                .collect(),
        });
        let text = format!(
            "meta l4proto {}{{ {} }}",
            if equal { "" } else { "!= " },
            names.join(", ")
        );
        self.word(text)
            .load_meta(MetaKey::L4Proto)
            .expr(Expr::Lookup {
                set: SetRef::Anonymous(index),
                sreg: REG_1,
                dreg: None,
                invert: !equal,
            })
    }

    /// `meta mark @<set>` or `meta mark != @<set>`.
    pub fn mark_in(self, set: &str, member: bool) -> Self {
        let text = if member {
            format!("meta mark @{set}")
        } else {
            format!("meta mark != @{set}")
        };
        self.word(text).load_meta(MetaKey::Mark).expr(Expr::Lookup {
            set: SetRef::Named(set.into()),
            sreg: REG_1,
            dreg: None,
            invert: !member,
        })
    }

    /// `ct mark @<set>` or `ct mark != @<set>`.
    pub fn ct_mark_in(self, set: &str, member: bool) -> Self {
        let text = if member {
            format!("ct mark @{set}")
        } else {
            format!("ct mark != @{set}")
        };
        self.word(text)
            .expr(Expr::Ct {
                key: CtKey::Mark,
                direction: None,
                dreg: REG_1,
            })
            .expr(Expr::Lookup {
                set: SetRef::Named(set.into()),
                sreg: REG_1,
                dreg: None,
                invert: !member,
            })
    }

    /// `meta mark <value>`.
    pub fn mark_is(self, mark: u32) -> Self {
        self.word(format!("meta mark {mark:#010x}"))
            .load_meta(MetaKey::Mark)
            .cmp(CmpOp::Eq, mark.to_ne_bytes().to_vec())
    }

    /// `meta mark & <mask> == <value>` or `!=`.
    pub fn mark_masked(self, mask: u32, value: u32, equal: bool) -> Self {
        let op = if equal { CmpOp::Eq } else { CmpOp::Neq };
        self.word(format!(
            "meta mark & {mask:#010x} {} {value:#010x}",
            if equal { "==" } else { "!=" }
        ))
        .load_meta(MetaKey::Mark)
        .expr(Expr::Bitwise {
            sreg: REG_1,
            dreg: REG_1,
            mask: mask.to_ne_bytes().to_vec(),
            xor: vec![0; 4],
        })
        .cmp(op, value.to_ne_bytes().to_vec())
    }

    /// `meta skuid <uid>`.
    pub fn skuid(self, uid: u32) -> Self {
        self.word(format!("meta skuid {uid}"))
            .load_meta(MetaKey::SkUid)
            .cmp(CmpOp::Eq, uid.to_ne_bytes().to_vec())
    }

    /// `ct state <names>`: any of the bits.
    pub fn ct_state(self, bits: u32, names: &str) -> Self {
        self.ct_bits(CtKey::State, "state", bits, names)
    }

    /// `ct status <name>`: the bit is set.
    pub fn ct_status(self, bits: u32, names: &str) -> Self {
        self.ct_bits(CtKey::Status, "status", bits, names)
    }

    fn ct_bits(self, key: CtKey, keyword: &str, bits: u32, names: &str) -> Self {
        self.word(format!("ct {keyword} {names}"))
            .expr(Expr::Ct {
                key,
                direction: None,
                dreg: REG_1,
            })
            .expr(Expr::Bitwise {
                sreg: REG_1,
                dreg: REG_1,
                mask: bits.to_ne_bytes().to_vec(),
                xor: vec![0; 4],
            })
            .cmp(CmpOp::Neq, vec![0; 4])
    }

    /// `ct direction original|reply`.
    pub fn ct_direction(self, direction: u8) -> Self {
        let name = if direction == CT_ORIGINAL {
            "original"
        } else {
            "reply"
        };
        self.word(format!("ct direction {name}"))
            .expr(Expr::Ct {
                key: CtKey::Direction,
                direction: None,
                dreg: REG_1,
            })
            .cmp(CmpOp::Eq, vec![direction])
    }

    /// `ct mark & <bit> != 0` (or `== 0`).
    pub fn ct_mark_bit(self, bit: u32, set: bool) -> Self {
        let op = if set { CmpOp::Neq } else { CmpOp::Eq };
        self.word(format!(
            "ct mark & {bit:#010x} {} 0x00000000",
            if set { "!=" } else { "==" }
        ))
        .expr(Expr::Ct {
            key: CtKey::Mark,
            direction: None,
            dreg: REG_1,
        })
        .expr(Expr::Bitwise {
            sreg: REG_1,
            dreg: REG_1,
            mask: bit.to_ne_bytes().to_vec(),
            xor: vec![0; 4],
        })
        .cmp(op, vec![0; 4])
    }

    /// `ct mark <value>`.
    pub fn ct_mark_is(self, mark: u32) -> Self {
        self.word(format!("ct mark {mark:#010x}"))
            .expr(Expr::Ct {
                key: CtKey::Mark,
                direction: None,
                dreg: REG_1,
            })
            .cmp(CmpOp::Eq, mark.to_ne_bytes().to_vec())
    }

    /// `ct original protocol <proto>`.
    pub fn ct_original_protocol(self, proto: u8) -> Self {
        let name = match proto {
            PROTO_ICMPV6 => "icmpv6",
            other => proto_name(other),
        };
        self.word(format!("ct original protocol {name}"))
            .expr(Expr::Ct {
                key: CtKey::Protocol,
                direction: Some(CT_ORIGINAL),
                dreg: REG_1,
            })
            .cmp(CmpOp::Eq, vec![proto])
    }

    fn load_address(self, source: AddressSource, family: Family) -> Self {
        let len = family.address_len() as u32;
        let expr = match source {
            AddressSource::PacketSource | AddressSource::PacketDestination => Expr::Payload {
                base: PayloadBase::Network,
                offset: payload_offset(family, source == AddressSource::PacketDestination),
                len,
                dreg: REG_1,
            },
            AddressSource::CtOriginalDestination => Expr::Ct {
                key: match family {
                    Family::V4 => CtKey::DstIp,
                    Family::V6 => CtKey::DstIp6,
                },
                direction: Some(CT_ORIGINAL),
                dreg: REG_1,
            },
        };
        self.expr(expr)
    }

    fn address_text(source: AddressSource, family: Family) -> String {
        let keyword = family_keyword(family);
        match source {
            AddressSource::PacketSource => format!("{keyword} saddr"),
            AddressSource::PacketDestination => format!("{keyword} daddr"),
            AddressSource::CtOriginalDestination => format!("ct original {keyword} daddr"),
        }
    }

    /// An address match of one family against networks: a comparison for one network (the bytes
    /// its prefix covers, masked where it ends inside a byte), an anonymous interval set for
    /// several. Preceded by the family's match.
    pub fn address_in(
        self,
        source: AddressSource,
        family: Family,
        ranges: &[AddressRange],
        equal: bool,
    ) -> Self {
        let builder = self.nfproto(family);
        let label = RuleBuilder::address_text(source, family);
        let op = if equal { CmpOp::Eq } else { CmpOp::Neq };
        let neg = if equal { "" } else { "!= " };
        if let [range] = ranges
            && let [cidr] = range.networks()[..]
        {
            return builder.network(source, family, cidr, &label, op, neg);
        }
        let mut builder = builder;
        let items: Vec<Item> = ranges.iter().map(|range| interval_item(*range)).collect();
        let texts: Vec<String> = ranges.iter().map(range_text).collect();
        let index = builder.anonymous(AnonymousSet {
            key: vec![match family {
                Family::V4 => DataType::Ipv4,
                Family::V6 => DataType::Ipv6,
            }],
            interval: true,
            items,
        });
        builder
            .word(format!("{label} {neg}{{ {} }}", texts.join(", ")))
            .load_address(source, family)
            .expr(Expr::Lookup {
                set: SetRef::Anonymous(index),
                sreg: REG_1,
                dreg: None,
                invert: !equal,
            })
    }

    fn network(
        self,
        source: AddressSource,
        family: Family,
        cidr: Cidr,
        label: &str,
        op: CmpOp,
        neg: &str,
    ) -> Self {
        let width = family.width();
        let text = if cidr.prefix() == width {
            format!("{label} {neg}{}", cidr.network())
        } else {
            format!("{label} {neg}{cidr}")
        };
        let bytes = cidr.address_bytes();
        let prefix = usize::from(cidr.prefix());
        let covered = prefix.div_ceil(8);
        let builder = self.word(text);
        if prefix == 0 {
            return builder;
        }
        let ct = source == AddressSource::CtOriginalDestination;
        // A conntrack key loads the whole address; a payload only the bytes the prefix covers.
        let loaded = if ct { bytes.len() } else { covered };
        let builder = if ct {
            builder.load_address(source, family)
        } else {
            builder.expr(Expr::Payload {
                base: PayloadBase::Network,
                offset: payload_offset(family, source == AddressSource::PacketDestination),
                // At most 16.
                len: loaded as u32,
                dreg: REG_1,
            })
        };
        let mut mask = vec![0u8; loaded];
        for (index, byte) in mask.iter_mut().enumerate() {
            let bits = prefix.saturating_sub(index * 8).min(8);
            *byte = if bits == 0 { 0 } else { 0xffu8 << (8 - bits) };
        }
        let value: Vec<u8> = bytes[..loaded]
            .iter()
            .zip(&mask)
            .map(|(byte, mask)| byte & mask)
            .collect();
        let builder = if mask.iter().all(|byte| *byte == 0xff) {
            builder
        } else {
            builder.expr(Expr::Bitwise {
                sreg: REG_1,
                dreg: REG_1,
                mask: mask.clone(),
                xor: vec![0; loaded],
            })
        };
        builder.cmp(op, value)
    }

    /// `ct original proto-dst <ports>`: a comparison for one port, an anonymous interval set
    /// otherwise.
    pub fn ct_original_ports(mut self, ports: &[PortRange]) -> Self {
        let load = Expr::Ct {
            key: CtKey::ProtoDst,
            direction: Some(CT_ORIGINAL),
            dreg: REG_1,
        };
        if let [range] = ports
            && range.first() == range.last()
        {
            return self
                .word(format!("ct original proto-dst {}", range.first()))
                .expr(load)
                .cmp(CmpOp::Eq, range.first().to_be_bytes().to_vec());
        }
        let texts: Vec<String> = ports.iter().map(port_text).collect();
        let index = self.anonymous(AnonymousSet {
            key: vec![DataType::InetService],
            interval: true,
            items: ports
                .iter()
                .map(|range| Item::Range {
                    first: range.first().to_be_bytes().to_vec(),
                    end: range
                        .last()
                        .checked_add(1)
                        .map(|end| end.to_be_bytes().to_vec()),
                    text: port_text(range),
                })
                .collect(),
        });
        self.word(format!("ct original proto-dst {{ {} }}", texts.join(", ")))
            .expr(load)
            .expr(Expr::Lookup {
                set: SetRef::Anonymous(index),
                sreg: REG_1,
                dreg: None,
                invert: false,
            })
    }

    /// `th dport <port>`, behind a match of the protocol.
    pub fn destination_port(self, port: u16) -> Self {
        let load = Expr::Payload {
            base: PayloadBase::Transport,
            offset: 2,
            len: 2,
            dreg: REG_1,
        };
        self.word(format!("th dport {port}"))
            .expr(load)
            .cmp(CmpOp::Eq, port.to_be_bytes().to_vec())
    }

    /// `<family> saddr vmap @<map>` or `daddr`.
    pub fn address_vmap(self, source: AddressSource, family: Family, map: &str) -> Self {
        let label = RuleBuilder::address_text(source, family);
        self.word(format!("{label} vmap @{map}"))
            .load_address(source, family)
            .expr(Expr::Lookup {
                set: SetRef::Named(map.into()),
                sreg: REG_1,
                dreg: Some(REG_VERDICT),
                invert: false,
            })
    }

    /// `<family> saddr @<set>` or `!= @<set>`.
    pub fn address_in_set(
        self,
        source: AddressSource,
        family: Family,
        set: &str,
        member: bool,
    ) -> Self {
        let label = RuleBuilder::address_text(source, family);
        self.word(format!("{label} {}@{set}", if member { "" } else { "!= " }))
            .load_address(source, family)
            .expr(Expr::Lookup {
                set: SetRef::Named(set.into()),
                sreg: REG_1,
                dreg: None,
                invert: !member,
            })
    }

    /// `icmp type …` or `icmpv6 type …`: a comparison for one type, an anonymous set for
    /// several. With `dependency`, preceded by the protocol match nft adds.
    pub fn icmp_types(mut self, v6: bool, types: &[(u8, &str)], dependency: bool) -> Self {
        let proto = if v6 { PROTO_ICMPV6 } else { PROTO_ICMP };
        if dependency {
            self = self.load_meta(MetaKey::L4Proto).cmp(CmpOp::Eq, vec![proto]);
        }
        let keyword = if v6 { "icmpv6 type" } else { "icmp type" };
        let load = Expr::Payload {
            base: PayloadBase::Transport,
            offset: 0,
            len: 1,
            dreg: REG_1,
        };
        if let [(value, name)] = types {
            return self
                .word(format!("{keyword} {name}"))
                .expr(load)
                .cmp(CmpOp::Eq, vec![*value]);
        }
        let names: Vec<&str> = types.iter().map(|(_, name)| *name).collect();
        let index = self.anonymous(AnonymousSet {
            key: vec![if v6 {
                DataType::Icmpv6Type
            } else {
                DataType::IcmpType
            }],
            interval: false,
            items: types
                .iter()
                .map(|(value, name)| Item::key(crate::nft::model::Value::new(vec![*value], *name)))
                .collect(),
        });
        self.word(format!("{keyword} {{ {} }}", names.join(", ")))
            .expr(load)
            .expr(Expr::Lookup {
                set: SetRef::Anonymous(index),
                sreg: REG_1,
                dreg: None,
                invert: false,
            })
    }

    /// `iifname . <family> saddr != @<set>` (or a member).
    pub fn iifname_saddr_in(self, family: Family, set: &str, member: bool) -> Self {
        let keyword = family_keyword(family);
        self.word(format!(
            "iifname . {keyword} saddr {}@{set}",
            if member { "" } else { "!= " }
        ))
        .load_meta(MetaKey::IifName)
        .expr(Expr::Payload {
            base: PayloadBase::Network,
            offset: payload_offset(family, false),
            len: family.address_len() as u32,
            dreg: crate::nft::expr::reg32(4),
        })
        .expr(Expr::Lookup {
            set: SetRef::Named(set.into()),
            sreg: REG_1,
            dreg: None,
            invert: !member,
        })
    }

    /// `<family> saddr != { a, b }` over single addresses: a comparison for one, an anonymous
    /// set for several. Preceded by the family's match.
    pub fn address_not_in_list(
        mut self,
        source: AddressSource,
        family: Family,
        list: &[IpAddr],
    ) -> Self {
        self = self.nfproto(family);
        let label = RuleBuilder::address_text(source, family);
        if let [single] = list {
            return self
                .word(format!("{label} != {single}"))
                .load_address(source, family)
                .cmp(CmpOp::Neq, address_bytes(*single));
        }
        let texts: Vec<String> = list.iter().map(ToString::to_string).collect();
        let index = self.anonymous(AnonymousSet {
            key: vec![match family {
                Family::V4 => DataType::Ipv4,
                Family::V6 => DataType::Ipv6,
            }],
            interval: false,
            items: list
                .iter()
                .map(|address| {
                    Item::key(crate::nft::model::Value::new(
                        address_bytes(*address),
                        address.to_string(),
                    ))
                })
                .collect(),
        });
        self.word(format!("{label} != {{ {} }}", texts.join(", ")))
            .load_address(source, family)
            .expr(Expr::Lookup {
                set: SetRef::Anonymous(index),
                sreg: REG_1,
                dreg: None,
                invert: true,
            })
    }

    /// `add @<set> { <key> limit rate over <rate>/second burst <burst> packets }`, keyed by the
    /// input interface index (`iif`) or the packet mark.
    pub fn limit_over(self, set: &str, key: MetaKey, rate: u64, burst: u32) -> Self {
        let keyword = match key {
            MetaKey::Iif => "iif",
            _ => "meta mark",
        };
        self.word(format!(
            "add @{set} {{ {keyword} limit rate over {rate}/second burst {burst} packets }}"
        ))
        .load_meta(key)
        .expr(Expr::Dynset {
            set: set.into(),
            sreg_key: REG_1,
            update: false,
            expr: Some(Box::new(Expr::Limit {
                rate,
                unit_secs: 1,
                burst,
                over: true,
            })),
        })
    }

    /// `limit rate over <rate>/second burst <burst> packets`: one rate for all that comes here.
    pub fn over(self, rate: u64, burst: u32) -> Self {
        self.word(format!(
            "limit rate over {rate}/second burst {burst} packets"
        ))
        .expr(Expr::Limit {
            rate,
            unit_secs: 1,
            burst,
            over: true,
        })
    }

    /// `update @<set> { iifname }`: the input interface's name stays in the set for its timeout
    /// after the last packet.
    pub fn note_iifname(self, set: &str) -> Self {
        self.word(format!("update @{set} {{ iifname }}"))
            .load_meta(MetaKey::IifName)
            .expr(Expr::Dynset {
                set: set.into(),
                sreg_key: REG_1,
                update: true,
                expr: None,
            })
    }

    /// `counter name "<name>"`: counts the packet in a counter of the table.
    pub fn counted(self, name: &str) -> Self {
        self.word(format!("counter name \"{name}\""))
            .expr(Expr::Counter { name: name.into() })
    }

    /// `meta mark set <key> map @<map>`, or `ct original zone set …` for the zone map.
    pub fn set_from_iifname_map(self, map: &str, zone: bool) -> Self {
        let (text, store) = if zone {
            (
                format!("ct original zone set iifname map @{map}"),
                Expr::CtSet {
                    key: CtKey::Zone,
                    direction: Some(CT_ORIGINAL),
                    sreg: REG_1,
                },
            )
        } else {
            (
                format!("meta mark set iifname map @{map}"),
                Expr::MetaSet {
                    key: MetaKey::Mark,
                    sreg: REG_1,
                },
            )
        };
        self.word(text)
            .load_meta(MetaKey::IifName)
            .expr(Expr::Lookup {
                set: SetRef::Named(map.into()),
                sreg: REG_1,
                dreg: Some(REG_1),
                invert: false,
            })
            .expr(store)
    }

    /// A verdict.
    pub fn verdict(self, verdict: Verdict) -> Self {
        self.word(verdict.text()).expr(Expr::Verdict(verdict))
    }

    /// Loads into a register without text (a part of a statement whose text a later step adds).
    pub fn load(self, expr: Expr) -> Self {
        self.expr(expr)
    }

    /// The register after `n` 4-byte units of the first register.
    pub fn reg(units: u32) -> Reg {
        crate::nft::expr::reg32(units)
    }
}

/// The offset of an address in its network header.
pub const fn payload_offset(family: Family, destination: bool) -> u32 {
    match (family, destination) {
        (Family::V4, false) => 12,
        (Family::V4, true) => 16,
        (Family::V6, false) => 8,
        (Family::V6, true) => 24,
    }
}

/// The element of an interval: its first address and the address after its last.
pub fn interval_item(range: AddressRange) -> Item {
    let bytes = |value: u128| -> Vec<u8> {
        match range.family {
            Family::V4 => (value as u32).to_be_bytes().to_vec(),
            Family::V6 => value.to_be_bytes().to_vec(),
        }
    };
    let max = match range.family {
        Family::V4 => u128::from(u32::MAX),
        Family::V6 => u128::MAX,
    };
    Item::Range {
        first: bytes(range.first),
        end: (range.last < max).then(|| bytes(range.last + 1)),
        text: range_text(&range),
    }
}

/// An interval as nft writes it: a network where it is one, else `first-last`.
pub fn range_text(range: &AddressRange) -> String {
    match range.networks()[..] {
        [cidr] if cidr.prefix() == cidr.family().width() => cidr.network().to_string(),
        [cidr] => cidr.to_string(),
        _ => format!("{}-{}", range.first_address(), range.last_address()),
    }
}

fn port_text(range: &PortRange) -> String {
    if range.first() == range.last() {
        range.first().to_string()
    } else {
        format!("{}-{}", range.first(), range.last())
    }
}

#[cfg(test)]
#[path = "build.test.rs"]
mod tests;
