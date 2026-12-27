//! An nf_tables transaction as the statements `nft -f` would read, and the netlink messages that
//! carry it to the kernel.

use std::fmt::Write as _;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::nft::expr::{Expr, NFT_OBJECT_COUNTER, Verdict, encode_value};
use crate::nft::netlink::{
    Attrs, NFNL_SUBSYS_NFTABLES, NLM_F_ACK, NLM_F_APPEND, NLM_F_CREATE, NLM_F_REQUEST, message,
};

/// `NFT_MSG_NEWTABLE`.
pub const MSG_NEWTABLE: u16 = 0;
/// `NFT_MSG_DELTABLE`.
pub const MSG_DELTABLE: u16 = 2;
/// `NFT_MSG_NEWCHAIN`.
pub const MSG_NEWCHAIN: u16 = 3;
/// `NFT_MSG_DELCHAIN`.
pub const MSG_DELCHAIN: u16 = 5;
/// `NFT_MSG_NEWRULE`.
pub const MSG_NEWRULE: u16 = 6;
/// `NFT_MSG_DELRULE`.
pub const MSG_DELRULE: u16 = 8;
/// `NFT_MSG_NEWSET`.
pub const MSG_NEWSET: u16 = 9;
/// `NFT_MSG_NEWSETELEM`.
pub const MSG_NEWSETELEM: u16 = 12;
/// `NFT_MSG_GETSETELEM`.
pub const MSG_GETSETELEM: u16 = 13;
/// `NFT_MSG_DELSETELEM`.
pub const MSG_DELSETELEM: u16 = 14;
/// `NFT_MSG_NEWOBJ`.
pub const MSG_NEWOBJ: u16 = 18;
/// `NFT_MSG_GETOBJ`.
pub const MSG_GETOBJ: u16 = 19;
/// `NFT_MSG_DESTROYCHAIN` (Linux 6.3).
pub const MSG_DESTROYCHAIN: u16 = 27;
/// `NFT_MSG_DESTROYSETELEM` (Linux 6.3).
pub const MSG_DESTROYSETELEM: u16 = 30;

/// The most elements one element message carries.
pub const ELEMENTS_PER_MESSAGE: usize = 256;

const NFTA_TABLE_NAME: u16 = 1;
const NFTA_TABLE_USERDATA: u16 = 6;
const NFTA_CHAIN_TABLE: u16 = 1;
const NFTA_CHAIN_NAME: u16 = 3;
const NFTA_CHAIN_HOOK: u16 = 4;
const NFTA_CHAIN_POLICY: u16 = 5;
const NFTA_CHAIN_TYPE: u16 = 7;
const NFTA_HOOK_HOOKNUM: u16 = 1;
const NFTA_HOOK_PRIORITY: u16 = 2;
const NFTA_HOOK_DEV: u16 = 3;
const NFTA_RULE_TABLE: u16 = 1;
const NFTA_RULE_CHAIN: u16 = 2;
const NFTA_RULE_EXPRESSIONS: u16 = 4;
const NFTA_OBJ_TABLE: u16 = 1;
const NFTA_OBJ_NAME: u16 = 2;
const NFTA_OBJ_TYPE: u16 = 3;
const NFTA_OBJ_DATA: u16 = 4;
const NFTA_COUNTER_BYTES: u16 = 1;
const NFTA_COUNTER_PACKETS: u16 = 2;
const NFTA_SET_TABLE: u16 = 1;
const NFTA_SET_NAME: u16 = 2;
const NFTA_SET_FLAGS: u16 = 3;
const NFTA_SET_KEY_TYPE: u16 = 4;
const NFTA_SET_KEY_LEN: u16 = 5;
const NFTA_SET_DATA_TYPE: u16 = 6;
const NFTA_SET_DATA_LEN: u16 = 7;
const NFTA_SET_DESC: u16 = 9;
const NFTA_SET_ID: u16 = 10;
const NFTA_SET_TIMEOUT: u16 = 11;
const NFTA_SET_USERDATA: u16 = 13;
const NFTA_SET_DESC_SIZE: u16 = 1;
const NFTA_SET_DESC_CONCAT: u16 = 2;
const NFTA_SET_FIELD_LEN: u16 = 1;
const NFTA_LIST_ELEM: u16 = 1;
const NFTA_SET_ELEM_LIST_TABLE: u16 = 1;
const NFTA_SET_ELEM_LIST_SET: u16 = 2;
const NFTA_SET_ELEM_LIST_ELEMENTS: u16 = 3;
const NFTA_SET_ELEM_LIST_SET_ID: u16 = 4;
const NFTA_SET_ELEM_KEY: u16 = 1;
const NFTA_SET_ELEM_DATA: u16 = 2;
const NFTA_SET_ELEM_FLAGS: u16 = 3;
const NFTA_SET_ELEM_USERDATA: u16 = 6;
const NFTA_SET_ELEM_EXPR: u16 = 7;
const NFTA_SET_ELEM_KEY_END: u16 = 10;

const NFT_SET_ANONYMOUS: u32 = 0x1;
const NFT_SET_CONSTANT: u32 = 0x2;
const NFT_SET_INTERVAL: u32 = 0x4;
const NFT_SET_MAP: u32 = 0x8;
const NFT_SET_TIMEOUT: u32 = 0x10;
const NFT_SET_EVAL: u32 = 0x20;
const NFT_SET_CONCAT: u32 = 0x80;
const NFT_SET_ELEM_INTERVAL_END: u32 = 0x1;
const NFT_DATA_VERDICT: u32 = 0xffff_ff00;

const UDATA_TABLE_COMMENT: u8 = 0;
const UDATA_SET_KEYBYTEORDER: u8 = 0;
const UDATA_SET_DATABYTEORDER: u8 = 1;
const UDATA_ELEM_COMMENT: u8 = 0;
const BYTEORDER_HOST: u32 = 1;
const BYTEORDER_BIG: u32 = 2;

/// Set IDs bind a rule to a set made in the same batch; they are unique within the process.
static SET_IDS: AtomicU32 = AtomicU32::new(1);

/// A table's family.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TableFamily {
    /// `inet`.
    Inet,
    /// `netdev`.
    Netdev,
}

impl TableFamily {
    /// The family's `NFPROTO_*` number.
    pub const fn nfproto(self) -> u8 {
        match self {
            TableFamily::Inet => 1,
            TableFamily::Netdev => 5,
        }
    }

    /// The family as nft writes it.
    pub const fn text(self) -> &'static str {
        match self {
            TableFamily::Inet => "inet",
            TableFamily::Netdev => "netdev",
        }
    }
}

/// A table.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TableRef {
    /// Its family.
    pub family: TableFamily,
    /// Its name.
    pub name: String,
}

impl TableRef {
    /// An `inet` table.
    pub fn inet(name: impl Into<String>) -> Self {
        TableRef {
            family: TableFamily::Inet,
            name: name.into(),
        }
    }

    /// A `netdev` table.
    pub fn netdev(name: impl Into<String>) -> Self {
        TableRef {
            family: TableFamily::Netdev,
            name: name.into(),
        }
    }

    fn text(&self) -> String {
        format!("{} {}", self.family.text(), self.name)
    }
}

/// A base chain's hook.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Hook {
    /// `prerouting`.
    Prerouting,
    /// `input`.
    Input,
    /// `forward`.
    Forward,
    /// `output`.
    Output,
    /// `postrouting`.
    Postrouting,
    /// A netdev family's `egress`.
    Egress,
}

impl Hook {
    const fn number(self) -> u32 {
        match self {
            Hook::Prerouting => 0,
            Hook::Input | Hook::Egress => 1,
            Hook::Forward => 2,
            Hook::Output => 3,
            Hook::Postrouting => 4,
        }
    }

    const fn text(self) -> &'static str {
        match self {
            Hook::Prerouting => "prerouting",
            Hook::Input => "input",
            Hook::Forward => "forward",
            Hook::Output => "output",
            Hook::Postrouting => "postrouting",
            Hook::Egress => "egress",
        }
    }
}

/// A base chain's type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChainType {
    /// `filter`.
    Filter,
    /// `nat`.
    Nat,
}

impl ChainType {
    const fn text(self) -> &'static str {
        match self {
            ChainType::Filter => "filter",
            ChainType::Nat => "nat",
        }
    }
}

/// What makes a chain a base chain.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct BaseChain {
    /// Its type.
    pub kind: ChainType,
    /// Its hook.
    pub hook: Hook,
    /// Its priority.
    pub priority: i32,
    /// Whether its policy drops.
    pub drop: bool,
    /// The device of a netdev chain.
    pub device: Option<String>,
}

impl BaseChain {
    /// A base chain.
    pub fn new(kind: ChainType, hook: Hook, priority: i32, drop: bool) -> Self {
        BaseChain {
            kind,
            hook,
            priority,
            drop,
            device: None,
        }
    }
}

/// A datatype of a set's key or data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DataType {
    /// `mark`: 4 bytes, host order.
    Mark,
    /// `ifname`: 16 bytes.
    IfName,
    /// `iface_index`: 4 bytes, host order.
    IfIndex,
    /// `ipv4_addr`.
    Ipv4,
    /// `ipv6_addr`.
    Ipv6,
    /// `inet_service`: 2 bytes, big-endian.
    InetService,
    /// A 16-bit integer, host order (`ct zone`).
    Zone,
    /// `inet_proto`: 1 byte.
    InetProto,
    /// `icmp_type`: 1 byte.
    IcmpType,
    /// `icmpv6_type`: 1 byte.
    Icmpv6Type,
    /// `verdict`, as a map's data.
    Verdict,
}

impl DataType {
    const fn id(self) -> u32 {
        match self {
            DataType::Verdict => 1,
            DataType::Zone => 4,
            DataType::InetProto => 12,
            DataType::IcmpType => 14,
            DataType::Icmpv6Type => 29,
            DataType::Ipv4 => 7,
            DataType::Ipv6 => 8,
            DataType::InetService => 13,
            DataType::Mark => 19,
            DataType::IfIndex => 20,
            DataType::IfName => 41,
        }
    }

    /// The datatype's length in bytes.
    #[allow(clippy::len_without_is_empty)]
    pub const fn len(self) -> u32 {
        match self {
            DataType::Mark | DataType::IfIndex | DataType::Ipv4 => 4,
            DataType::IfName | DataType::Ipv6 => 16,
            DataType::InetService | DataType::Zone => 2,
            DataType::InetProto | DataType::IcmpType | DataType::Icmpv6Type => 1,
            DataType::Verdict => 0,
        }
    }

    const fn byteorder(self) -> u32 {
        match self {
            DataType::Ipv4 | DataType::Ipv6 | DataType::InetService | DataType::InetProto => {
                BYTEORDER_BIG
            }
            _ => BYTEORDER_HOST,
        }
    }
}

/// A named set or map.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SetDecl {
    /// Its name.
    pub name: String,
    /// Its key, one datatype or a concatenation.
    pub key: Vec<DataType>,
    /// Its data, for a map.
    pub data: Option<DataType>,
    /// Whether it holds intervals.
    pub interval: bool,
    /// For a set whose elements hold an expression of their own: its size, and the timeout in
    /// milliseconds of the elements that a rule adds; none where they stay until removed.
    pub dynamic: Option<(u32, Option<u64>)>,
    /// The declaration as nft reads it, between the braces (`type mark;`).
    pub text: String,
}

impl SetDecl {
    /// A set of `key`, declared as `text`.
    pub fn set(name: &str, key: &[DataType], text: &str) -> Self {
        SetDecl {
            name: name.into(),
            key: key.to_vec(),
            data: None,
            interval: false,
            dynamic: None,
            text: text.into(),
        }
    }

    /// A map of `key` to `data`, declared as `text`.
    pub fn map(name: &str, key: &[DataType], data: DataType, text: &str) -> Self {
        SetDecl {
            data: Some(data),
            ..SetDecl::set(name, key, text)
        }
    }

    fn is_map(&self) -> bool {
        self.data.is_some()
    }
}

/// A value with the text nft writes for it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Value {
    /// The bytes the kernel holds.
    pub bytes: Vec<u8>,
    /// The text.
    pub text: String,
}

impl Value {
    /// A value.
    pub fn new(bytes: impl Into<Vec<u8>>, text: impl Into<String>) -> Self {
        Value {
            bytes: bytes.into(),
            text: text.into(),
        }
    }

    /// A mark: host order, written in hexadecimal.
    pub fn mark(mark: u32) -> Self {
        Value::new(mark.to_ne_bytes(), format!("{mark:#010x}"))
    }
}

/// A map element's data.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ElementData {
    /// A value.
    Value(Value),
    /// A verdict.
    Verdict(Verdict),
}

/// An element of a set or map.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Item {
    /// One key, with its data for a map and an optional comment.
    Key {
        /// The key.
        key: Value,
        /// The data, for a map.
        data: Option<ElementData>,
        /// A comment.
        comment: Option<String>,
    },
    /// One key of a dynamic set, with a rate of its own: a lookup that finds the key goes on only
    /// for a packet past the rate. Adding a key that is there changes nothing, its rate neither.
    Limited {
        /// The key.
        key: Value,
        /// The packets a second.
        rate: u32,
        /// The packets at once.
        burst: u32,
    },
    /// An interval of a one-field interval set: its first value, and the value after its last
    /// (`None` where it ends at the largest value).
    Range {
        /// The first value.
        first: Vec<u8>,
        /// The value after the last.
        end: Option<Vec<u8>>,
        /// The interval as nft writes it.
        text: String,
    },
    /// An interval of a concatenated interval set: its first and last values, inclusive.
    ConcatRange {
        /// The first value.
        first: Vec<u8>,
        /// The last value.
        last: Vec<u8>,
        /// The interval as nft writes it.
        text: String,
    },
}

impl Item {
    /// A key with no data.
    pub fn key(key: Value) -> Self {
        Item::Key {
            key,
            data: None,
            comment: None,
        }
    }

    /// A map element.
    pub fn entry(key: Value, data: ElementData) -> Self {
        Item::Key {
            key,
            data: Some(data),
            comment: None,
        }
    }

    fn text(&self) -> String {
        match self {
            Item::Key { key, data, comment } => {
                let mut text = key.text.clone();
                if let Some(comment) = comment {
                    let _ = write!(text, " comment \"{comment}\"");
                }
                match data {
                    Some(ElementData::Value(value)) => format!("{text} : {}", value.text),
                    Some(ElementData::Verdict(verdict)) => format!("{text} : {}", verdict.text()),
                    None => text,
                }
            }
            Item::Limited { key, rate, burst } => format!(
                "{} limit rate over {rate}/second burst {burst} packets",
                key.text
            ),
            Item::Range { text, .. } | Item::ConcatRange { text, .. } => text.clone(),
        }
    }

    fn encode(&self, attrs: &mut Attrs) {
        match self {
            Item::Key { key, data, comment } => {
                attrs.begin(NFTA_LIST_ELEM);
                attrs.begin(NFTA_SET_ELEM_KEY);
                encode_value(attrs, &key.bytes);
                attrs.end();
                match data {
                    Some(ElementData::Value(value)) => {
                        attrs.begin(NFTA_SET_ELEM_DATA);
                        encode_value(attrs, &value.bytes);
                        attrs.end();
                    }
                    Some(ElementData::Verdict(verdict)) => {
                        attrs.begin(NFTA_SET_ELEM_DATA);
                        verdict.encode(attrs);
                        attrs.end();
                    }
                    None => {}
                }
                if let Some(comment) = comment {
                    attrs.bytes(
                        NFTA_SET_ELEM_USERDATA,
                        &udata_strz(UDATA_ELEM_COMMENT, comment),
                    );
                }
                attrs.end();
            }
            Item::Limited { key, rate, burst } => {
                attrs.begin(NFTA_LIST_ELEM);
                attrs.begin(NFTA_SET_ELEM_KEY);
                encode_value(attrs, &key.bytes);
                attrs.end();
                attrs.begin(NFTA_SET_ELEM_EXPR);
                let limit = Expr::Limit {
                    rate: u64::from(*rate),
                    unit_secs: 1,
                    burst: *burst,
                    over: true,
                };
                limit.encode_alone(attrs);
                attrs.end();
                attrs.end();
            }
            Item::Range { first, end, .. } => {
                attrs.begin(NFTA_LIST_ELEM);
                attrs.begin(NFTA_SET_ELEM_KEY);
                encode_value(attrs, first);
                attrs.end();
                attrs.end();
                if let Some(end) = end {
                    attrs.begin(NFTA_LIST_ELEM);
                    attrs.begin(NFTA_SET_ELEM_KEY);
                    encode_value(attrs, end);
                    attrs.end();
                    attrs.be32(NFTA_SET_ELEM_FLAGS, NFT_SET_ELEM_INTERVAL_END);
                    attrs.end();
                }
            }
            Item::ConcatRange { first, last, .. } => {
                attrs.begin(NFTA_LIST_ELEM);
                attrs.begin(NFTA_SET_ELEM_KEY);
                encode_value(attrs, first);
                attrs.end();
                attrs.begin(NFTA_SET_ELEM_KEY_END);
                encode_value(attrs, last);
                attrs.end();
                attrs.end();
            }
        }
    }
}

fn udata_strz(kind: u8, text: &str) -> Vec<u8> {
    // nft bounds a comment to 128 bytes; the node's comments are shorter.
    let bytes = text.as_bytes();
    let len = (bytes.len() + 1).min(255);
    let mut out = Vec::with_capacity(len + 2);
    out.push(kind);
    // At most 255 by the bound above.
    out.push(len as u8);
    out.extend_from_slice(&bytes[..len - 1]);
    out.push(0);
    out
}

fn udata_u32(out: &mut Vec<u8>, kind: u8, value: u32) {
    out.push(kind);
    out.push(4);
    out.extend_from_slice(&value.to_ne_bytes());
}

/// A set a rule declares inline: constant and anonymous.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct AnonymousSet {
    /// Its key.
    pub key: Vec<DataType>,
    /// Whether it holds intervals.
    pub interval: bool,
    /// Its elements.
    pub items: Vec<Item>,
}

/// A rule: its text and its expressions, with the anonymous sets they name by index.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Rule {
    /// The rule as nft reads it.
    pub text: String,
    /// The expressions.
    pub exprs: Vec<Expr>,
    /// The anonymous sets.
    pub sets: Vec<AnonymousSet>,
}

/// One statement of a transaction.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Command {
    /// `add table`, with an optional comment.
    AddTable {
        /// The table.
        table: TableRef,
        /// Its comment.
        comment: Option<String>,
    },
    /// `delete table`.
    DeleteTable {
        /// The table.
        table: TableRef,
    },
    /// `add chain`: a base chain where `base` is set.
    AddChain {
        /// The table.
        table: TableRef,
        /// The chain.
        name: String,
        /// Its hook, for a base chain.
        base: Option<BaseChain>,
    },
    /// `flush chain`.
    FlushChain {
        /// The table.
        table: TableRef,
        /// The chain.
        name: String,
    },
    /// `delete chain`: refused where an element or rule still jumps to it.
    DeleteChain {
        /// The table.
        table: TableRef,
        /// The chain.
        name: String,
    },
    /// `destroy chain`: an absent chain is no error.
    DestroyChain {
        /// The table.
        table: TableRef,
        /// The chain.
        name: String,
    },
    /// `add counter`: a counter that is there keeps what it counted.
    AddCounter {
        /// The table.
        table: TableRef,
        /// The counter.
        name: String,
    },
    /// `add set` or `add map`.
    AddSet {
        /// The table.
        table: TableRef,
        /// The set.
        set: SetDecl,
    },
    /// `flush set` or `flush map`.
    FlushSet {
        /// The table.
        table: TableRef,
        /// The set.
        name: String,
        /// Whether it is a map.
        map: bool,
    },
    /// `add element`.
    AddElements {
        /// The table.
        table: TableRef,
        /// The set.
        set: String,
        /// The elements.
        items: Vec<Item>,
    },
    /// `destroy element`: an absent element is no error.
    DestroyElements {
        /// The table.
        table: TableRef,
        /// The set.
        set: String,
        /// The elements, by key.
        items: Vec<Item>,
    },
    /// `add rule`.
    AddRule {
        /// The table.
        table: TableRef,
        /// The chain.
        chain: String,
        /// The rule.
        rule: Rule,
    },
}

impl Command {
    /// The statement as `nft -f` reads it.
    pub fn render(&self) -> String {
        match self {
            Command::AddTable { table, comment } => match comment {
                Some(comment) => format!("add table {} {{ comment \"{comment}\"; }}", table.text()),
                None => format!("add table {}", table.text()),
            },
            Command::DeleteTable { table } => format!("delete table {}", table.text()),
            Command::AddChain { table, name, base } => match base {
                None => format!("add chain {} {name}", table.text()),
                Some(base) => {
                    let device = base
                        .device
                        .as_ref()
                        .map(|device| format!(" device \"{device}\""))
                        .unwrap_or_default();
                    format!(
                        "add chain {} {name} {{ type {} hook {}{device} priority {}; policy {}; }}",
                        table.text(),
                        base.kind.text(),
                        base.hook.text(),
                        base.priority,
                        if base.drop { "drop" } else { "accept" }
                    )
                }
            },
            Command::FlushChain { table, name } => format!("flush chain {} {name}", table.text()),
            Command::DeleteChain { table, name } => format!("delete chain {} {name}", table.text()),
            Command::DestroyChain { table, name } => {
                format!("destroy chain {} {name}", table.text())
            }
            Command::AddCounter { table, name } => format!("add counter {} {name}", table.text()),
            Command::AddSet { table, set } => format!(
                "add {} {} {} {{ {} }}",
                if set.is_map() { "map" } else { "set" },
                table.text(),
                set.name,
                set.text
            ),
            Command::FlushSet { table, name, map } => format!(
                "flush {} {} {name}",
                if *map { "map" } else { "set" },
                table.text()
            ),
            Command::AddElements { table, set, items } => {
                format!(
                    "add element {} {set} {{ {} }}",
                    table.text(),
                    items_text(items)
                )
            }
            Command::DestroyElements { table, set, items } => format!(
                "destroy element {} {set} {{ {} }}",
                table.text(),
                items_text(items)
            ),
            Command::AddRule { table, chain, rule } => {
                format!("add rule {} {chain} {}", table.text(), rule.text)
            }
        }
    }

    /// The command's messages, each with sequence number 0: the sender numbers them.
    pub fn encode(&self, out: &mut Vec<Vec<u8>>) {
        let create = NLM_F_REQUEST | NLM_F_ACK | NLM_F_CREATE;
        let plain = NLM_F_REQUEST | NLM_F_ACK;
        match self {
            Command::AddTable { table, comment } => {
                let mut attrs = Attrs::new();
                attrs.strz(NFTA_TABLE_NAME, &table.name);
                if let Some(comment) = comment {
                    attrs.bytes(
                        NFTA_TABLE_USERDATA,
                        &udata_strz(UDATA_TABLE_COMMENT, comment),
                    );
                }
                out.push(nft(MSG_NEWTABLE, create, table.family, &attrs));
            }
            Command::DeleteTable { table } => {
                let mut attrs = Attrs::new();
                attrs.strz(NFTA_TABLE_NAME, &table.name);
                out.push(nft(MSG_DELTABLE, plain, table.family, &attrs));
            }
            Command::AddChain { table, name, base } => {
                let mut attrs = Attrs::new();
                attrs.strz(NFTA_CHAIN_TABLE, &table.name);
                attrs.strz(NFTA_CHAIN_NAME, name);
                if let Some(base) = base {
                    attrs.begin(NFTA_CHAIN_HOOK);
                    attrs.be32(NFTA_HOOK_HOOKNUM, base.hook.number());
                    // The priority is a signed 32-bit value carried big-endian.
                    attrs.be32(NFTA_HOOK_PRIORITY, base.priority as u32);
                    if let Some(device) = &base.device {
                        attrs.strz(NFTA_HOOK_DEV, device);
                    }
                    attrs.end();
                    attrs.be32(NFTA_CHAIN_POLICY, u32::from(!base.drop));
                    attrs.strz(NFTA_CHAIN_TYPE, base.kind.text());
                }
                out.push(nft(MSG_NEWCHAIN, create, table.family, &attrs));
            }
            Command::FlushChain { table, name } => {
                let mut attrs = Attrs::new();
                attrs.strz(NFTA_RULE_TABLE, &table.name);
                attrs.strz(NFTA_RULE_CHAIN, name);
                out.push(nft(MSG_DELRULE, plain, table.family, &attrs));
            }
            Command::DeleteChain { table, name } | Command::DestroyChain { table, name } => {
                let mut attrs = Attrs::new();
                attrs.strz(NFTA_CHAIN_TABLE, &table.name);
                attrs.strz(NFTA_CHAIN_NAME, name);
                let kind = if matches!(self, Command::DeleteChain { .. }) {
                    MSG_DELCHAIN
                } else {
                    MSG_DESTROYCHAIN
                };
                out.push(nft(kind, plain, table.family, &attrs));
            }
            Command::AddCounter { table, name } => {
                let mut attrs = Attrs::new();
                attrs.strz(NFTA_OBJ_TABLE, &table.name);
                attrs.strz(NFTA_OBJ_NAME, name);
                attrs.be32(NFTA_OBJ_TYPE, NFT_OBJECT_COUNTER);
                attrs.begin(NFTA_OBJ_DATA);
                attrs.be64(NFTA_COUNTER_BYTES, 0);
                attrs.be64(NFTA_COUNTER_PACKETS, 0);
                attrs.end();
                out.push(nft(MSG_NEWOBJ, create, table.family, &attrs));
            }
            Command::AddSet { table, set } => {
                out.push(encode_set(table, set, None));
            }
            Command::FlushSet { table, name, .. } => {
                let mut attrs = Attrs::new();
                attrs.strz(NFTA_SET_ELEM_LIST_TABLE, &table.name);
                attrs.strz(NFTA_SET_ELEM_LIST_SET, name);
                out.push(nft(MSG_DELSETELEM, plain, table.family, &attrs));
            }
            Command::AddElements { table, set, items } => {
                encode_elements(out, MSG_NEWSETELEM, table, set, None, items);
            }
            Command::DestroyElements { table, set, items } => {
                encode_elements(out, MSG_DESTROYSETELEM, table, set, None, items);
            }
            Command::AddRule { table, chain, rule } => {
                let mut anonymous = Vec::with_capacity(rule.sets.len());
                for anon in &rule.sets {
                    let id = SET_IDS.fetch_add(1, Ordering::Relaxed);
                    let name = "__set%d".to_string();
                    let decl = SetDecl {
                        name: name.clone(),
                        key: anon.key.clone(),
                        data: None,
                        interval: anon.interval,
                        dynamic: None,
                        text: String::new(),
                    };
                    out.push(encode_set(table, &decl, Some(id)));
                    let mut items = Vec::with_capacity(anon.items.len() + 1);
                    if anon.interval
                        && let Some(Item::Range { first, .. }) = anon.items.first()
                        && first.iter().any(|b| *b != 0)
                    {
                        // nft opens an interval set with the end of the empty range below its
                        // first interval.
                        items.push(zero_end(first.len()));
                    }
                    items.extend(anon.items.iter().cloned());
                    encode_elements(out, MSG_NEWSETELEM, table, &name, Some(id), &items);
                    anonymous.push((name, id));
                }
                let mut attrs = Attrs::new();
                attrs.strz(NFTA_RULE_TABLE, &table.name);
                attrs.strz(NFTA_RULE_CHAIN, chain);
                attrs.begin(NFTA_RULE_EXPRESSIONS);
                for expr in &rule.exprs {
                    expr.encode(&mut attrs, &anonymous);
                }
                attrs.end();
                out.push(nft(
                    MSG_NEWRULE,
                    create | NLM_F_APPEND,
                    table.family,
                    &attrs,
                ));
            }
        }
    }
}

/// The end element of the empty range below an interval set's first interval.
fn zero_end(len: usize) -> Item {
    Item::Range {
        first: Vec::new(),
        end: Some(vec![0; len]),
        text: String::new(),
    }
}

fn items_text(items: &[Item]) -> String {
    items.iter().map(Item::text).collect::<Vec<_>>().join(", ")
}

fn nft(kind: u16, flags: u16, family: TableFamily, attrs: &Attrs) -> Vec<u8> {
    message(
        NFNL_SUBSYS_NFTABLES,
        kind,
        flags,
        0,
        family.nfproto(),
        0,
        &attrs.clone().into_bytes(),
    )
}

fn encode_set(table: &TableRef, set: &SetDecl, anonymous_id: Option<u32>) -> Vec<u8> {
    let concat = set.key.len() > 1;
    let mut flags = 0;
    if anonymous_id.is_some() {
        flags |= NFT_SET_ANONYMOUS | NFT_SET_CONSTANT;
    }
    if set.interval {
        flags |= NFT_SET_INTERVAL;
    }
    if set.is_map() {
        flags |= NFT_SET_MAP;
    }
    if concat {
        flags |= NFT_SET_CONCAT;
    }
    if let Some((_, timeout_ms)) = set.dynamic {
        flags |= NFT_SET_EVAL;
        if timeout_ms.is_some() {
            flags |= NFT_SET_TIMEOUT;
        }
    }
    let key_type = set
        .key
        .iter()
        .fold(0u32, |acc, field| (acc << 6) | field.id());
    let key_len: u32 = set
        .key
        .iter()
        .map(|field| field.len().div_ceil(4) * 4)
        .sum();
    let key_len = if concat {
        key_len
    } else {
        set.key.first().map_or(0, |field| field.len())
    };
    let mut attrs = Attrs::new();
    attrs.strz(NFTA_SET_TABLE, &table.name);
    attrs.strz(NFTA_SET_NAME, &set.name);
    attrs.be32(NFTA_SET_FLAGS, flags);
    attrs.be32(NFTA_SET_KEY_TYPE, key_type);
    attrs.be32(NFTA_SET_KEY_LEN, key_len);
    if let Some(data) = set.data {
        if data == DataType::Verdict {
            attrs.be32(NFTA_SET_DATA_TYPE, NFT_DATA_VERDICT);
        } else {
            attrs.be32(NFTA_SET_DATA_TYPE, data.id());
            attrs.be32(NFTA_SET_DATA_LEN, data.len());
        }
    }
    if let Some((_, Some(timeout_ms))) = set.dynamic {
        attrs.be64(NFTA_SET_TIMEOUT, timeout_ms);
    }
    if set.dynamic.is_some() || concat {
        attrs.begin(NFTA_SET_DESC);
        if let Some((size, _)) = set.dynamic {
            attrs.be32(NFTA_SET_DESC_SIZE, size);
        }
        if concat {
            attrs.begin(NFTA_SET_DESC_CONCAT);
            for field in &set.key {
                attrs.begin(NFTA_LIST_ELEM);
                attrs.be32(NFTA_SET_FIELD_LEN, field.len());
                attrs.end();
            }
            attrs.end();
        }
        attrs.end();
    }
    // The kernel refuses a new set without an ID, named or anonymous; IDs come from one
    // counter of the process, so no batch holds two sets of one ID.
    let id = anonymous_id.unwrap_or_else(|| SET_IDS.fetch_add(1, Ordering::Relaxed));
    attrs.be32(NFTA_SET_ID, id);
    let mut udata = Vec::new();
    let key_order = set
        .key
        .first()
        .map_or(BYTEORDER_HOST, |field| field.byteorder());
    udata_u32(&mut udata, UDATA_SET_KEYBYTEORDER, key_order);
    if let Some(data) = set.data
        && data != DataType::Verdict
    {
        udata_u32(&mut udata, UDATA_SET_DATABYTEORDER, data.byteorder());
    }
    attrs.bytes(NFTA_SET_USERDATA, &udata);
    let flags = NLM_F_REQUEST | NLM_F_ACK | NLM_F_CREATE;
    nft(MSG_NEWSET, flags, table.family, &attrs)
}

fn encode_elements(
    out: &mut Vec<Vec<u8>>,
    kind: u16,
    table: &TableRef,
    set: &str,
    set_id: Option<u32>,
    items: &[Item],
) {
    let flags = if kind == MSG_NEWSETELEM {
        NLM_F_REQUEST | NLM_F_ACK | NLM_F_CREATE
    } else {
        NLM_F_REQUEST | NLM_F_ACK
    };
    for chunk in items.chunks(ELEMENTS_PER_MESSAGE) {
        let mut attrs = Attrs::new();
        attrs.strz(NFTA_SET_ELEM_LIST_TABLE, &table.name);
        attrs.strz(NFTA_SET_ELEM_LIST_SET, set);
        if let Some(id) = set_id {
            attrs.be32(NFTA_SET_ELEM_LIST_SET_ID, id);
        }
        attrs.begin(NFTA_SET_ELEM_LIST_ELEMENTS);
        for item in chunk {
            encode_item(item, &mut attrs);
        }
        attrs.end();
        out.push(nft(kind, flags, table.family, &attrs));
    }
}

fn encode_item(item: &Item, attrs: &mut Attrs) {
    match item {
        // The end of the empty range below an interval set's first interval.
        Item::Range {
            first,
            end: Some(end),
            ..
        } if first.is_empty() => {
            attrs.begin(NFTA_LIST_ELEM);
            attrs.begin(NFTA_SET_ELEM_KEY);
            encode_value(attrs, end);
            attrs.end();
            attrs.be32(NFTA_SET_ELEM_FLAGS, NFT_SET_ELEM_INTERVAL_END);
            attrs.end();
        }
        _ => item.encode(attrs),
    }
}

/// A transaction: statements the kernel applies or refuses whole.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Transaction {
    commands: Vec<Command>,
}

impl Transaction {
    /// An empty transaction.
    pub fn new() -> Self {
        Transaction::default()
    }

    /// Appends a statement.
    pub fn push(&mut self, command: Command) -> &mut Self {
        self.commands.push(command);
        self
    }

    /// Appends the statements of another transaction.
    pub fn append(&mut self, other: Transaction) -> &mut Self {
        self.commands.extend(other.commands);
        self
    }

    /// The statements.
    pub fn commands(&self) -> &[Command] {
        &self.commands
    }

    /// Whether it holds no statement.
    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }

    /// The transaction as `nft -f` reads it, one statement a line.
    pub fn render(&self) -> String {
        let mut out = String::new();
        for command in &self.commands {
            out.push_str(&command.render());
            out.push('\n');
        }
        out
    }

    /// The transaction's messages, unnumbered.
    pub fn encode(&self) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        for command in &self.commands {
            command.encode(&mut out);
        }
        out
    }
}

/// One element an elements dump answered: its key's bytes and its comment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DumpedElement {
    /// The key's bytes.
    pub key: Vec<u8>,
    /// The element's comment, where it has one.
    pub comment: Option<String>,
}

/// The dump request of the elements of `set` in `table`, numbered `sequence`.
pub fn elements_request(table: &TableRef, set: &str, sequence: u32) -> Vec<u8> {
    let mut attrs = Attrs::new();
    attrs.strz(NFTA_SET_ELEM_LIST_TABLE, &table.name);
    attrs.strz(NFTA_SET_ELEM_LIST_SET, set);
    let mut out = nft(
        MSG_GETSETELEM,
        NLM_F_REQUEST | crate::nft::netlink::NLM_F_DUMP,
        table.family,
        &attrs,
    );
    crate::nft::netlink::set_sequence(&mut out, sequence);
    out
}

/// The request of the one element of `set` in `table` whose key is `key`, numbered `sequence`:
/// the kernel looks it up and lists nothing.
pub fn element_request(table: &TableRef, set: &str, key: &[u8], sequence: u32) -> Vec<u8> {
    let mut attrs = Attrs::new();
    attrs.strz(NFTA_SET_ELEM_LIST_TABLE, &table.name);
    attrs.strz(NFTA_SET_ELEM_LIST_SET, set);
    attrs.begin(NFTA_SET_ELEM_LIST_ELEMENTS);
    attrs.begin(NFTA_LIST_ELEM);
    attrs.begin(NFTA_SET_ELEM_KEY);
    attrs.bytes(1, key);
    attrs.end();
    attrs.end();
    attrs.end();
    let mut out = nft(MSG_GETSETELEM, NLM_F_REQUEST, table.family, &attrs);
    crate::nft::netlink::set_sequence(&mut out, sequence);
    out
}

/// The elements one answer of an elements dump carries, from its payload (the netfilter
/// header, then the attributes); `None` where it does not parse.
pub fn parse_elements(payload: &[u8]) -> Option<Vec<DumpedElement>> {
    use crate::nft::netlink::{attrs, find};
    let top = attrs(payload.get(4..)?)?;
    let Some(list) = find(&top, NFTA_SET_ELEM_LIST_ELEMENTS) else {
        return Some(Vec::new());
    };
    let mut out = Vec::new();
    for element in attrs(list.value)? {
        if element.kind != NFTA_LIST_ELEM {
            continue;
        }
        let fields = attrs(element.value)?;
        let Some(key) = find(&fields, NFTA_SET_ELEM_KEY) else {
            continue;
        };
        let value = find(&attrs(key.value)?, 1)?;
        let comment =
            find(&fields, NFTA_SET_ELEM_USERDATA).and_then(|udata| comment_of(udata.value));
        out.push(DumpedElement {
            key: value.value.to_vec(),
            comment,
        });
    }
    Some(out)
}

/// The dump request of the named counters of `table`, numbered `sequence`.
pub fn counters_request(table: &TableRef, sequence: u32) -> Vec<u8> {
    let mut attrs = Attrs::new();
    attrs.strz(NFTA_OBJ_TABLE, &table.name);
    attrs.be32(NFTA_OBJ_TYPE, NFT_OBJECT_COUNTER);
    let mut out = nft(
        MSG_GETOBJ,
        NLM_F_REQUEST | crate::nft::netlink::NLM_F_DUMP,
        table.family,
        &attrs,
    );
    crate::nft::netlink::set_sequence(&mut out, sequence);
    out
}

/// A counter's name and the packets it counted, from the payload of one answer to
/// [`counters_request`].
pub fn parse_counter(payload: &[u8]) -> Option<(String, u64)> {
    use crate::nft::netlink::{attrs, find};
    let top = attrs(payload.get(4..)?)?;
    let name = find(&top, NFTA_OBJ_NAME)?.str()?.to_owned();
    let data = attrs(find(&top, NFTA_OBJ_DATA)?.value)?;
    Some((name, find(&data, NFTA_COUNTER_PACKETS)?.be64()?))
}

/// The comment of an element's user data: type-length-value records, the comment's type 0.
fn comment_of(mut udata: &[u8]) -> Option<String> {
    while udata.len() >= 2 {
        let (kind, len) = (udata[0], usize::from(udata[1]));
        let value = udata.get(2..2 + len)?;
        if kind == UDATA_ELEM_COMMENT {
            let end = value.iter().position(|b| *b == 0).unwrap_or(value.len());
            return std::str::from_utf8(&value[..end]).ok().map(str::to_owned);
        }
        udata = &udata[2 + len..];
    }
    None
}

#[cfg(test)]
#[path = "model.test.rs"]
mod tests;
