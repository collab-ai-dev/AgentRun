//! The trusted direct routes in the rulesets: TCP of a guest that passes by its egress worker, from
//! its TAP through the hub and the host's own forwarding.
//!
//! The hub judges every packet a guest sends on one: each selector of the node is a rule, and a
//! generation's permissions are one bit for each in maps keyed by its mark. A permission that is
//! taken away, or a gate that closes, so stops an open flow at the guest's next packet. The host
//! knows no guest: it forwards what comes of a transit address and goes to a selector.

use std::net::IpAddr;

use agentrun_network_policy::{
    Cidr, DIRECT_WORDS, DirectRoutes, DirectSelectors, Family, merge_ranges,
};

use crate::deny::AddressRange;
use crate::hub::REFUSED_TAPS;
use crate::names::{STEER, UPLINK_HUB};
use crate::nft::build::{AddressSource, PROTO_TCP, RuleBuilder};
use crate::nft::expr::{CT_ORIGINAL, CT_REPLY, Verdict};
use crate::nft::model::{DataType, Rule, SetDecl};
use crate::policy::CT_ESTABLISHED_RELATED;

/// `new`.
const CT_NEW: u32 = 0x8;
/// `established`.
const CT_ESTABLISHED: u32 = 0x2;

/// The chain of the selectors, in the hub and on the host.
pub(crate) const DIRECT: &str = "direct";
/// The chain a flow of a permitted selector goes to, in the hub.
const ADMITTED: &str = "direct_flow";
/// The set of the open direct flows of each generation, which the hub counts.
pub(crate) const OPEN_DIRECT: &str = "direct_open";
/// The counter of the packets that would have opened a direct flow past the most one guest holds.
pub const REFUSED_DIRECT: &str = "refused_direct";

/// The maps of the permissions by generation, 32 selectors each.
const WORDS: [&str; DIRECT_WORDS] = [
    "direct_0", "direct_1", "direct_2", "direct_3", "direct_4", "direct_5", "direct_6", "direct_7",
];

/// The maps that the permissions of `selectors` take.
pub(crate) fn words(selectors: &DirectSelectors) -> &'static [&'static str] {
    let used = selectors.len().div_ceil(u32::BITS as usize);
    WORDS.get(..used).unwrap_or(&WORDS)
}

/// A map of permissions as it is declared.
pub(crate) fn word_map(name: &str) -> SetDecl {
    SetDecl::map(name, &[DataType::Mark], DataType::Mark, "type mark : mark;")
}

/// The maps in use, each with its word of `routes`.
pub(crate) fn permissions(
    selectors: &DirectSelectors,
    routes: &DirectRoutes,
) -> impl Iterator<Item = (&'static str, u32)> {
    let words = words(selectors).iter().zip(*routes.words());
    words.map(|(name, word)| (*name, word))
}

/// What a packet of a selector's flow names: the family, the network and the ports.
fn to_selector(selector: &agentrun_network_policy::DirectSelector) -> RuleBuilder {
    let cidr = selector.cidr();
    RuleBuilder::new()
        .address_in(
            AddressSource::PacketDestination,
            cidr.family(),
            &[AddressRange::of(cidr)],
            true,
        )
        .destination_ports(selector.ports())
}

/// The rules before the selectors, one for each family: a flow to one of `addresses` is none of
/// theirs.
pub(crate) fn except(
    selectors: &DirectSelectors,
    addresses: &[IpAddr],
) -> impl Iterator<Item = Rule> {
    let named = |address: &&IpAddr| {
        let mut networks = selectors.iter().map(|selector| selector.cidr());
        networks.any(|network| network.contains(**address))
    };
    let of = |family: Family| -> Vec<AddressRange> {
        let named = addresses.iter().filter(named);
        let ranges = named.map(|address| AddressRange::one(*address));
        // Two links may have one address.
        merge_ranges(ranges.filter(|range| range.family == family).collect())
    };
    let rules = [Family::V4, Family::V6].map(|family| {
        let ranges = of(family);
        let to = AddressSource::PacketDestination;
        (!ranges.is_empty()).then(|| {
            let rule = RuleBuilder::new().address_in(to, family, &ranges, true);
            rule.verdict(Verdict::Return).build()
        })
    });
    rules.into_iter().flatten()
}

/// The hub's rules, by their chain: the selectors, and what an admitted flow meets. A rule that
/// jumps to the first stands in the chain of a flow's first packet, which would send it to the
/// worker, and in the one that forwards. `most` bounds the open flows of one generation.
pub(crate) fn hub_rules(
    selectors: &DirectSelectors,
    most: Option<u32>,
) -> Vec<(&'static str, Rule)> {
    let mut rules = Vec::new();
    for (index, selector) in selectors.iter().enumerate() {
        let (word, bit) = DirectRoutes::place(index);
        let Some(map) = WORDS.get(word) else { break };
        let rule = to_selector(selector)
            .mark_mapped_to(map, bit)
            .verdict(Verdict::Goto(ADMITTED.into()));
        rules.push((DIRECT, rule.build()));
    }
    if let Some(most) = most {
        // A flow's first packet comes here twice, on its way in and where it is forwarded. Only
        // there does it have a way out, and it is counted there alone: the kernel may take the
        // second look at one packet for another flow.
        let past = RuleBuilder::new()
            .ct_state(CT_NEW, "new")
            .oifname(UPLINK_HUB, true)
            .flows_over(OPEN_DIRECT, most)
            .note_iifname(REFUSED_TAPS)
            .counted(REFUSED_DIRECT)
            .verdict(Verdict::Drop);
        rules.push((ADMITTED, past.build()));
    }
    let admitted = RuleBuilder::new().verdict(Verdict::Accept);
    rules.push((ADMITTED, admitted.build()));
    rules
}

/// The hub's chains that no hook calls: that of the selectors, and that of an admitted flow.
pub(crate) const HUB_CHAINS: [&str; 2] = [DIRECT, ADMITTED];
/// The hub's chain that gives a direct flow its transit address.
pub(crate) const SOURCE: &str = "direct_source";

/// What the hub's forward chain passes: the answers on the flows of guests, and what a guest of
/// `taps` sends to a selector it is permitted.
pub(crate) fn hub_forward(taps: &str) -> [Rule; 2] {
    [
        RuleBuilder::new()
            .iifname(UPLINK_HUB, true)
            .oifname(STEER, true)
            .ct_direction(CT_REPLY)
            .ct_state(CT_ESTABLISHED_RELATED, "established,related")
            .verdict(Verdict::Accept)
            .build(),
        RuleBuilder::new()
            .iifname(taps, true)
            .oifname(UPLINK_HUB, true)
            .l4proto(PROTO_TCP, true)
            .ct_direction(CT_ORIGINAL)
            .verdict(Verdict::Jump(DIRECT.into()))
            .build(),
    ]
}

/// The jump of a flow's first packet to the selectors: an admitted one meets no rule that would
/// send it to its worker.
pub(crate) fn past_the_worker() -> Rule {
    RuleBuilder::new()
        .l4proto(PROTO_TCP, true)
        .verdict(Verdict::Jump(DIRECT.into()))
        .build()
}

/// What goes out by the uplink comes from its generation's transit address, on a port of the
/// kernel's choice: the port a guest chose may be that of a flow the host still knows of the guest
/// that had the address before.
pub(crate) fn hub_source(family: Family) -> Rule {
    RuleBuilder::new()
        .oifname(UPLINK_HUB, true)
        .nfproto(family)
        .l4proto(PROTO_TCP, true)
        .snat_by_ct_mark(family, true)
        .build()
}

/// The host's rules, by their chain. `uplink` is the pattern of the uplink's root end, and `pools`
/// are the transit pools: nothing else comes of the hub, and nothing of it goes elsewhere than to a
/// selector or reaches it but an answer.
pub(crate) fn host_rules(
    selectors: &DirectSelectors,
    uplink: &str,
    pools: &[Cidr],
) -> Vec<(&'static str, Rule)> {
    let mut rules = vec![
        (
            "forward",
            RuleBuilder::new()
                .iifname(uplink, true)
                .verdict(Verdict::Jump(DIRECT.into())),
        ),
        (
            "forward",
            RuleBuilder::new()
                .oifname(uplink, true)
                .ct_direction(CT_REPLY)
                .ct_state(CT_ESTABLISHED_RELATED, "established,related")
                .verdict(Verdict::Accept),
        ),
        (
            "forward",
            RuleBuilder::new()
                .oifname(uplink, true)
                .verdict(Verdict::Drop),
        ),
    ];
    for pool in pools {
        let of_pool = [AddressRange::of(*pool)];
        let family = pool.family();
        let other =
            RuleBuilder::new().address_in(AddressSource::PacketSource, family, &of_pool, false);
        rules.push((DIRECT, other.verdict(Verdict::Drop)));
        // The way out of the host is its own choice, and so is the address that goes with it.
        let leaves = RuleBuilder::new()
            .oifname(uplink, false)
            .address_in(AddressSource::PacketSource, family, &of_pool, true)
            .masquerade_fully_random();
        rules.push((LEAVES, leaves));
    }
    let under_way = RuleBuilder::new()
        .ct_state(CT_ESTABLISHED, "established")
        .verdict(Verdict::Accept);
    rules.push((DIRECT, under_way));
    for selector in selectors.iter() {
        rules.push((DIRECT, to_selector(selector).verdict(Verdict::Accept)));
    }
    rules.push((DIRECT, RuleBuilder::new().verdict(Verdict::Drop)));
    let rules = rules.into_iter();
    rules.map(|(chain, rule)| (chain, rule.build())).collect()
}

/// The host's chain that gives what leaves it an address of its own.
pub(crate) const LEAVES: &str = "leaves";

#[cfg(test)]
#[path = "direct.test.rs"]
mod tests;
