//! nf_tables expressions and their attributes, as the kernel's `nf_tables` interface names them.

use crate::nft::netlink::Attrs;

/// A register: 1 to 4 are the 16-byte registers, 8 to 23 the 4-byte ones.
pub type Reg = u32;

/// The verdict register.
pub const REG_VERDICT: Reg = 0;
/// The first 16-byte register.
pub const REG_1: Reg = 1;
/// The second 16-byte register.
pub const REG_2: Reg = 2;

/// The register of the 4-byte unit `index` from the first register, as nft numbers it: a unit
/// that starts a 16-byte register is named by that register.
pub const fn reg32(index: u32) -> Reg {
    if index.is_multiple_of(4) {
        REG_1 + index / 4
    } else {
        8 + index
    }
}

const NFTA_LIST_ELEM: u16 = 1;
/// The object type of a named counter.
pub(crate) const NFT_OBJECT_COUNTER: u32 = 1;

const NFTA_EXPR_NAME: u16 = 1;
const NFTA_EXPR_DATA: u16 = 2;
const NFTA_DATA_VALUE: u16 = 1;
const NFTA_DATA_VERDICT: u16 = 2;
const NFTA_VERDICT_CODE: u16 = 1;
const NFTA_VERDICT_CHAIN: u16 = 2;

/// A verdict.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Verdict {
    /// `accept`.
    Accept,
    /// `drop`.
    Drop,
    /// `return`.
    Return,
    /// `continue`.
    Continue,
    /// `jump <chain>`.
    Jump(String),
    /// `goto <chain>`.
    Goto(String),
}

impl Verdict {
    /// The verdict's code.
    pub fn code(&self) -> i32 {
        match self {
            Verdict::Drop => 0,
            Verdict::Accept => 1,
            Verdict::Continue => -1,
            Verdict::Jump(_) => -3,
            Verdict::Goto(_) => -4,
            Verdict::Return => -5,
        }
    }

    /// The verdict as nft writes it.
    pub fn text(&self) -> String {
        match self {
            Verdict::Accept => "accept".into(),
            Verdict::Drop => "drop".into(),
            Verdict::Return => "return".into(),
            Verdict::Continue => "continue".into(),
            Verdict::Jump(chain) => format!("jump {chain}"),
            Verdict::Goto(chain) => format!("goto {chain}"),
        }
    }

    /// Encodes the verdict as `NFTA_DATA_VERDICT` inside an open data attribute.
    pub fn encode(&self, attrs: &mut Attrs) {
        attrs.begin(NFTA_DATA_VERDICT);
        // The code is a signed 32-bit value carried big-endian.
        attrs.be32(NFTA_VERDICT_CODE, self.code() as u32);
        if let Verdict::Jump(chain) | Verdict::Goto(chain) = self {
            attrs.strz(NFTA_VERDICT_CHAIN, chain);
        }
        attrs.end();
    }
}

/// Encodes a value as `NFTA_DATA_VALUE` inside an open data attribute.
pub fn encode_value(attrs: &mut Attrs, value: &[u8]) {
    attrs.bytes(NFTA_DATA_VALUE, value);
}

/// Where a payload is read from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PayloadBase {
    /// The link layer header.
    Link = 0,
    /// The network header.
    Network = 1,
    /// The transport header.
    Transport = 2,
}

/// A comparison.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CmpOp {
    /// Equal.
    Eq = 0,
    /// Not equal.
    Neq = 1,
}

/// A meta key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MetaKey {
    /// `mark`.
    Mark = 3,
    /// `iif`.
    Iif = 4,
    /// `iifname`.
    IifName = 6,
    /// `oifname`.
    OifName = 7,
    /// `iiftype`.
    IifType = 8,
    /// `skuid`.
    SkUid = 10,
    /// `nfproto`.
    NfProto = 15,
    /// `l4proto`.
    L4Proto = 16,
}

/// A conntrack key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CtKey {
    /// `state`.
    State = 0,
    /// `direction`.
    Direction = 1,
    /// `status`.
    Status = 2,
    /// `mark`.
    Mark = 3,
    /// `zone`.
    Zone = 17,
}

/// A conntrack direction.
pub const CT_ORIGINAL: u8 = 0;
/// The reply direction.
pub const CT_REPLY: u8 = 1;

/// A set an expression names.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum SetRef {
    /// A named set of the table.
    Named(String),
    /// The rule's anonymous set of this index.
    Anonymous(usize),
}

/// A NAT type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NatKind {
    /// Source NAT.
    Snat = 0,
    /// Destination NAT.
    Dnat = 1,
}

/// `NF_NAT_RANGE_MAP_IPS`.
pub const NAT_MAP_IPS: u32 = 1;
/// `NF_NAT_RANGE_PROTO_SPECIFIED`.
pub const NAT_PROTO_SPECIFIED: u32 = 2;
/// `NF_NAT_RANGE_PROTO_RANDOM_FULLY`.
pub const NAT_RANDOM_FULLY: u32 = 16;

/// `NFT_CONNLIMIT_F_INV`: the rule goes on past the count, and not up to it.
const CONNECTIONS_OVER: u32 = 1;

/// `NFPROTO_IPV4`.
pub const NFPROTO_IPV4: u8 = 2;
/// `NFPROTO_IPV6`.
pub const NFPROTO_IPV6: u8 = 10;

/// An expression.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Expr {
    /// Loads a meta key.
    Meta { key: MetaKey, dreg: Reg },
    /// Stores a meta key.
    MetaSet { key: MetaKey, sreg: Reg },
    /// Loads packet bytes.
    Payload {
        base: PayloadBase,
        offset: u32,
        len: u32,
        dreg: Reg,
    },
    /// Writes packet bytes.
    PayloadSet {
        base: PayloadBase,
        offset: u32,
        len: u32,
        sreg: Reg,
    },
    /// Compares a register with data.
    Cmp { op: CmpOp, sreg: Reg, data: Vec<u8> },
    /// `dreg = (sreg & mask) ^ xor`.
    Bitwise {
        sreg: Reg,
        dreg: Reg,
        mask: Vec<u8>,
        xor: Vec<u8>,
    },
    /// Looks a register up in a set, or a map into `dreg`.
    Lookup {
        set: SetRef,
        sreg: Reg,
        dreg: Option<Reg>,
        invert: bool,
    },
    /// Loads a value into a register.
    Immediate { dreg: Reg, data: Vec<u8> },
    /// Sets the verdict.
    Verdict(Verdict),
    /// Loads a conntrack key.
    Ct {
        key: CtKey,
        direction: Option<u8>,
        dreg: Reg,
    },
    /// Stores a conntrack key.
    CtSet {
        key: CtKey,
        direction: Option<u8>,
        sreg: Reg,
    },
    /// Translates an address and port.
    Nat {
        kind: NatKind,
        family: u8,
        addr: Option<Reg>,
        proto: Option<Reg>,
        flags: u32,
    },
    /// Gives a packet that leaves the address of its way out.
    Masquerade { flags: u32 },
    /// Diverts to a local socket.
    Tproxy {
        family: u8,
        addr: Option<Reg>,
        port: Option<Reg>,
    },
    /// A rate limit in packets.
    Limit {
        rate: u64,
        unit_secs: u64,
        burst: u32,
        over: bool,
    },
    /// A count of open connections: the packet's own is counted, and the rule goes on past `most`.
    ConnectionsOver { most: u32 },
    /// Adds the key in a register to a dynamic set, evaluating `expr` on the element. An
    /// `update` also gives an element that is there its whole timeout again.
    Dynset {
        set: String,
        sreg_key: Reg,
        update: bool,
        expr: Option<Box<Expr>>,
    },
    /// Counts the packet in a named counter of the table.
    Counter { name: String },
    /// Forwards to a device.
    Fwd { sreg_dev: Reg },
    /// Checks an IPv6 extension header's presence.
    ExthdrExists { kind: u8, dreg: Reg },
}

impl Expr {
    /// The expression's name.
    pub fn name(&self) -> &'static str {
        match self {
            Expr::Meta { .. } | Expr::MetaSet { .. } => "meta",
            Expr::Payload { .. } | Expr::PayloadSet { .. } => "payload",
            Expr::Cmp { .. } => "cmp",
            Expr::Bitwise { .. } => "bitwise",
            Expr::Lookup { .. } => "lookup",
            Expr::Immediate { .. } | Expr::Verdict(_) => "immediate",
            Expr::Ct { .. } | Expr::CtSet { .. } => "ct",
            Expr::Nat { .. } => "nat",
            Expr::Masquerade { .. } => "masq",
            Expr::ConnectionsOver { .. } => "connlimit",
            Expr::Tproxy { .. } => "tproxy",
            Expr::Limit { .. } => "limit",
            Expr::Dynset { .. } => "dynset",
            Expr::Counter { .. } => "objref",
            Expr::Fwd { .. } => "fwd",
            Expr::ExthdrExists { .. } => "exthdr",
        }
    }

    /// Encodes the expression as one `NFTA_LIST_ELEM` of a rule's expressions. `anonymous`
    /// names the rule's anonymous sets as `(name, id)`.
    pub fn encode(&self, attrs: &mut Attrs, anonymous: &[(String, u32)]) {
        attrs.begin(NFTA_LIST_ELEM);
        attrs.strz(NFTA_EXPR_NAME, self.name());
        attrs.begin(NFTA_EXPR_DATA);
        self.encode_data(attrs, anonymous);
        attrs.end();
        attrs.end();
    }

    /// Encodes the name and the data of an expression that an element or a statement holds inside
    /// an attribute of its own, and that names no anonymous set.
    pub(crate) fn encode_alone(&self, attrs: &mut Attrs) {
        attrs.strz(NFTA_EXPR_NAME, self.name());
        attrs.begin(NFTA_EXPR_DATA);
        self.encode_data(attrs, &[]);
        attrs.end();
    }

    fn encode_data(&self, attrs: &mut Attrs, anonymous: &[(String, u32)]) {
        match self {
            Expr::Meta { key, dreg } => {
                attrs.be32(1, *dreg).be32(2, *key as u32);
            }
            Expr::MetaSet { key, sreg } => {
                attrs.be32(2, *key as u32).be32(3, *sreg);
            }
            Expr::Payload {
                base,
                offset,
                len,
                dreg,
            } => {
                attrs
                    .be32(1, *dreg)
                    .be32(2, *base as u32)
                    .be32(3, *offset)
                    .be32(4, *len);
            }
            Expr::PayloadSet {
                base,
                offset,
                len,
                sreg,
            } => {
                attrs
                    .be32(2, *base as u32)
                    .be32(3, *offset)
                    .be32(4, *len)
                    .be32(5, *sreg)
                    .be32(6, 0)
                    .be32(7, 0)
                    .be32(8, 0);
            }
            Expr::Cmp { op, sreg, data } => {
                attrs.be32(1, *sreg).be32(2, *op as u32);
                attrs.begin(3);
                encode_value(attrs, data);
                attrs.end();
            }
            Expr::Bitwise {
                sreg,
                dreg,
                mask,
                xor,
            } => {
                // The length fits a u32: registers hold at most 64 bytes.
                attrs
                    .be32(1, *sreg)
                    .be32(2, *dreg)
                    .be32(3, mask.len() as u32);
                attrs.begin(4);
                encode_value(attrs, mask);
                attrs.end();
                attrs.begin(5);
                encode_value(attrs, xor);
                attrs.end();
                attrs.be32(6, 0);
            }
            Expr::Lookup {
                set,
                sreg,
                dreg,
                invert,
            } => {
                match set {
                    SetRef::Named(name) => {
                        attrs.strz(1, name);
                    }
                    SetRef::Anonymous(index) => {
                        let (name, id) = anonymous
                            .get(*index)
                            .cloned()
                            .unwrap_or_else(|| (String::from("__set%d"), 0));
                        attrs.strz(1, &name).be32(4, id);
                    }
                }
                attrs.be32(2, *sreg);
                if let Some(dreg) = dreg {
                    attrs.be32(3, *dreg);
                }
                if *invert {
                    attrs.be32(5, 1);
                }
            }
            Expr::Immediate { dreg, data } => {
                attrs.be32(1, *dreg);
                attrs.begin(2);
                encode_value(attrs, data);
                attrs.end();
            }
            Expr::Verdict(verdict) => {
                attrs.be32(1, REG_VERDICT);
                attrs.begin(2);
                verdict.encode(attrs);
                attrs.end();
            }
            Expr::Ct {
                key,
                direction,
                dreg,
            } => {
                attrs.be32(1, *dreg).be32(2, *key as u32);
                if let Some(direction) = direction {
                    attrs.u8(3, *direction);
                }
            }
            Expr::CtSet {
                key,
                direction,
                sreg,
            } => {
                attrs.be32(2, *key as u32);
                if let Some(direction) = direction {
                    attrs.u8(3, *direction);
                }
                attrs.be32(4, *sreg);
            }
            Expr::Nat {
                kind,
                family,
                addr,
                proto,
                flags,
            } => {
                attrs.be32(1, *kind as u32).be32(2, u32::from(*family));
                if let Some(addr) = addr {
                    attrs.be32(3, *addr);
                }
                if let Some(proto) = proto {
                    attrs.be32(5, *proto);
                }
                if *flags != 0 {
                    attrs.be32(7, *flags);
                }
            }
            Expr::Masquerade { flags } => {
                attrs.be32(1, *flags);
            }
            Expr::ConnectionsOver { most } => {
                attrs.be32(1, *most).be32(2, CONNECTIONS_OVER);
            }
            Expr::Tproxy { family, addr, port } => {
                attrs.be32(1, u32::from(*family));
                if let Some(addr) = addr {
                    attrs.be32(2, *addr);
                }
                if let Some(port) = port {
                    attrs.be32(3, *port);
                }
            }
            Expr::Limit {
                rate,
                unit_secs,
                burst,
                over,
            } => {
                attrs
                    .be64(1, *rate)
                    .be64(2, *unit_secs)
                    .be32(3, *burst)
                    .be32(4, 0)
                    .be32(5, u32::from(*over));
            }
            Expr::Dynset {
                set,
                sreg_key,
                update,
                expr,
            } => {
                attrs
                    .strz(1, set)
                    .be32(3, u32::from(*update))
                    .be32(4, *sreg_key);
                if let Some(expr) = expr {
                    attrs.begin(7);
                    expr.encode_alone(attrs);
                    attrs.end();
                }
            }
            Expr::Counter { name } => {
                attrs.be32(1, NFT_OBJECT_COUNTER).strz(2, name);
            }
            Expr::Fwd { sreg_dev } => {
                attrs.be32(1, *sreg_dev);
            }
            Expr::ExthdrExists { kind, dreg } => {
                attrs
                    .be32(1, *dreg)
                    .u8(2, *kind)
                    .be32(3, 0)
                    .be32(4, 1)
                    .be32(5, 1)
                    .be32(6, 0);
            }
        }
    }
}

#[cfg(test)]
#[path = "expr.test.rs"]
mod tests;
