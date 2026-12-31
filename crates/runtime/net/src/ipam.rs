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
    Halved, SWEEP_AGE, SWEEP_APART, SWEEP_RETRY, SWEEP_RETRY_MOST, SweepPass, pass_due,
};

/// How long a retired generation waits at most before a sweep pass takes it.
pub const SWEEP_HOLD: Duration = Duration::from_secs(10);

/// How long an address cools at least where the pools hold no other.
pub const EARLY_REUSE: Duration = Duration::from_secs(2);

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
    /// Retired: waiting for the sweep, in a pass, or set apart.
    pub sweeping: u64,
    /// Swept, waiting for the reuse delay.
    pub cooling: u64,
    /// Free.
    pub free: u64,
    /// Set apart: generations and zones with an object the kernel did not delete.
    pub apart: u64,
}

/// A retired generation, as a sweep pass takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Retired {
    /// The generation.
    pub generation: SlotGeneration,
    /// Something of it may still be in the tables: the change that should have removed it failed,
    /// its outcome is not known, or a live update left its evidence. A pass removes it first.
    pub dirty: bool,
}

#[derive(Clone, Copy, Debug)]
struct Waiting {
    retired: Retired,
    at: Instant,
}

/// The numbers a generation is named by, 0 to `len` - 1, each held or not.
#[derive(Debug)]
struct Numbers {
    words: Vec<u64>,
    len: u32,
    held: usize,
}

impl Numbers {
    fn new(len: u32) -> Self {
        Numbers {
            words: vec![0; len.div_ceil(64) as usize],
            len,
            held: 0,
        }
    }

    fn contains(&self, number: u32) -> bool {
        let word = self.words.get((number / 64) as usize);
        word.is_some_and(|word| word >> (number % 64) & 1 == 1)
    }

    /// Holds `number`; answers whether it was free.
    fn insert(&mut self, number: u32) -> bool {
        if number >= self.len || self.contains(number) {
            return false;
        }
        self.words[(number / 64) as usize] |= 1 << (number % 64);
        self.held += 1;
        true
    }

    /// Lets go of `number`; answers whether it was held.
    fn remove(&mut self, number: u32) -> bool {
        if !self.contains(number) {
            return false;
        }
        self.words[(number / 64) as usize] &= !(1 << (number % 64));
        self.held -= 1;
        true
    }

    /// The first number from `from` on that is not held, past the end from 0 again: a word at a
    /// time.
    fn free_from(&self, from: u32) -> Option<u32> {
        if self.held >= self.len as usize {
            return None;
        }
        let count = self.words.len();
        let first = (from / 64) as usize % count;
        let mut mask = u64::MAX << (from % 64);
        for step in 0..=count {
            let at = (first + step) % count;
            let mut free = !self.words[at] & mask;
            while free != 0 {
                // At most 2^20 numbers: they fit 32 bits.
                let number = at as u32 * 64 + free.trailing_zeros();
                if number < self.len {
                    return Some(number);
                }
                free &= free - 1;
            }
            mask = u64::MAX;
        }
        None
    }

    fn iter(&self) -> impl Iterator<Item = u32> + '_ {
        self.words.iter().enumerate().flat_map(|(at, word)| {
            let word = *word;
            (0..64)
                .filter(move |bit| word >> bit & 1 == 1)
                .map(move |bit| at as u32 * 64 + bit)
        })
    }
}

/// What has an object in the kernel that no delete removed while others went: held, and swept
/// again by itself, so it keeps nothing else from being given out.
#[derive(Debug, Default)]
struct Apart {
    generations: Vec<Retired>,
    /// Zones of no generation, which the purge at start could not clear.
    zones: BTreeSet<u16>,
    /// When they are swept again.
    due: Option<Instant>,
}

impl Apart {
    fn len(&self) -> usize {
        self.generations.len() + self.zones.len()
    }
}

/// The node's slot generations.
#[derive(Debug)]
pub struct Ipam {
    v4: Option<Cidr>,
    v6: Option<Cidr>,
    subnets: u32,
    reuse_delay: Duration,
    /// Subnets given back, the one given back longest ago first.
    free: VecDeque<u32>,
    /// The subnets given out or held at any time: the rest are fresh.
    known: Numbers,
    /// Where the next fresh subnet is looked for.
    next_subnet: u32,
    live_subnets: Numbers,
    /// The zones held: of live generations, of retired ones, and of what is set apart. 0 is no
    /// guest's.
    zones: Numbers,
    /// Where the next free zone is looked for.
    next_zone: u16,
    waiting: VecDeque<Waiting>,
    /// How many retired generations a pass works on now.
    passing: usize,
    /// After a pass of which something waits again: when the next one runs, and how long that
    /// wait was.
    again: Option<(Instant, Duration)>,
    apart: Apart,
    cooling: VecDeque<(u32, Instant)>,
    /// Addresses given out before their delay was over, since there was no other.
    early: u64,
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
        // The uplink's subnet and the zone of no guest are never given out.
        let (mut known, mut zones) = (Numbers::new(subnets as u32), Numbers::new(1 << 16));
        known.insert(0);
        zones.insert(0);
        Ok(Ipam {
            v4,
            v6,
            // At most 2^20 by the bound above.
            subnets: subnets as u32,
            reuse_delay: settings.reuse_delay,
            free: VecDeque::new(),
            known,
            next_subnet: 1,
            live_subnets: Numbers::new(subnets as u32),
            zones,
            next_zone: 1,
            waiting: VecDeque::new(),
            passing: 0,
            again: None,
            apart: Apart::default(),
            cooling: VecDeque::new(),
            early: 0,
        })
    }

    /// Gives out from `zone` and `subnet` on: where the process before this one stopped, so what
    /// it gave back last is not the first to be given out again. Numbers outside the pools are
    /// brought inside.
    pub fn go_on_at(&mut self, zone: u16, subnet: u32) {
        self.next_zone = zone.max(1);
        self.next_subnet = subnet % self.subnets;
    }

    /// Where the next generation is looked for: a zone and a subnet, as
    /// [`Ipam::go_on_at`] takes them.
    pub fn position(&self) -> (u16, u32) {
        (self.next_zone, self.next_subnet)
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

    /// Hands out a free generation: the next free zone from the round-robin position and a subnet
    /// never used, or the one given back longest ago. Where neither is left, an address that
    /// cooled for [`EARLY_REUSE`] serves before its delay is over: what the delay guards against
    /// after the sweep is a late packet of the host's own. A spent pool refuses as capacity;
    /// [`Ipam::comes_back`] then says whether some comes back.
    pub fn allocate(&mut self, now: Instant) -> Result<SlotGeneration> {
        self.cool(now);
        let zone = (self.zones.held < self.zones.len as usize)
            .then(|| self.zones.free_from(u32::from(self.next_zone)))
            .flatten()
            .ok_or_else(|| PoolSpentSnafu.build())?;
        let subnet = self
            .take_subnet(now)
            .ok_or_else(|| PoolSpentSnafu.build())?;
        self.zones.insert(zone);
        // A zone is 16 bits wide.
        let zone = zone as u16;
        self.next_zone = zone.checked_add(1).unwrap_or(1);
        self.live_subnets.insert(subnet);
        Ok(self.generation(Zone::new(zone)?, subnet))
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
            !self.zones.contains(u32::from(zone.get())) && !self.live_subnets.contains(subnet),
            InvalidSettingSnafu {
                reason: format!("zone {} or subnet {subnet} is held twice", zone.get()),
            }
        );
        if !self.known.insert(subnet) {
            // Given out before: it waits in one of the two lists. A restart holds its slots
            // before anything was given out, so neither is walked there.
            self.free.retain(|free| *free != subnet);
            self.cooling.retain(|(cooling, _)| *cooling != subnet);
        }
        self.zones.insert(u32::from(zone.get()));
        self.live_subnets.insert(subnet);
        Ok(self.generation(zone, subnet))
    }

    /// Retires a generation: its slot was recycled or destroyed. It waits for the sweep; `dirty`
    /// where something of it may still be in the tables.
    pub fn retire(&mut self, generation: SlotGeneration, dirty: bool, now: Instant) {
        if self.live_subnets.remove(generation.subnet) {
            self.waiting.push_back(Waiting {
                retired: Retired { generation, dirty },
                at: now,
            });
        }
    }

    /// Retired generations waiting for the sweep.
    pub fn waiting_for_sweep(&self) -> usize {
        self.waiting.len()
    }

    /// Whether generations come back without a slot given back: swept, or cooled.
    pub fn comes_back(&self) -> bool {
        !self.waiting.is_empty() || !self.cooling.is_empty()
    }

    /// When the oldest retired generation was retired.
    pub fn oldest_retired(&self) -> Option<Instant> {
        self.waiting.front().map(|waiting| waiting.at)
    }

    /// When a pass over the retired generations is due by time alone; none where none waits. In
    /// the past where one is due already.
    pub fn sweep_at(&self, now: Instant, pool_spent: bool) -> Option<Instant> {
        let oldest = self.oldest_retired()?;
        Some(match self.again {
            Some((at, _)) => at,
            None if pass_due(self.waiting.len(), Some(oldest), now, pool_spent) => now,
            None => oldest + SWEEP_AGE,
        })
    }

    /// Whether a pass over the retired generations is due: [`pass_due`], or, after a pass that
    /// left some of them waiting, once the wait it set is over.
    pub fn sweep_due(&self, now: Instant, pool_spent: bool) -> bool {
        self.sweep_at(now, pool_spent).is_some_and(|at| at <= now)
    }

    /// The retired generations a sweep pass takes: up to `limit`, oldest first. They stay held
    /// until [`Ipam::pass_ended`].
    pub fn sweep_batch(&mut self, limit: usize) -> Vec<Retired> {
        let count = limit.min(self.waiting.len());
        self.passing += count;
        self.waiting
            .drain(..count)
            .map(|waiting| waiting.retired)
            .collect()
    }

    /// A pass over a [`Ipam::sweep_batch`] ended. What is `done` left nothing: its zones are free
    /// now, its addresses after the reuse delay. What failed `alone` is set apart. The rest
    /// waits, before every other generation, for a pass [`SWEEP_RETRY`] later; where nothing was
    /// done the wait doubles each time, up to [`SWEEP_RETRY_MOST`].
    pub fn pass_ended(&mut self, pass: &Halved<Retired>, now: Instant) {
        let ended = pass.done.len() + pass.alone.len() + pass.again.len();
        self.passing = self.passing.saturating_sub(ended);
        self.swept(&pass.done, now);
        if !pass.alone.is_empty() {
            self.apart.generations.extend_from_slice(&pass.alone);
            self.apart.due.get_or_insert(now + SWEEP_APART);
        }
        for retired in pass.again.iter().rev() {
            self.waiting.push_front(Waiting {
                retired: *retired,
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

    fn swept(&mut self, generations: &[Retired], now: Instant) {
        for Retired { generation, .. } in generations {
            self.zones.remove(u32::from(generation.zone.get()));
            self.cooling.push_back((generation.subnet, now));
        }
    }

    /// Holds back `zone`, of which the purge at start could not delete an object, before any
    /// generation is given out: it is set apart. Answers whether it was free.
    pub fn hold_back(&mut self, zone: u16, now: Instant) -> bool {
        let held = zone != 0 && self.zones.insert(u32::from(zone)) && self.apart.zones.insert(zone);
        if held {
            self.apart.due.get_or_insert(now + SWEEP_APART);
        }
        held
    }

    /// When what was set apart is swept again; none where nothing is.
    pub fn apart_at(&self) -> Option<Instant> {
        self.apart.due
    }

    /// The pass over everything set apart, where one is due. [`Ipam::apart_ended`] ends it.
    pub fn apart_pass(&self, now: Instant) -> Option<SweepPass> {
        if self.apart.due.is_none_or(|due| now < due) {
            return None;
        }
        Some(
            SweepPass::new(self.set_apart_generations())
                .with_stale(self.apart.zones.iter().copied()),
        )
    }

    fn set_apart_generations(&self) -> Vec<SlotGeneration> {
        let apart = self.apart.generations.iter();
        apart.map(|retired| retired.generation).collect()
    }

    /// The pass over what was set apart ended: the zones of `kept` stay apart for the next one,
    /// [`SWEEP_APART`] later, and all else is given out again. Answers how much was.
    pub fn apart_ended(&mut self, kept: &BTreeSet<u16>, now: Instant) -> usize {
        let before = self.apart.len();
        let mut apart = std::mem::take(&mut self.apart);
        let (stay, freed): (Vec<_>, Vec<_>) = apart
            .generations
            .into_iter()
            .partition(|retired| kept.contains(&retired.generation.zone.get()));
        self.swept(&freed, now);
        apart.generations = stay;
        apart.zones.retain(|zone| {
            let stays = kept.contains(zone);
            if !stays {
                self.zones.remove(u32::from(*zone));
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
        // A zone is 16 bits wide.
        let zones = self.zones.iter().map(|zone| zone as u16);
        zones.filter_map(|zone| Zone::new(zone).ok())
    }

    /// Addresses given out before their delay was over.
    pub fn given_early(&self) -> u64 {
        self.early
    }

    /// How many subnets are in each state.
    pub fn counts(&self) -> IpamCounts {
        let live = self.live_subnets.held as u64;
        let retired = self.waiting.len() + self.passing + self.apart.generations.len();
        let sweeping = retired as u64;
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

    fn take_subnet(&mut self, now: Instant) -> Option<u32> {
        if let Some(fresh) = self.known.free_from(self.next_subnet) {
            self.known.insert(fresh);
            self.next_subnet = (fresh + 1) % self.subnets;
            return Some(fresh);
        }
        if let Some(subnet) = self.free.pop_front() {
            return Some(subnet);
        }
        let (subnet, at) = self.cooling.front().copied()?;
        if now.saturating_duration_since(at) < EARLY_REUSE {
            return None;
        }
        self.cooling.pop_front();
        self.early += 1;
        Some(subnet)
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
