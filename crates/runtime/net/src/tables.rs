//! What is in the nf_tables of the root namespace beside the node's own, as far as a node asks:
//! every `inet` table with its comment, by which the nodes of a host tell each other's marks, and
//! the chains of other programs that drop what the host forwards.

use crate::nft::expr::{NFPROTO_IPV4, NFPROTO_IPV6};
use crate::nft::netlink::{NFNL_SUBSYS_NFTABLES, NLM_F_DUMP, NLM_F_REQUEST, attrs, find, message};

const NFT_MSG_GETTABLE: u16 = 1;
const NFT_MSG_GETCHAIN: u16 = 4;
const NFT_MSG_GETRULE: u16 = 7;
const NFTA_TABLE_NAME: u16 = 1;
const NFTA_TABLE_USERDATA: u16 = 6;
const NFTA_CHAIN_TABLE: u16 = 1;
const NFTA_CHAIN_NAME: u16 = 3;
const NFTA_CHAIN_HOOK: u16 = 4;
const NFTA_CHAIN_POLICY: u16 = 5;
const NFTA_HOOK_HOOKNUM: u16 = 1;
const NFTA_RULE_TABLE: u16 = 1;
/// The comment among what a program notes of its table.
const UDATA_TABLE_COMMENT: u8 = 0;
/// `NFPROTO_INET`: rules of both families in one table.
const NFPROTO_INET: u8 = 1;
/// `NF_INET_FORWARD`.
const HOOK_FORWARD: u32 = 2;
/// `NF_DROP`.
const POLICY_DROP: u32 = 0;

/// Another program's chain that drops what no rule of it lets through.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DroppingChain {
    family: u8,
    /// Its table.
    pub table: String,
    /// Its name.
    pub name: String,
}

impl std::fmt::Display for DroppingChain {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let family = match self.family {
            NFPROTO_IPV4 => "ip",
            NFPROTO_IPV6 => "ip6",
            _ => "inet",
        };
        write!(f, "{family} {}/{}", self.table, self.name)
    }
}

fn dump(kind: u16, family: u8, sequence: u32) -> Vec<u8> {
    let flags = NLM_F_REQUEST | NLM_F_DUMP;
    message(NFNL_SUBSYS_NFTABLES, kind, flags, sequence, family, 0, &[])
}

/// A request for every `inet` table.
pub fn table_dump_request(sequence: u32) -> Vec<u8> {
    dump(NFT_MSG_GETTABLE, NFPROTO_INET, sequence)
}

/// A table of a dump: its name and its comment.
pub fn parse_table(payload: &[u8]) -> Option<(String, Option<String>)> {
    let top = attrs(payload.get(4..)?)?;
    let name = find(&top, NFTA_TABLE_NAME)?.str()?.to_owned();
    let noted = find(&top, NFTA_TABLE_USERDATA);
    Some((name, noted.and_then(|noted| comment(noted.value))))
}

/// The comment among what was noted: each note is its kind, its length and its bytes.
fn comment(mut noted: &[u8]) -> Option<String> {
    while let [kind, length, rest @ ..] = noted {
        let value = rest.get(..usize::from(*length))?;
        if *kind == UDATA_TABLE_COMMENT {
            let text = value.strip_suffix(&[0]).unwrap_or(value);
            return std::str::from_utf8(text).ok().map(str::to_owned);
        }
        noted = &rest[value.len()..];
    }
    None
}

/// A request for the chains of every family.
pub fn chain_dump_request(sequence: u32) -> Vec<u8> {
    dump(NFT_MSG_GETCHAIN, 0, sequence)
}

/// A chain of a dump, where it is one of the forward hook that drops by policy and sees what a
/// guest sends.
pub fn parse_dropping_chain(payload: &[u8]) -> Option<DroppingChain> {
    let family = *payload.first()?;
    if !matches!(family, NFPROTO_INET | NFPROTO_IPV4 | NFPROTO_IPV6) {
        return None;
    }
    let top = attrs(payload.get(4..)?)?;
    let hook = attrs(find(&top, NFTA_CHAIN_HOOK)?.value)?;
    let forwards = find(&hook, NFTA_HOOK_HOOKNUM)?.be32()? == HOOK_FORWARD;
    let drops = find(&top, NFTA_CHAIN_POLICY)?.be32()? == POLICY_DROP;
    (forwards && drops).then_some(DroppingChain {
        family,
        table: find(&top, NFTA_CHAIN_TABLE)?.str()?.to_owned(),
        name: find(&top, NFTA_CHAIN_NAME)?.str()?.to_owned(),
    })
}

/// A request for the rules of the family of `chain`.
pub fn rule_dump_request(chain: &DroppingChain, sequence: u32) -> Vec<u8> {
    dump(NFT_MSG_GETRULE, chain.family, sequence)
}

/// Whether a rule of a dump is of the table of `chain` and compares something with the name
/// `link`. Which packets the rule then lets through is not judged.
pub fn rule_names(payload: &[u8], chain: &DroppingChain, link: &str) -> bool {
    let of_the_table = || {
        let top = attrs(payload.get(4..)?)?;
        Some(find(&top, NFTA_RULE_TABLE)?.str()? == chain.table)
    };
    let mut link = link.as_bytes().to_vec();
    link.push(0);
    of_the_table().unwrap_or(false) && payload.windows(link.len()).any(|at| at == link)
}

#[cfg(test)]
#[path = "tables.test.rs"]
mod tests;
