//! Marks: the admission marks of a node's range and their ledger, the generation marks of slots,
//! the fixed marks of the hub, and the host-wide claim of a mark range.

use std::fmt;
use std::str::FromStr;

use agentrun_identity::NodeId;
use snafu::{OptionExt, ensure};

use crate::error::{
    ClaimRefusedSnafu, EpochRetiringSnafu, InvalidSettingSnafu, MarksSpentSnafu, NetError, Result,
};
use crate::names::CLAIM_TABLE_PREFIX;

/// The bit every admission mark holds and no other mark does.
pub const ADMISSION_BIT: u32 = 0x8000_0000;

/// The base of every generation mark: `0x00100000 | zone`.
pub const GENERATION_BASE: u32 = 0x0010_0000;

/// The packet mark of what the hub hands to its own stack, whatever its destination: a guest's
/// datagram for the transparent UDP listener, and its echo request.
pub const LOCAL_DELIVERY: u32 = 0x0020_0000;

/// The marks a ledger reserves at once before it hands one out.
pub const RESERVATION_BLOCK: u64 = 1_024;

/// The most marks at an epoch's end that a live policy update takes none of.
pub const KEPT_FOR_STARTS: u64 = 1_024;

/// A conntrack zone: unique on the node; zone 0 is the uplink's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Zone(u16);

impl Zone {
    /// A slot generation's zone: 1 to 65,535.
    pub fn new(zone: u16) -> Result<Self> {
        ensure!(
            zone != 0,
            InvalidSettingSnafu {
                reason: "zone 0 is the uplink's"
            }
        );
        Ok(Zone(zone))
    }

    /// The zone's number.
    pub const fn get(self) -> u16 {
        self.0
    }

    /// The generation's listener port, which is its zone.
    pub const fn listener_port(self) -> u16 {
        self.0
    }

    /// The generation mark of this zone.
    pub const fn mark(self) -> GenerationMark {
        GenerationMark(GENERATION_BASE | self.0 as u32)
    }
}

/// A slot generation's packet mark: `0x00100000 | zone`, never the admission bit.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GenerationMark(u32);

impl GenerationMark {
    /// The mark's value.
    pub const fn get(self) -> u32 {
        self.0
    }

    /// The zone the mark derives from.
    pub const fn zone(self) -> Zone {
        Zone((self.0 & 0xffff) as u16)
    }

    /// The generation mark of a value, where it is one.
    pub fn from_value(value: u32) -> Option<Self> {
        (value & !0xffff == GENERATION_BASE && value & 0xffff != 0).then_some(GenerationMark(value))
    }
}

impl fmt::Debug for GenerationMark {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "GenerationMark({:#010x})", self.0)
    }
}

/// A node's admission mark range, `{prefix, mask}`: the mask holds the top bit and is one
/// contiguous run of high bits other than all of them; the prefix lies inside the mask and holds
/// the top bit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MarkRange {
    prefix: u32,
    mask: u32,
}

impl MarkRange {
    /// The default range: every mark with the top bit.
    pub const DEFAULT: MarkRange = MarkRange {
        prefix: ADMISSION_BIT,
        mask: ADMISSION_BIT,
    };

    /// Checks a range.
    pub fn new(prefix: u32, mask: u32) -> Result<Self> {
        let contiguous = mask.leading_ones() + mask.trailing_zeros() == 32;
        ensure!(
            mask & ADMISSION_BIT != 0 && mask != u32::MAX && contiguous,
            InvalidSettingSnafu {
                reason: format!(
                    "the mark mask {mask:#010x} is not one run of high bits holding the top bit"
                ),
            }
        );
        ensure!(
            prefix & !mask == 0 && prefix & ADMISSION_BIT != 0,
            InvalidSettingSnafu {
                reason: format!(
                    "the mark prefix {prefix:#010x} is outside its mask or lacks the top bit"
                ),
            }
        );
        Ok(MarkRange { prefix, mask })
    }

    /// The prefix.
    pub const fn prefix(self) -> u32 {
        self.prefix
    }

    /// The mask.
    pub const fn mask(self) -> u32 {
        self.mask
    }

    /// The largest ordinal: the complement of the mask.
    pub const fn max_ordinal(self) -> u64 {
        (!self.mask) as u64
    }

    /// The mark of `ordinal`, 1 to [`MarkRange::max_ordinal`].
    pub fn mark(self, ordinal: u64) -> Option<AdmissionMark> {
        (ordinal >= 1 && ordinal <= self.max_ordinal())
            .then_some(AdmissionMark(self.prefix | ordinal as u32))
    }

    /// Whether `mark` is in the range.
    pub const fn contains(self, mark: u32) -> bool {
        mark & self.mask == self.prefix
    }

    /// Whether two ranges share a mark.
    pub const fn overlaps(self, other: MarkRange) -> bool {
        (self.prefix ^ other.prefix) & (self.mask & other.mask) == 0
    }
}

/// An admission's socket mark: unique within a network epoch, never reused in it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AdmissionMark(u32);

impl AdmissionMark {
    /// A mark of `range`.
    pub fn new(range: MarkRange, mark: u32) -> Result<Self> {
        ensure!(
            range.contains(mark) && mark & !range.mask() != 0,
            InvalidSettingSnafu {
                reason: format!("{mark:#010x} is no admission mark of the node's range"),
            }
        );
        Ok(AdmissionMark(mark))
    }

    /// The mark's value.
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl fmt::Debug for AdmissionMark {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "AdmissionMark({:#010x})", self.0)
    }
}

/// A network epoch: the span in which a mark names one admission. Its text is `e<number>`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NetworkEpoch(u64);

impl NetworkEpoch {
    /// The epoch of a number, from 1.
    pub fn new(epoch: u64) -> Result<Self> {
        ensure!(
            epoch >= 1,
            InvalidSettingSnafu {
                reason: "network epochs count from 1"
            }
        );
        Ok(NetworkEpoch(epoch))
    }

    /// The epoch's number.
    pub const fn get(self) -> u64 {
        self.0
    }

    /// The next epoch.
    pub fn next(self) -> NetworkEpoch {
        NetworkEpoch(self.0.saturating_add(1))
    }
}

impl fmt::Display for NetworkEpoch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "e{}", self.0)
    }
}

impl fmt::Debug for NetworkEpoch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "NetworkEpoch(e{})", self.0)
    }
}

impl FromStr for NetworkEpoch {
    type Err = NetError;

    fn from_str(text: &str) -> Result<Self> {
        let number = text
            .strip_prefix('e')
            .filter(|digits| {
                !digits.is_empty()
                    && digits.bytes().all(|b| b.is_ascii_digit())
                    && !digits.starts_with('0')
            })
            .and_then(|digits| digits.parse::<u64>().ok())
            .context(InvalidSettingSnafu {
                reason: format!("{text:?} is not a network epoch"),
            })?;
        NetworkEpoch::new(number)
    }
}

/// What the node store keeps of the ledger: the epoch, the host boot it belongs to, and the
/// highest ordinal reserved in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LedgerState {
    /// The epoch.
    pub epoch: NetworkEpoch,
    /// The host boot the epoch belongs to.
    pub boot_id: String,
    /// The highest ordinal reserved; 0 when none is.
    pub high_water: u64,
    /// Whether the epoch is retiring.
    pub retiring: bool,
}

/// What a take from the ledger needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Take {
    /// The mark to hand out.
    Mark(AdmissionMark),
    /// Persist this state first, then [`MarkLedger::reserved`] it and take again.
    Reserve(LedgerState),
}

/// The allocator of admission marks. It hands out marks only from a block the node store
/// recorded as reserved, so a successor that burns the reserved block never repeats a mark
/// within the epoch. Nothing wraps.
#[derive(Clone, Debug)]
pub struct MarkLedger {
    range: MarkRange,
    epoch: NetworkEpoch,
    boot_id: String,
    next: u64,
    reserved: u64,
    retiring: bool,
}

impl MarkLedger {
    /// The ledger at a control process's start. A stored ledger of this host boot keeps its
    /// epoch and burns the block it reserved; one of another boot, or none, starts a fresh epoch.
    pub fn resume(range: MarkRange, stored: Option<&LedgerState>, boot_id: &str) -> MarkLedger {
        match stored {
            Some(state) if state.boot_id == boot_id => MarkLedger {
                range,
                epoch: state.epoch,
                boot_id: boot_id.to_string(),
                next: state.high_water.saturating_add(1),
                reserved: state.high_water,
                retiring: state.retiring,
            },
            Some(state) => MarkLedger::fresh(range, state.epoch.next(), boot_id),
            None => MarkLedger::fresh(range, NetworkEpoch(1), boot_id),
        }
    }

    fn fresh(range: MarkRange, epoch: NetworkEpoch, boot_id: &str) -> MarkLedger {
        MarkLedger {
            range,
            epoch,
            boot_id: boot_id.to_string(),
            next: 1,
            reserved: 0,
            retiring: false,
        }
    }

    /// The epoch.
    pub fn epoch(&self) -> NetworkEpoch {
        self.epoch
    }

    /// The range.
    pub fn range(&self) -> MarkRange {
        self.range
    }

    /// Whether the epoch is retiring.
    pub fn retiring(&self) -> bool {
        self.retiring
    }

    /// The state the store must hold now.
    pub fn state(&self) -> LedgerState {
        LedgerState {
            epoch: self.epoch,
            boot_id: self.boot_id.clone(),
            high_water: self.reserved,
            retiring: self.retiring,
        }
    }

    /// Marks never handed out in this epoch.
    pub fn remaining(&self) -> u64 {
        (self.range.max_ordinal() + 1).saturating_sub(self.next)
    }

    /// Whether the marks left are for the admissions of creates, resumes and restores alone: at
    /// most 1,024, or a sixteenth of the range where that is less. A live update that is refused
    /// one leaves its guest the network it had; a create that finds none has none.
    pub fn kept_for_starts(&self) -> bool {
        let range = self.range.max_ordinal() + 1;
        self.remaining() <= KEPT_FOR_STARTS.min(range / 16)
    }

    /// Whether the start must retire the epoch: at most 1/1024 of the range is left, or a
    /// retirement was left unfinished.
    pub fn should_retire(&self) -> bool {
        self.retiring || self.remaining().saturating_mul(1_024) <= self.range.max_ordinal()
    }

    /// Takes a mark, or asks for a reservation first.
    pub fn take(&mut self) -> Result<Take> {
        ensure!(
            !self.retiring,
            EpochRetiringSnafu {
                epoch: self.epoch.get()
            }
        );
        if self.next > self.range.max_ordinal() {
            return MarksSpentSnafu {
                epoch: self.epoch.get(),
            }
            .fail();
        }
        if self.next > self.reserved {
            return Ok(Take::Reserve(self.reservation()));
        }
        let mark = self.range.mark(self.next).context(MarksSpentSnafu {
            epoch: self.epoch.get(),
        })?;
        self.next += 1;
        Ok(Take::Mark(mark))
    }

    /// The next block's reservation.
    fn reservation(&self) -> LedgerState {
        let high_water = self
            .reserved
            .max(self.next - 1)
            .saturating_add(RESERVATION_BLOCK)
            .min(self.range.max_ordinal());
        LedgerState {
            high_water,
            ..self.state()
        }
    }

    /// The reservation of the next block, once at most half a block is left: recorded before the
    /// block is spent, it keeps no taker of a mark waiting.
    pub fn next_reservation(&self) -> Option<LedgerState> {
        let left = (self.reserved + 1).saturating_sub(self.next);
        let is_due = !self.retiring
            && left <= RESERVATION_BLOCK / 2
            && self.reserved < self.range.max_ordinal();
        is_due.then(|| self.reservation())
    }

    /// Records that the store holds `state`, a reservation of [`MarkLedger::take`] or
    /// [`MarkLedger::next_reservation`].
    pub fn reserved(&mut self, state: &LedgerState) {
        if state.epoch == self.epoch && state.high_water > self.reserved {
            self.reserved = state.high_water;
        }
    }

    /// Records the epoch retiring: every admission closes and no mark is handed out until the
    /// next epoch starts.
    pub fn begin_retirement(&mut self) -> LedgerState {
        self.retiring = true;
        self.state()
    }

    /// Starts the next epoch once nothing of the retiring one holds a socket.
    pub fn next_epoch(&mut self) -> LedgerState {
        *self = MarkLedger::fresh(self.range, self.epoch.next(), &self.boot_id);
        self.state()
    }
}

/// The claim a node holds on the host: its range and its network account, written as the
/// comment of its claim table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Claim {
    /// The node.
    pub node: NodeId,
    /// Its admission mark range.
    pub range: MarkRange,
    /// The network process's account.
    pub net_uid: u32,
}

/// What a start does with the claim tables it found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClaimDecision {
    /// No table of this node: install it.
    Install,
    /// This node's table with the same claim: keep it with whatever is open in it.
    Recover,
}

impl Claim {
    /// The claim table's comment: `v1:<node id>:<prefix>:<mask>:<net uid>`, numbers in decimal.
    pub fn comment(&self) -> String {
        format!(
            "v1:{}:{}:{}:{}",
            self.node,
            self.range.prefix(),
            self.range.mask(),
            self.net_uid
        )
    }

    /// The claim a table's comment states, checked against the table's name.
    pub fn parse(table: &str, comment: Option<&str>) -> Result<Claim> {
        let refuse = |reason: &str| {
            ClaimRefusedSnafu {
                reason: format!("the claim table {table}: {reason}"),
            }
            .build()
        };
        let comment = comment.ok_or_else(|| refuse("it has no comment"))?;
        let fields: Vec<&str> = comment.split(':').collect();
        let [version, node, prefix, mask, uid] = fields[..] else {
            return Err(refuse("its comment has another shape"));
        };
        if version != "v1" {
            return Err(refuse("its comment is of another version"));
        }
        let node = NodeId::parse(node).map_err(|_| refuse("its node does not parse"))?;
        if table.strip_prefix(CLAIM_TABLE_PREFIX) != Some(node.as_str()) {
            return Err(refuse("its node does not match its name"));
        }
        let number = |text: &str| {
            (!text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()))
                .then(|| text.parse::<u32>().ok())
                .flatten()
                .ok_or_else(|| refuse("a number does not parse"))
        };
        let range = MarkRange::new(number(prefix)?, number(mask)?)
            .map_err(|_| refuse("its range is invalid"))?;
        Ok(Claim {
            node,
            range,
            net_uid: number(uid)?,
        })
    }

    /// Decides this node's claim against every claim table on the host, as `(name, comment)`.
    /// A table that does not parse, a claim of this node that differs from this one, and a
    /// claim of another node that overlaps this range or names this account refuse the start.
    pub fn decide<'a>(
        &self,
        tables: impl IntoIterator<Item = (&'a str, Option<&'a str>)>,
    ) -> Result<ClaimDecision> {
        let mut decision = ClaimDecision::Install;
        for (table, comment) in tables {
            if !table.starts_with(CLAIM_TABLE_PREFIX) {
                continue;
            }
            let found = Claim::parse(table, comment)?;
            if found.node == self.node {
                ensure!(
                    found == *self,
                    ClaimRefusedSnafu {
                        reason: "a node does not move its claim while its admissions may be open"
                    }
                );
                decision = ClaimDecision::Recover;
            } else {
                ensure!(
                    !found.range.overlaps(self.range),
                    ClaimRefusedSnafu {
                        reason: format!("node {} holds an overlapping mark range", found.node),
                    }
                );
                ensure!(
                    found.net_uid != self.net_uid,
                    ClaimRefusedSnafu {
                        reason: format!("node {} holds the same network account", found.node),
                    }
                );
            }
        }
        Ok(decision)
    }
}

#[cfg(test)]
#[path = "marks.test.rs"]
mod tests;
