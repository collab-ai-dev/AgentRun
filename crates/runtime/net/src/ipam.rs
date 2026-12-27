//! The IPAM of slot generations: a conntrack zone (and the mark and listener port it gives), an
//! IPv4 /31 and an IPv6 /126 from the transit pools, handed out together and taken back only
//! after the sweep deleted what the generation left in the kernel, the addresses only after the
//! reuse delay more.

use std::collections::{BTreeSet, VecDeque};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::{Duration, Instant};

use agentrun_network_policy::{Cidr, Family};
use snafu::ensure;

use crate::error::{InvalidSettingSnafu, PoolSpentSnafu, Result};
use crate::marks::{GenerationMark, Zone};
use crate::sweep::{
    Halved, Remnant, SWEEP_APART, SWEEP_RETRY, SWEEP_RETRY_MOST, SweepPass, pass_due,
};

/// How long a retired generation waits at most before a sweep pass takes it.
pub const SWEEP_HOLD: Duration = Duration::from_secs(10);

/// The most subnets the pools track, whatever their size.
pub const MAX_SUBNETS: u32 = 1 << 20;

/// The released subnets a second the pools leave room for while they are held.
const RELEASES_PER_SECOND: u64 = 512;

/// The hub's listener addresses, which no transit pool or guest link may hold.
const LISTENERS: [IpAddr; 2] = [
    IpAddr::V4(Ipv4Addr::new(192, 0, 0, 8)),
    IpAddr::V6(Ipv6Addr::new(0x100, 0, 0, 0, 0, 0, 0, 1)),
];

/// What the IPAM is built from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IpamSettings {
    /// The IPv4 transit pool, where the guest profile carries IPv4.
    pub ipv4_pool: Option<Cidr>,
    /// The IPv6 transit pool, where the guest profile carries IPv6.
    pub ipv6_pool: Option<Cidr>,
    /// The node's most native slots.
    pub max_network_slots: u32,
    /// The pooled jails: the process pool's high watermark plus the jail stock's.
    pub pooled_jails: u32,
    /// The delay after the sweep before a generation's addresses are given out again.
    pub reuse_delay: Duration,
}

/// One slot generation's parts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SlotGeneration {
    /// The conntrack zone, whose number is also the listener port.
    pub zone: Zone,
    /// The transit subnet's index: 1 and up (0 is the uplink's).
    pub subnet: u32,
    /// The generation's IPv4 transit address: the second of its /31.
    pub transit_v4: Option<Ipv4Addr>,
    /// The generation's IPv6 transit address: the second of its /126.
    pub transit_v6: Option<Ipv6Addr>,
}

impl SlotGeneration {
    /// The generation mark.
    pub fn mark(&self) -> GenerationMark {
        self.zone.mark()
    }

    /// The listener port.
    pub fn listener_port(&self) -> u16 {
        self.zone.listener_port()
    }

    /// The generation's transit addresses.
    pub fn transit(&self) -> impl Iterator<Item = IpAddr> + use<> {
        self.transit_v4
            .map(IpAddr::V4)
            .into_iter()
            .chain(self.transit_v6.map(IpAddr::V6))
    }

    /// What an object of the generation in the kernel is known by.
    pub fn remnants(&self) -> impl Iterator<Item = Remnant> + use<> {
        std::iter::once(Remnant::Zone(self.zone.get())).chain(self.transit().map(Remnant::Source))
    }
}

/// The uplink's addresses: the first transit subnet of each family, the root end the first
/// address and the hub end the second.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UplinkAddresses {
    /// The root end's and the hub end's IPv4 addresses.
    pub v4: Option<(Ipv4Addr, Ipv4Addr)>,
    /// The root end's and the hub end's IPv6 addresses.
    pub v6: Option<(Ipv6Addr, Ipv6Addr)>,
}

/// How many subnets are in each state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IpamCounts {
    /// Held by a live, stocked or pooled slot.
    pub live: u64,
    /// Retired, waiting for the sweep, those set apart included.
    pub sweeping: u64,
    /// Swept, waiting for the reuse delay.
    pub cooling: u64,
    /// Free.
    pub free: u64,
    /// Set apart: generations, zones and subnets with an object the kernel did not delete.
    pub apart: u64,
}

#[derive(Clone, Copy, Debug)]
struct Retired {
    generation: SlotGeneration,
    at: Instant,
}

/// What has an object in the kernel that no delete removed while others went: held, and swept
/// again by itself, so it keeps nothing else from being given out.
#[derive(Debug, Default)]
struct Apart {
    generations: Vec<SlotGeneration>,
    /// Zones of no generation, which the purge at start could not clear.
    zones: BTreeSet<u16>,
    /// Subnets of no generation, which the purge at start could not clear.
    subnets: BTreeSet<u32>,
    /// When they are swept again.
    due: Option<Instant>,
}

impl Apart {
    fn len(&self) -> usize {
        self.generations.len() + self.zones.len() + self.subnets.len()
    }
}

/// The node's slot generations.
#[derive(Debug)]
pub struct Ipam {
    v4: Option<Cidr>,
    v6: Option<Cidr>,
    subnets: u32,
    reuse_delay: Duration,
    free: VecDeque<u32>,
    never_used: u32,
    live_subnets: BTreeSet<u32>,
    zones: BTreeSet<u16>,
    cursor: u16,
    sweeping: VecDeque<Retired>,
    /// After a pass of which something waits again: when the next one runs, and how long that
    /// wait was.
    again: Option<(Instant, Duration)>,
    apart: Apart,
    cooling: VecDeque<(u32, Instant)>,
}

impl Ipam {
    /// The IPAM of `settings`, every generation free.
    pub fn new(settings: &IpamSettings) -> Result<Self> {
        let v4 = settings.ipv4_pool;
        let v6 = settings.ipv6_pool;
        ensure!(
            v4.is_some() || v6.is_some(),
            InvalidSettingSnafu {
                reason: "no transit pool: the guest profile carries no family"
            }
        );
        for (pool, family) in [(v4, Family::V4), (v6, Family::V6)] {
            if let Some(pool) = pool {
                ensure!(
                    pool.family() == family,
                    InvalidSettingSnafu {
                        reason: format!("the transit pool {pool} is of the wrong family"),
                    }
                );
                ensure!(
                    !LISTENERS.iter().any(|listener| pool.contains(*listener)),
                    InvalidSettingSnafu {
                        reason: format!("the transit pool {pool} holds a listener address"),
                    }
                );
            }
        }
        let capacity = [
            v4.map(|pool| pool_subnets(pool, 1)),
            v6.map(|pool| pool_subnets(pool, 2)),
        ]
        .into_iter()
        .flatten()
        .min()
        .unwrap_or(0);
        let held_seconds = SWEEP_HOLD
            .as_secs()
            .saturating_add(settings.reuse_delay.as_secs());
        let wanted = u64::from(settings.max_network_slots)
            .saturating_add(u64::from(settings.pooled_jails))
            .saturating_add(1)
            .saturating_add(RELEASES_PER_SECOND.saturating_mul(held_seconds));
        let subnets = capacity.min(wanted).min(u64::from(MAX_SUBNETS));
        ensure!(
            subnets >= 2,
            InvalidSettingSnafu {
                reason: "the transit pools hold no subnet beside the uplink's"
            }
        );
        Ok(Ipam {
            v4,
            v6,
            // At most 2^20 by the bound above.
            subnets: subnets as u32,
            reuse_delay: settings.reuse_delay,
            free: VecDeque::new(),
            never_used: 1,
            live_subnets: BTreeSet::new(),
            zones: BTreeSet::new(),
            cursor: 0,
            sweeping: VecDeque::new(),
            again: None,
            apart: Apart::default(),
            cooling: VecDeque::new(),
        })
    }

    /// The subnets the pools track, the uplink's included.
    pub fn subnets(&self) -> u32 {
        self.subnets
    }

    /// The uplink's addresses.
    pub fn uplink(&self) -> UplinkAddresses {
        UplinkAddresses {
            v4: self.v4.map(|pool| (v4_at(pool, 0), v4_at(pool, 1))),
            v6: self.v6.map(|pool| (v6_at(pool, 0), v6_at(pool, 1))),
        }
    }

    /// The transit pools.
    pub fn pools(&self) -> impl Iterator<Item = Cidr> {
        self.v4.into_iter().chain(self.v6)
    }

    /// Hands out a free generation: the next free zone from the round-robin cursor and the
    /// subnet released longest ago. A spent pool refuses as capacity;
    /// [`Ipam::waiting_for_sweep`] then says whether a sweep would free some.
    pub fn allocate(&mut self, now: Instant) -> Result<SlotGeneration> {
        self.cool(now);
        let subnet = self.take_subnet().ok_or_else(|| PoolSpentSnafu.build())?;
        let Some(zone) = self.take_zone() else {
            self.free.push_front(subnet);
            return PoolSpentSnafu.fail();
        };
        self.live_subnets.insert(subnet);
        Ok(self.generation(zone, subnet))
    }

    /// Holds a generation a record names, before its slot is taken over at a restart. A
    /// generation that does not fit the pools, or whose zone or subnet is held already, is
    /// refused.
    pub fn hold(&mut self, zone: Zone, subnet: u32) -> Result<SlotGeneration> {
        ensure!(
            subnet >= 1 && subnet < self.subnets,
            InvalidSettingSnafu {
                reason: format!("subnet {subnet} is outside the transit pools"),
            }
        );
        ensure!(
            !self.zones.contains(&zone.get()) && !self.live_subnets.contains(&subnet),
            InvalidSettingSnafu {
                reason: format!("zone {} or subnet {subnet} is held twice", zone.get()),
            }
        );
        self.withdraw(subnet);
        self.zones.insert(zone.get());
        self.live_subnets.insert(subnet);
        Ok(self.generation(zone, subnet))
    }

    /// Retires a generation: its slot was recycled or destroyed. It waits for the sweep.
    pub fn retire(&mut self, generation: SlotGeneration, now: Instant) {
        if self.live_subnets.remove(&generation.subnet) {
            self.sweeping.push_back(Retired {
                generation,
                at: now,
            });
        }
    }

    /// Retired generations waiting for the sweep.
    pub fn waiting_for_sweep(&self) -> usize {
        self.sweeping.len()
    }

    /// When the oldest retired generation was retired.
    pub fn oldest_retired(&self) -> Option<Instant> {
        self.sweeping.front().map(|retired| retired.at)
    }

    /// Whether a pass over the retired generations is due: [`pass_due`], or, after a pass that
    /// left some of them waiting, once the wait it set is over.
    pub fn sweep_due(&self, now: Instant, pool_spent: bool) -> bool {
        match self.again {
            Some((at, _)) => !self.sweeping.is_empty() && now >= at,
            None => pass_due(self.sweeping.len(), self.oldest_retired(), now, pool_spent),
        }
    }

    /// The retired generations a sweep pass takes: up to `limit`, oldest first. They stay held
    /// until [`Ipam::pass_ended`].
    pub fn sweep_batch(&mut self, limit: usize) -> Vec<SlotGeneration> {
        let count = limit.min(self.sweeping.len());
        self.sweeping
            .drain(..count)
            .map(|retired| retired.generation)
            .collect()
    }

    /// A pass over a [`Ipam::sweep_batch`] ended. What is `done` left nothing: its zones are free
    /// now, its addresses after the reuse delay. What failed `alone` is set apart. The rest
    /// waits, before every other generation, for a pass [`SWEEP_RETRY`] later; where nothing was
    /// done the wait doubles each time, up to [`SWEEP_RETRY_MOST`].
    pub fn pass_ended(&mut self, pass: &Halved<SlotGeneration>, now: Instant) {
        self.swept(&pass.done, now);
        if !pass.alone.is_empty() {
            self.apart.generations.extend_from_slice(&pass.alone);
            self.apart.due.get_or_insert(now + SWEEP_APART);
        }
        for generation in pass.again.iter().rev() {
            self.sweeping.push_front(Retired {
                generation: *generation,
                at: now,
            });
        }
        let last = self.again.take().map(|(_, wait)| wait);
        if !pass.again.is_empty() {
            let wait = match last {
                Some(wait) if pass.done.is_empty() => (wait * 2).min(SWEEP_RETRY_MOST),
                _ => SWEEP_RETRY,
            };
            self.again = Some((now + wait, wait));
        }
    }

    fn swept(&mut self, generations: &[SlotGeneration], now: Instant) {
        for generation in generations {
            self.zones.remove(&generation.zone.get());
            self.cooling.push_back((generation.subnet, now));
        }
    }

    /// Holds back what an object the purge at start could not delete belongs to, a zone or a
    /// transit address, before any generation is given out: it is set apart. Answers whether it
    /// was free; an address no generation is given is nothing to hold.
    pub fn hold_back(&mut self, remnant: Remnant, now: Instant) -> bool {
        let held = match remnant {
            Remnant::Zone(zone) => {
                zone != 0 && self.zones.insert(zone) && self.apart.zones.insert(zone)
            }
            Remnant::Source(address) => match self.subnet_of(address) {
                Some(subnet) if !self.holds_subnet(subnet) => {
                    self.withdraw(subnet);
                    self.apart.subnets.insert(subnet)
                }
                _ => false,
            },
        };
        if held {
            self.apart.due.get_or_insert(now + SWEEP_APART);
        }
        held
    }

    /// The pass over everything set apart, where one is due. [`Ipam::apart_ended`] ends it.
    pub fn apart_pass(&self, now: Instant) -> Option<SweepPass> {
        if self.apart.due.is_none_or(|due| now < due) {
            return None;
        }
        Some(
            SweepPass::new(self.apart.generations.clone()).with_stale(
                self.apart.zones.iter().copied(),
                self.apart
                    .subnets
                    .iter()
                    .flat_map(|subnet| self.addresses_of(*subnet)),
            ),
        )
    }

    /// The pass over what was set apart ended: what `kept` names stays apart for the next one,
    /// [`SWEEP_APART`] later, and all else is given out again. Answers how much was.
    pub fn apart_ended(&mut self, kept: &BTreeSet<Remnant>, now: Instant) -> usize {
        let before = self.apart.len();
        let mut apart = std::mem::take(&mut self.apart);
        let (stay, freed): (Vec<_>, Vec<_>) = apart
            .generations
            .into_iter()
            .partition(|generation| generation.remnants().any(|r| kept.contains(&r)));
        self.swept(&freed, now);
        apart.generations = stay;
        apart.zones.retain(|zone| {
            let stays = kept.contains(&Remnant::Zone(*zone));
            if !stays {
                self.zones.remove(zone);
            }
            stays
        });
        apart.subnets.retain(|subnet| {
            let stays = self
                .addresses_of(*subnet)
                .any(|address| kept.contains(&Remnant::Source(address)));
            if !stays {
                self.cooling.push_back((*subnet, now));
            }
            stays
        });
        let left = apart.len();
        apart.due = (left > 0).then(|| now + SWEEP_APART);
        self.apart = apart;
        before - left
    }

    /// How much is set apart.
    pub fn set_apart(&self) -> usize {
        self.apart.len()
    }

    /// Every zone a generation holds, live or waiting for the sweep: the purge at start deletes
    /// the conntrack entries of every other zone.
    pub fn held_zones(&self) -> impl Iterator<Item = Zone> + '_ {
        self.zones.iter().filter_map(|zone| Zone::new(*zone).ok())
    }

    /// Every transit address a generation holds, live, waiting for the sweep or cooling.
    pub fn held_addresses(&self) -> Vec<IpAddr> {
        let held = self
            .live_subnets
            .iter()
            .copied()
            .chain(self.retired_subnets())
            .chain(self.cooling.iter().map(|(subnet, _)| *subnet));
        held.flat_map(|subnet| self.addresses_of(subnet)).collect()
    }

    /// The subnets that wait for a sweep, in the queue or set apart.
    fn retired_subnets(&self) -> impl Iterator<Item = u32> + '_ {
        self.sweeping
            .iter()
            .map(|retired| retired.generation.subnet)
            .chain(self.apart.generations.iter().map(|g| g.subnet))
            .chain(self.apart.subnets.iter().copied())
    }

    fn holds_subnet(&self, subnet: u32) -> bool {
        self.live_subnets.contains(&subnet) || self.retired_subnets().any(|held| held == subnet)
    }

    /// Takes a subnet that is not held out of those to give out.
    fn withdraw(&mut self, subnet: u32) {
        if subnet >= self.never_used {
            for skipped in self.never_used..subnet {
                self.free.push_back(skipped);
            }
            self.never_used = subnet + 1;
        } else {
            self.free.retain(|free| *free != subnet);
            self.cooling.retain(|(cooling, _)| *cooling != subnet);
        }
    }

    fn addresses_of(&self, subnet: u32) -> impl Iterator<Item = IpAddr> + use<> {
        let (v4, v6) = self.transit_of(subnet);
        v4.map(IpAddr::V4).into_iter().chain(v6.map(IpAddr::V6))
    }

    /// The subnet whose generations have the transit address `address`.
    fn subnet_of(&self, address: IpAddr) -> Option<u32> {
        let subnet = match (address, self.v4, self.v6) {
            (IpAddr::V4(address), Some(pool), _) if pool.contains(address.into()) => {
                u128::from(u32::from(address).wrapping_sub(u32::from(v4_at(pool, 0)))) / 2
            }
            (IpAddr::V6(address), _, Some(pool)) if pool.contains(address.into()) => {
                u128::from(address).wrapping_sub(u128::from(v6_at(pool, 0))) / 4
            }
            _ => return None,
        };
        let subnet = u32::try_from(subnet).ok()?;
        ((1..self.subnets).contains(&subnet) && self.addresses_of(subnet).any(|a| a == address))
            .then_some(subnet)
    }

    /// How many subnets are in each state.
    pub fn counts(&self) -> IpamCounts {
        let live = self.live_subnets.len() as u64;
        let sweeping = self.retired_subnets().count() as u64;
        let cooling = self.cooling.len() as u64;
        IpamCounts {
            live,
            sweeping,
            cooling,
            free: u64::from(self.subnets - 1).saturating_sub(live + sweeping + cooling),
            apart: self.apart.len() as u64,
        }
    }

    fn cool(&mut self, now: Instant) {
        while let Some((subnet, at)) = self.cooling.front().copied() {
            if now.saturating_duration_since(at) < self.reuse_delay {
                break;
            }
            self.cooling.pop_front();
            self.free.push_back(subnet);
        }
    }

    fn take_subnet(&mut self) -> Option<u32> {
        if self.never_used < self.subnets {
            let subnet = self.never_used;
            self.never_used += 1;
            return Some(subnet);
        }
        self.free.pop_front()
    }

    fn take_zone(&mut self) -> Option<Zone> {
        if self.zones.len() >= usize::from(u16::MAX) {
            return None;
        }
        loop {
            self.cursor = self.cursor.checked_add(1).unwrap_or(1);
            if !self.zones.contains(&self.cursor) {
                self.zones.insert(self.cursor);
                return Zone::new(self.cursor).ok();
            }
        }
    }

    fn generation(&self, zone: Zone, subnet: u32) -> SlotGeneration {
        let (transit_v4, transit_v6) = self.transit_of(subnet);
        SlotGeneration {
            zone,
            subnet,
            transit_v4,
            transit_v6,
        }
    }

    fn transit_of(&self, subnet: u32) -> (Option<Ipv4Addr>, Option<Ipv6Addr>) {
        (
            self.v4.map(|pool| v4_at(pool, u128::from(subnet) * 2 + 1)),
            self.v6.map(|pool| v6_at(pool, u128::from(subnet) * 4 + 1)),
        )
    }
}

/// The subnets of `host_bits` a pool holds.
fn pool_subnets(pool: Cidr, host_bits: u32) -> u64 {
    let free = u32::from(pool.family().width()).saturating_sub(u32::from(pool.prefix()));
    if free < host_bits {
        return 0;
    }
    1u64.checked_shl(free - host_bits).unwrap_or(u64::MAX)
}

fn v4_at(pool: Cidr, offset: u128) -> Ipv4Addr {
    match pool.network() {
        // The offset stays inside the pool, which the subnet count bounds.
        IpAddr::V4(base) => Ipv4Addr::from(u32::from(base).wrapping_add(offset as u32)),
        IpAddr::V6(_) => Ipv4Addr::UNSPECIFIED,
    }
}

fn v6_at(pool: Cidr, offset: u128) -> Ipv6Addr {
    match pool.network() {
        IpAddr::V6(base) => Ipv6Addr::from(u128::from(base).wrapping_add(offset)),
        IpAddr::V4(_) => Ipv6Addr::UNSPECIFIED,
    }
}

#[cfg(test)]
#[path = "ipam.test.rs"]
mod tests;
