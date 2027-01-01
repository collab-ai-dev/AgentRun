//! Trusted direct selectors: the TCP destinations that a node forwards past its egress workers, and
//! which of them a composition permits whole.
//!
//! A packet rule knows a selector and no policy, so a selector carries a sandbox's flows only where
//! the sandbox's policy allows every address and every port of it. A policy that allows a part of
//! one, or denies one address of it, sends the whole of it to the worker.

use std::fmt;
use std::str::FromStr;
use std::sync::Arc;

use snafu::ensure;

use crate::cidr::{self, Cidr, Family};
use crate::composition::Composition;
use crate::deny::{AddressRange, DenySet, overlaps};
use crate::document::{Allow, Audit, PolicyDocument};
use crate::error::{InvalidDirectSelectorSnafu, Result};
use crate::rule::{FlowTransport, MatchRule, PortRange, Transport, merge_ports};

/// The most selectors a node names.
pub const MAX_DIRECT_SELECTORS: usize = 256;

/// The most ports all selectors of a node name together.
pub const MAX_DIRECT_PORTS: usize = 4_096;

/// The words of a [`DirectRoutes`].
pub const DIRECT_WORDS: usize = MAX_DIRECT_SELECTORS.div_ceil(32);

/// What judging one composition by all selectors may cost: a rule or a network looked at is one
/// step. A policy that takes more has its flows carried by the worker, which judges each by itself.
const MOST_STEPS: usize = 1 << 16;

/// The port of names: a guest's flows to it are answered by its worker whatever address they name.
const DNS_PORT: u16 = 53;

/// The bits of `::ffff:0:0/96`, whose addresses are IPv4 ones in another form.
const MAPPED: (u128, u128) = (0xffff_0000_0000, 0xffff_ffff_ffff);

/// TCP to a network on named ports: `10.20.0.0/16:443`, `10.20.0.0/16:443,9000-9003` or
/// `[fd12::/48]:443`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DirectSelector {
    cidr: Cidr,
    ports: Box<[PortRange]>,
}

impl DirectSelector {
    /// TCP to `cidr` on `ports`, of which there is at least one and none is that of DNS.
    pub fn new(cidr: Cidr, ports: Vec<PortRange>) -> Result<Self> {
        ensure!(
            !ports.is_empty(),
            InvalidDirectSelectorSnafu {
                reason: format!("{cidr} names no port"),
            }
        );
        ensure!(
            !ports.iter().any(|range| range.contains(DNS_PORT)),
            InvalidDirectSelectorSnafu {
                reason: format!(
                    "{cidr} names port {DNS_PORT}, where a guest's worker answers it whatever \
                     address it asks"
                ),
            }
        );
        Ok(DirectSelector {
            cidr,
            ports: merge_ports(ports).into_boxed_slice(),
        })
    }

    /// The network.
    pub fn cidr(&self) -> Cidr {
        self.cidr
    }

    /// The ports, merged and sorted.
    pub fn ports(&self) -> &[PortRange] {
        &self.ports
    }

    /// How many ports it names.
    pub fn port_count(&self) -> usize {
        let count = |range: &PortRange| usize::from(range.last() - range.first()) + 1;
        self.ports.iter().map(count).sum()
    }
}

impl fmt::Display for DirectSelector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.cidr.family() {
            Family::V4 => write!(f, "{}:", self.cidr)?,
            Family::V6 => write!(f, "[{}]:", self.cidr)?,
        }
        for (at, range) in self.ports.iter().enumerate() {
            let comma = if at > 0 { "," } else { "" };
            write!(f, "{comma}{}", range.first())?;
            if range.last() > range.first() {
                write!(f, "-{}", range.last())?;
            }
        }
        Ok(())
    }
}

impl FromStr for DirectSelector {
    type Err = crate::PolicyError;

    fn from_str(text: &str) -> Result<Self> {
        let refused = || InvalidDirectSelectorSnafu {
            reason: format!(
                "{text:?} is no network with its TCP ports, such as 10.20.0.0/16:443,9000-9003 or \
                 [fd12::/48]:443"
            ),
        };
        let (parts, family) = match text.strip_prefix('[') {
            Some(rest) => (rest.split_once("]:"), Family::V6),
            None => (text.split_once(':'), Family::V4),
        };
        let (network, ports) = parts.ok_or_else(|| refused().build())?;
        let cidr = Cidr::parse(network).map_err(|_| refused().build())?;
        ensure!(cidr.family() == family, refused());
        let port = |text: &str| text.parse::<u16>().ok();
        let range = |text: &str| {
            let (first, last) = text.split_once('-').unwrap_or((text, text));
            PortRange::new(port(first)?, port(last)?).ok()
        };
        let ports: Option<Vec<PortRange>> = ports.split(',').map(range).collect();
        DirectSelector::new(cidr, ports.ok_or_else(|| refused().build())?)
    }
}

/// The selectors of a node, in the order its file names them: at most [`MAX_DIRECT_SELECTORS`], with
/// [`MAX_DIRECT_PORTS`] ports in all. They may overlap one another.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DirectSelectors(Arc<[DirectSelector]>);

impl DirectSelectors {
    /// The node's selectors. One that shares an address with `deny`, with a NAT64 prefix of it, or
    /// with a network of the node's `own` is refused: no worker would carry a flow there, or the
    /// address names another one that a packet rule does not know.
    pub fn new(selectors: Vec<DirectSelector>, deny: &DenySet, own: &[Cidr]) -> Result<Self> {
        ensure!(
            selectors.len() <= MAX_DIRECT_SELECTORS,
            InvalidDirectSelectorSnafu {
                reason: format!(
                    "{} selectors, over the limit of {MAX_DIRECT_SELECTORS}",
                    selectors.len()
                ),
            }
        );
        let ports: usize = selectors.iter().map(DirectSelector::port_count).sum();
        ensure!(
            ports <= MAX_DIRECT_PORTS,
            InvalidDirectSelectorSnafu {
                reason: format!(
                    "the selectors name {ports} ports, over the limit of {MAX_DIRECT_PORTS}"
                ),
            }
        );
        for selector in &selectors {
            let range = AddressRange::of(selector.cidr);
            let meets = |first: u128, last: u128| range.first <= last && first <= range.last;
            let denied = deny.on_the_wire(range.family);
            let translated = deny
                .nat64()
                .iter()
                .any(|prefix| overlaps(prefix.cidr(), selector.cidr));
            let mapped = range.family == Family::V6 && meets(MAPPED.0, MAPPED.1);
            // The deny set holds what it denies of IPv4 under each NAT64 prefix too.
            let refusal = if translated {
                Some("a NAT64 prefix")
            } else if mapped {
                Some("the IPv4-mapped addresses")
            } else if denied.iter().any(|denied| meets(denied.first, denied.last)) {
                Some("the deny set")
            } else if own.iter().any(|own| overlaps(*own, selector.cidr)) {
                Some("the node's own pools and guest links")
            } else {
                None
            };
            if let Some(what) = refusal {
                return InvalidDirectSelectorSnafu {
                    reason: format!("{selector} shares an address with {what}"),
                }
                .fail();
            }
        }
        Ok(DirectSelectors(selectors.into()))
    }

    /// The selectors.
    pub fn as_slice(&self) -> &[DirectSelector] {
        &self.0
    }

    /// The selectors, in the order of their bits.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &DirectSelector> {
        self.0.iter()
    }

    /// How many there are.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether the node names none.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Which of a node's selectors carry a sandbox's flows: a bit for each, in the list's order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct DirectRoutes([u32; DIRECT_WORDS]);

impl DirectRoutes {
    /// The word and the bit in it that stand for the selector `index`.
    pub const fn place(index: usize) -> (usize, u32) {
        (index / 32, 1 << (index % 32))
    }

    /// The words, the first 32 selectors in the first.
    pub fn words(&self) -> &[u32; DIRECT_WORDS] {
        &self.0
    }

    /// Whether the selector `index` carries the flows.
    pub fn contains(&self, index: usize) -> bool {
        let (word, bit) = DirectRoutes::place(index);
        self.0.get(word).is_some_and(|bits| bits & bit != 0)
    }

    /// Whether none does.
    pub fn is_empty(&self) -> bool {
        self.0.iter().all(|word| *word == 0)
    }

    /// The selectors that are in both.
    pub fn common(&self, other: &DirectRoutes) -> DirectRoutes {
        let mut common = *self;
        for (word, its) in common.0.iter_mut().zip(other.0) {
            *word &= its;
        }
        common
    }

    fn insert(&mut self, index: usize) {
        let (word, bit) = DirectRoutes::place(index);
        if let Some(bits) = self.0.get_mut(word) {
            *bits |= bit;
        }
    }
}

/// What a judgement may still cost; none where it is spent.
struct Steps(usize);

impl Steps {
    fn take(&mut self, steps: usize) -> Option<()> {
        self.0 = self.0.checked_sub(steps)?;
        Some(())
    }
}

impl Composition {
    /// The selectors whose every address and port the composition allows to a flow of TCP that
    /// proves no name. None where it holds a domain rule or records flows: each flow is its
    /// worker's then.
    pub fn direct_routes(&self, selectors: &DirectSelectors) -> DirectRoutes {
        let mut routes = DirectRoutes::default();
        if self.has_domain_rules() || self.audit() != Audit::None {
            return routes;
        }
        let mut steps = Steps(MOST_STEPS);
        for (index, selector) in selectors.iter().enumerate() {
            match permits(self, selector, &mut steps) {
                Some(true) => routes.insert(index),
                Some(false) => {}
                None => break,
            }
        }
        routes
    }
}

fn permits(
    composition: &Composition,
    selector: &DirectSelector,
    steps: &mut Steps,
) -> Option<bool> {
    for document in composition.documents() {
        for rule in document.deny() {
            if touches(rule, selector, steps)? {
                return Some(false);
            }
        }
    }
    for document in composition.intersecting() {
        if !allow_whole(&[document], selector, steps)? {
            return Some(false);
        }
    }
    match composition.grants() {
        None => Some(true),
        Some(grants) => {
            let grants: Vec<_> = grants.iter().map(|policy| policy.document()).collect();
            allow_whole(&grants, selector, steps)
        }
    }
}

fn carries_tcp(rule: &MatchRule) -> bool {
    matches!(rule.transport(), Transport::Any | Transport::Tcp)
}

/// The ranges of `ports`, merged and sorted, that share a port with `range`.
fn sharing(ports: &[PortRange], range: PortRange) -> &[PortRange] {
    let from = ports.partition_point(|other| other.last() < range.first());
    let to = ports.partition_point(|other| other.first() <= range.last());
    ports.get(from..to).unwrap_or_default()
}

/// Whether `rule` selects any flow of `selector`.
fn touches(rule: &MatchRule, selector: &DirectSelector, steps: &mut Steps) -> Option<bool> {
    steps.take(1)?;
    if !carries_tcp(rule)
        || (!rule.cidrs().is_empty() && cidr::sharing(rule.cidrs(), selector.cidr).is_empty())
    {
        return Some(false);
    }
    steps.take(selector.ports.len())?;
    let mut ports = selector.ports.iter();
    Some(rule.ports().is_empty() || ports.any(|range| !sharing(rule.ports(), *range).is_empty()))
}

/// Whether the allow lists of `documents` select every flow of `selector` between them.
fn allow_whole(
    documents: &[&PolicyDocument],
    selector: &DirectSelector,
    steps: &mut Steps,
) -> Option<bool> {
    let mut rules: Vec<(&MatchRule, &[Cidr])> = Vec::new();
    for document in documents {
        if matches!(document.allow(), Allow::Unrestricted) {
            return Some(true);
        }
        for rule in document.allow().rules() {
            steps.take(1)?;
            let networks = cidr::sharing(rule.cidrs(), selector.cidr);
            if carries_tcp(rule) && !rule.has_domains() && !networks.is_empty() {
                rules.push((rule, networks));
            }
        }
    }
    for range in selector.ports.iter().copied() {
        // The rules that hold a port are the same from one of these to the next.
        let mut starts = vec![range.first()];
        for (rule, _) in &rules {
            let shared = sharing(rule.ports(), range);
            steps.take(1 + shared.len())?;
            for ports in shared {
                let after = ports.last().checked_add(1);
                let edges = [Some(ports.first()), after].into_iter().flatten();
                starts.extend(edges.filter(|port| range.contains(*port)));
            }
        }
        starts.sort_unstable();
        starts.dedup();
        for port in starts {
            steps.take(rules.len())?;
            let here = |rule: &MatchRule| rule.matches_transport(FlowTransport::Tcp(port));
            let here = rules.iter().filter(|(rule, _)| here(rule));
            let mut inside: Vec<Cidr> = Vec::new();
            let mut whole = false;
            for (_, networks) in here {
                // A network that shares an address with the selector's holds it or lies in it.
                whole = matches!(networks, [one] if one.prefix() <= selector.cidr.prefix());
                if whole {
                    break;
                }
                steps.take(networks.len())?;
                inside.extend_from_slice(networks);
            }
            if !whole && cidr::aggregate(&inside) != [selector.cidr] {
                return Some(false);
            }
        }
    }
    Some(true)
}

#[cfg(test)]
#[path = "direct.test.rs"]
mod tests;
