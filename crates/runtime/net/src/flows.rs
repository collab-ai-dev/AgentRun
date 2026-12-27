//! How full the hub's connection tracking table is, whose new flows were refused, and the trim
//! that takes the table back when it fills.
//!
//! The rates of [`crate::hub::HubLimits`] bound how fast a guest's entries come and not how many
//! there are: a guest that sends on each of its flows now and then keeps them all. A trim cuts
//! the guests that hold the most to one level, from entries that carry no connection: the next
//! datagram of a flow makes its entry again.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use agentrun_network_policy::Family;

use crate::conntrack::{CtEntry, TableFill, ct_dump_request, parse_ct_entry};
use crate::error::Result;
use crate::exchange::{DELETES_JOINED, NetlinkQuery};
use crate::hub::{HUB_TABLE, REFUSED_DATAGRAMS, REFUSED_TAPS, REFUSED_TCP};
use crate::marks::DIRECT_ROUTE;
use crate::nft::model::TableRef;

/// The entries a trim leaves every guest: the part of the table each slot has.
pub const TRIM_KEEPS: u64 = 512;

/// The wait after a trim that found nothing to delete; each further one in a row doubles it.
pub const TRIM_WAIT: Duration = Duration::from_secs(20);

/// The longest wait after a trim that found nothing to delete.
pub const TRIM_WAIT_MOST: Duration = Duration::from_secs(300);

/// `TCP_CONNTRACK_ESTABLISHED` to `TCP_CONNTRACK_CLOSE_WAIT`: the states of a connection that
/// carries bytes.
const OPEN_STATES: std::ops::RangeInclusive<u8> = 3..=5;

impl TableFill {
    /// Whether three quarters of the table are taken.
    pub fn is_tight(&self) -> bool {
        self.maximum > 0 && self.entries.saturating_mul(4) >= self.maximum.saturating_mul(3)
    }

    /// The entries past half of the table: what a trim takes.
    pub fn excess(&self) -> u64 {
        self.entries.saturating_sub(self.maximum / 2)
    }
}

/// What a look at the hub found. None of it walks the table.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HubLook {
    /// How full the hub's table is.
    pub fill: TableFill,
    /// The entries of the root namespace's table, where they can be read: the flows the egress
    /// workers carry are there.
    pub root_entries: Option<u64>,
    /// The packets refused as past a guest's rate of new TCP connections, since the hub was made.
    pub refused_tcp: u64,
    /// The packets refused as past a guest's rate of every other new flow, since then.
    pub refused_datagrams: u64,
    /// The TAPs a flow was refused on in the last minute.
    pub refused_taps: Vec<String>,
    /// The packets of egress workers that the root namespace dropped as sent to a destination of
    /// the deny set, since the policy table was made; none where they cannot be read.
    pub denied_dials: Option<u64>,
}

/// Looks at the hub through a netfilter socket of its namespace: three requests.
pub fn look_at_hub(query: &mut NetlinkQuery) -> Result<HubLook> {
    let hub = TableRef::inet(HUB_TABLE);
    let mut look = HubLook {
        fill: query.conntrack_fill()?,
        ..HubLook::default()
    };
    for (name, packets) in query.counters(&hub)? {
        match name.as_str() {
            REFUSED_TCP => look.refused_tcp = packets,
            REFUSED_DATAGRAMS => look.refused_datagrams = packets,
            _ => {}
        }
    }
    look.refused_taps = query.interfaces_in(&hub, REFUSED_TAPS)?;
    Ok(look)
}

/// The zone of the guest an entry may be taken from, where a trim may delete it. A TCP
/// connection that is open carries bytes, and the guest's worker bounds how many there are; the
/// hub bounds the trusted direct flows; an entry in no zone is no guest's.
fn may_go(entry: &CtEntry) -> Option<u16> {
    let zone = entry.zones.find(|_| true)?;
    let open = entry
        .tcp_state
        .is_some_and(|state| OPEN_STATES.contains(&state));
    (!open && entry.mark & DIRECT_ROUTE == 0).then_some(zone)
}

/// What goes from each zone, and the level that stays, for `excess` entries to go from those
/// `held`: the zones that hold the most are cut to one level, never below [`TRIM_KEEPS`].
pub fn surplus_of(held: &HashMap<u16, u64>, excess: u64) -> (HashMap<u16, u64>, u64) {
    let mut most: Vec<u64> = held
        .values()
        .copied()
        .filter(|count| *count > TRIM_KEEPS)
        .collect();
    most.sort_unstable_by(|one, other| other.cmp(one));
    let (mut level, mut sum, mut cut) = (TRIM_KEEPS, 0u64, 0u64);
    let mut next = most.iter().skip(1).copied().chain([TRIM_KEEPS]);
    for count in &most {
        sum += count;
        cut += 1;
        // Cut to the next zone's count, these give enough: the level lies above it.
        if sum - cut * next.next().unwrap_or(TRIM_KEEPS) >= excess {
            level = (sum - excess) / cut;
            break;
        }
    }
    let surplus = held
        .iter()
        .filter(|(_, count)| excess > 0 && **count > level)
        .map(|(zone, count)| (*zone, count - level))
        .collect();
    (surplus, level)
}

/// What a trim did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Trimmed {
    /// The entries deleted.
    pub deleted: u64,
    /// The entries each guest that held more was left.
    pub level: u64,
    /// The zones entries were deleted from, the one that lost the most first.
    pub zones: Vec<(u16, u64)>,
}

/// Takes `excess` entries from the hub's table: one dump counts what each zone holds, a second
/// one deletes through `deletes` what it holds above the level as the entries come, so no more
/// than one datagram of them is held.
pub fn trim_hub(
    dumps: &mut NetlinkQuery,
    deletes: &mut NetlinkQuery,
    excess: u64,
) -> Result<Trimmed> {
    let mut held: HashMap<u16, u64> = HashMap::new();
    for family in [Family::V4, Family::V6] {
        dumps.dump_each(
            |sequence| ct_dump_request(family, None, sequence),
            parse_ct_entry,
            |entry| {
                if let Some(zone) = may_go(&entry) {
                    *held.entry(zone).or_default() += 1;
                }
                Ok(())
            },
        )?;
    }
    let (mut surplus, level) = surplus_of(&held, excess);
    let mut trimmed = Trimmed {
        level,
        ..Trimmed::default()
    };
    let mut taken: HashMap<u16, u64> = HashMap::new();
    let mut batch: Vec<(CtEntry, u16)> = Vec::with_capacity(DELETES_JOINED);
    let mut delete = |batch: &mut Vec<(CtEntry, u16)>| -> Result<()> {
        let refused = deletes.conntrack_delete(batch)?;
        for (_, zone) in batch.iter() {
            *taken.entry(*zone).or_default() += 1;
        }
        for (zone, _) in &refused {
            if let Some(count) = taken.get_mut(zone) {
                *count -= 1;
            }
        }
        trimmed.deleted += (batch.len() - refused.len()) as u64;
        batch.clear();
        Ok(())
    };
    for family in [Family::V4, Family::V6] {
        if surplus.values().all(|left| *left == 0) {
            break;
        }
        dumps.dump_each(
            |sequence| ct_dump_request(family, None, sequence),
            parse_ct_entry,
            |entry| {
                let Some(zone) = may_go(&entry) else {
                    return Ok(());
                };
                let Some(left) = surplus.get_mut(&zone).filter(|left| **left > 0) else {
                    return Ok(());
                };
                *left -= 1;
                batch.push((entry, zone));
                if batch.len() == DELETES_JOINED {
                    delete(&mut batch)?;
                }
                Ok(())
            },
        )?;
        delete(&mut batch)?;
    }
    trimmed.zones = taken.into_iter().filter(|(_, count)| *count > 0).collect();
    trimmed
        .zones
        .sort_unstable_by_key(|(zone, count)| (std::cmp::Reverse(*count), *zone));
    Ok(trimmed)
}

/// When the next trim may run: at once after one that deleted something, and ever later after
/// those that found nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrimPace {
    idle: Option<(Instant, Duration)>,
}

impl TrimPace {
    /// Whether a table this full is trimmed now.
    pub fn is_due(&self, fill: &TableFill, now: Instant) -> bool {
        fill.is_tight() && self.idle.is_none_or(|(until, _)| now >= until)
    }

    /// A trim ended, and deleted this many entries (none where it failed).
    pub fn ended(&mut self, deleted: u64, now: Instant) {
        self.idle = (deleted == 0).then(|| {
            let wait = self
                .idle
                .map_or(TRIM_WAIT, |(_, wait)| (wait * 2).min(TRIM_WAIT_MOST));
            (now + wait, wait)
        });
    }
}

#[cfg(test)]
#[path = "flows.test.rs"]
mod tests;
