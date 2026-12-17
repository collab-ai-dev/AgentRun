//! The record of one address space's mappings: each mapping's place, protection, backing and
//! marks, the reserved ranges, the cut, the free-range search and the join of records that agree.
//!
//! The record never changes before the guest kernel's address space did: a caller makes the
//! change through the space first, then here. A change joins no records (the `[heap]` growth
//! aside); the count of mappings joins them on demand.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::platform::HostFd;

/// The page size.
pub const PAGE: u64 = 4096;
/// The top of user space: the first address past the last page an application may map.
pub const USER_TOP: u64 = agentrun_aspace_sys::abi::USER_TOP;
/// The lowest address the placement gives.
pub const LOWEST: u64 = 0x1_0000;
/// `vm.max_map_count` at the sentry's start.
pub const MAX_MAP_COUNT: usize = 65_530;
/// 2 MiB, the huge-page alignment.
pub const HUGE: u64 = 2 << 20;

pub const PROT_NONE: u32 = 0;
pub const PROT_READ: u32 = 1;
pub const PROT_WRITE: u32 = 2;
pub const PROT_EXEC: u32 = 4;

/// `x` rounded up to a page, `None` when that overflows.
pub const fn page_up(x: u64) -> Option<u64> {
    match x.checked_add(PAGE - 1) {
        Some(v) => Some(v & !(PAGE - 1)),
        None => None,
    }
}

/// `x` rounded down to a page.
pub const fn page_down(x: u64) -> u64 {
    x & !(PAGE - 1)
}

/// Whether `x` is page aligned.
pub const fn aligned(x: u64) -> bool {
    x & (PAGE - 1) == 0
}

/// The names of the special records.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Named {
    Heap,
    Stack,
    Vdso,
    Vvar,
    VvarVclock,
}

impl Named {
    /// The name `maps` shows.
    pub const fn name(self) -> &'static [u8] {
        match self {
            Named::Heap => b"[heap]",
            Named::Stack => b"[stack]",
            Named::Vdso => b"[vdso]",
            Named::Vvar => b"[vvar]",
            Named::VvarVclock => b"[vvar_vclock]",
        }
    }

    /// The vDSO's three records, which count in the mapped bytes as the kernel's special mappings.
    pub const fn is_vdso(self) -> bool {
        matches!(self, Named::Vdso | Named::Vvar | Named::VvarVclock)
    }
}

/// The file behind a file mapping.
#[derive(Clone, Debug)]
pub struct MapFile {
    /// The real descriptor: two mappings of one file agree only when they hold one descriptor
    /// object.
    pub fd: HostFd,
    pub path: Arc<[u8]>,
    pub dev: u64,
    pub ino: u64,
    /// The System V segment the file is, if it is one.
    pub sysv: Option<i32>,
}

/// What a mapping maps.
#[derive(Clone, Debug)]
pub enum Backing {
    /// Private anonymous memory.
    Anon,
    /// Shared anonymous memory: an object ID from a global counter, kept across fork, used as a
    /// futex key. `/dev/zero` maps this way.
    Shared { object: u64 },
    /// A named record.
    Named(Named),
    /// A file.
    File(Arc<MapFile>),
}

impl Backing {
    /// Whether two backings are of one object (the offsets aside).
    fn same_object(&self, other: &Backing) -> bool {
        match (self, other) {
            (Backing::Anon, Backing::Anon) => true,
            (Backing::Shared { object: a }, Backing::Shared { object: b }) => a == b,
            (Backing::File(a), Backing::File(b)) => {
                a.sysv.is_none() && b.sysv.is_none() && Arc::ptr_eq(a.fd.number(), b.fd.number())
            }
            _ => false,
        }
    }

    /// Whether the offset of the backing counts (a split moves it).
    const fn has_offset(&self) -> bool {
        matches!(self, Backing::Shared { .. } | Backing::File(_))
    }
}

/// One mapping record.
#[derive(Clone, Debug)]
pub struct Mapping {
    pub start: u64,
    pub end: u64,
    pub prot: u32,
    pub shared: bool,
    pub backing: Backing,
    /// The offset of `start` in the backing's object.
    pub offset: u64,
    /// The NUMA policy word (mode and flags), 0 for the default.
    pub policy: u32,
    /// The anonymous name of `PR_SET_VMA`.
    pub name: Option<Arc<[u8]>>,
    pub locked: bool,
    pub may_write: bool,
    pub may_exec: bool,
    pub dont_fork: bool,
    pub dont_dump: bool,
}

impl Mapping {
    /// A private anonymous mapping that may write and execute.
    pub fn anon(start: u64, end: u64, prot: u32) -> Mapping {
        Mapping {
            start,
            end,
            prot,
            shared: false,
            backing: Backing::Anon,
            offset: 0,
            policy: 0,
            name: None,
            locked: false,
            may_write: true,
            may_exec: true,
            dont_fork: false,
            dont_dump: false,
        }
    }

    /// A named record.
    pub fn named(start: u64, end: u64, prot: u32, named: Named) -> Mapping {
        Mapping {
            backing: Backing::Named(named),
            ..Mapping::anon(start, end, prot)
        }
    }

    pub const fn len(&self) -> u64 {
        self.end - self.start
    }

    pub const fn is_empty(&self) -> bool {
        self.end <= self.start
    }

    /// The record's name, when it is named.
    pub const fn named_as(&self) -> Option<Named> {
        match self.backing {
            Backing::Named(n) => Some(n),
            _ => None,
        }
    }

    pub fn is_stack(&self) -> bool {
        self.named_as() == Some(Named::Stack)
    }

    /// Data: a private mapping with write protection that is not `[stack]`.
    pub fn is_data(&self) -> bool {
        !self.shared && self.prot & PROT_WRITE != 0 && !self.is_stack()
    }

    /// Whether `next`, which must start where this record ends, agrees with this one: the same
    /// protection, sharing, policy, name and marks, and a backing that continues. A named record
    /// never joins.
    pub fn agrees_with(&self, next: &Mapping) -> bool {
        if self.end != next.start
            || self.prot != next.prot
            || self.shared != next.shared
            || self.policy != next.policy
            || self.name != next.name
            || self.locked != next.locked
            || self.may_write != next.may_write
            || self.may_exec != next.may_exec
            || self.dont_fork != next.dont_fork
            || self.dont_dump != next.dont_dump
            || !self.backing.same_object(&next.backing)
        {
            return false;
        }
        !self.backing.has_offset() || self.offset.checked_add(self.len()) == Some(next.offset)
    }

    /// The part of the record in `[start, end)`, its offset moved with it.
    pub fn part(&self, start: u64, end: u64) -> Mapping {
        let start = start.max(self.start);
        let end = end.min(self.end);
        let mut m = self.clone();
        if self.backing.has_offset() {
            m.offset = self.offset.wrapping_add(start - self.start);
        }
        m.start = start;
        m.end = end.max(start);
        m
    }
}

/// The per-image places a placement uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    /// Where a top-down search starts.
    pub mmap_top: u64,
    /// The base of a position-independent program.
    pub pie_base: u64,
    /// Where the stack search starts.
    pub stack_ceiling: u64,
    /// The random gap above the program's end where `brk` starts.
    pub brk_gap: u64,
}

impl Default for Layout {
    fn default() -> Layout {
        Layout {
            mmap_top: USER_TOP - (128 << 20),
            pie_base: super::place::PIE_BASE,
            stack_ceiling: super::place::STACK_TOP,
            brk_gap: 0,
        }
    }
}

/// An address map: the record of one address space.
#[derive(Debug, Default)]
pub struct AddressMap {
    records: BTreeMap<u64, Mapping>,
    /// The sentry's executable ranges and the vDSO with its margins; each also guards the page
    /// below it.
    pub reserved: Vec<(u64, u64)>,
    mapped: u64,
    /// The peak of the mapped bytes.
    pub peak: u64,
    /// The peak resident pages, recorded at the end.
    pub peak_resident: u64,
    pub brk_start: u64,
    pub brk_end: u64,
    pub layout: Layout,
    /// `MCL_FUTURE`: every new mapping is locked.
    pub mcl_future: bool,
    /// `membarrier` registrations.
    pub membarrier: u32,
    /// The file bytes of the program's highest segment, which `brk` counts against
    /// `RLIMIT_DATA`.
    pub data_len: u64,
    pub code: (u64, u64),
    pub data: (u64, u64),
    pub args: (u64, u64),
    pub env: (u64, u64),
    pub stack: (u64, u64),
    /// The auxiliary vector, to its null entry.
    pub auxv: Vec<(u64, u64)>,
    /// The vDSO's text, 0 for none.
    pub vdso: u64,
    /// The AIO contexts of the address space, by the address of each one's page.
    pub aio: crate::io::aio::Contexts,
}

impl AddressMap {
    /// An empty map with these reserved ranges.
    pub fn new(reserved: Vec<(u64, u64)>) -> AddressMap {
        AddressMap {
            reserved,
            ..AddressMap::default()
        }
    }

    /// Records the vDSO whose two text pages start at `text`: `[vvar]` (4 pages) and
    /// `[vvar_vclock]` (2 pages) right below it, and 64 pages reserved on each side.
    pub fn add_vdso(&mut self, text: u64) {
        if !(70 * PAGE..=USER_TOP - 2 * PAGE).contains(&text) {
            return;
        }
        let vvar = text - 6 * PAGE;
        let mut v = Mapping::named(vvar, text - 2 * PAGE, PROT_READ, Named::Vvar);
        v.may_write = false;
        v.may_exec = false;
        v.dont_dump = true;
        let mut c = Mapping::named(text - 2 * PAGE, text, PROT_READ, Named::VvarVclock);
        c.may_write = false;
        c.may_exec = false;
        c.dont_dump = true;
        let d = Mapping::named(text, text + 2 * PAGE, PROT_READ | PROT_EXEC, Named::Vdso);
        self.cut(vvar, text + 2 * PAGE);
        self.insert(v);
        self.insert(c);
        self.insert(d);
        let low = vvar - 64 * PAGE;
        let high = (text + 2 * PAGE + 64 * PAGE).min(USER_TOP);
        self.reserved.push((low, high));
        self.vdso = text;
    }

    /// The mapped bytes: the sum of every record's length.
    pub fn mapped(&self) -> u64 {
        self.mapped
    }

    /// The count of records.
    pub fn count(&self) -> usize {
        self.records.len()
    }

    /// Every record in address order.
    pub fn iter(&self) -> impl Iterator<Item = &Mapping> {
        self.records.values()
    }

    /// The record that holds `addr`.
    pub fn find(&self, addr: u64) -> Option<&Mapping> {
        self.records
            .range(..=addr)
            .next_back()
            .map(|(_, m)| m)
            .filter(|m| m.end > addr)
    }

    /// The record that starts at `addr`.
    pub fn starting_at(&self, addr: u64) -> Option<&Mapping> {
        self.records.get(&addr)
    }

    /// The records that overlap `[start, end)`, in address order.
    pub fn overlapping(&self, start: u64, end: u64) -> impl Iterator<Item = &Mapping> {
        let first = self
            .records
            .range(..start)
            .next_back()
            .filter(|(_, m)| m.end > start)
            .map(|(&k, _)| k)
            .unwrap_or(start);
        self.records
            .range(first..end.max(first))
            .map(|(_, m)| m)
            .filter(move |m| m.end > start && m.start < end)
    }

    /// Whether every byte of `[start, end)` lies in a record the application may write: no hole
    /// and no record without `PROT_WRITE`.
    pub fn writable(&self, start: u64, end: u64) -> bool {
        let mut at = start;
        for m in self.overlapping(start, end) {
            if m.start > at || m.prot & PROT_WRITE == 0 {
                return false;
            }
            at = m.end;
            if at >= end {
                return true;
            }
        }
        at >= end
    }

    /// Whether a record overlaps `[start, end)`.
    pub fn any_overlap(&self, start: u64, end: u64) -> bool {
        self.overlapping(start, end).next().is_some()
    }

    /// Whether `[start, end)` touches a reserved range; `guard` counts the page below each.
    pub fn reserved_hit(&self, start: u64, end: u64, guard: bool) -> bool {
        self.reserved.iter().any(|&(lo, hi)| {
            let lo = if guard { lo.saturating_sub(PAGE) } else { lo };
            start < hi && end > lo
        })
    }

    /// Whether `[start, end)` is free: no record, no reserved range and no guard page.
    pub fn free(&self, start: u64, end: u64) -> bool {
        !self.any_overlap(start, end) && !self.reserved_hit(start, end, true)
    }

    /// The first address of `[start, end)` that no record holds, if any.
    pub fn first_hole(&self, start: u64, end: u64) -> Option<u64> {
        let mut at = start;
        for m in self.overlapping(start, end) {
            if m.start > at {
                return Some(at);
            }
            at = m.end;
        }
        (at < end).then_some(at)
    }

    /// Enters a record. The caller made room for it: a record that overlaps another is not
    /// entered and answers false.
    pub fn insert(&mut self, m: Mapping) -> bool {
        if m.is_empty() || self.any_overlap(m.start, m.end) {
            return false;
        }
        self.mapped += m.len();
        self.peak = self.peak.max(self.mapped);
        self.records.insert(m.start, m);
        true
    }

    fn take(&mut self, start: u64) -> Option<Mapping> {
        let m = self.records.remove(&start)?;
        self.mapped -= m.len();
        Some(m)
    }

    fn put(&mut self, m: Mapping) {
        if m.is_empty() {
            return;
        }
        self.mapped += m.len();
        self.peak = self.peak.max(self.mapped);
        self.records.insert(m.start, m);
    }

    /// The cut of `[start, end)`: the highest record below `end` that ends after `start` is
    /// taken out and its parts outside the range go back, until nothing overlaps. Answers the
    /// bytes removed.
    pub fn cut(&mut self, start: u64, end: u64) -> u64 {
        let mut removed = 0;
        if end <= start {
            return 0;
        }
        loop {
            let found = self
                .records
                .range(..end)
                .next_back()
                .filter(|(_, m)| m.end > start)
                .map(|(&k, _)| k);
            let Some(key) = found else {
                return removed;
            };
            let Some(m) = self.take(key) else {
                return removed;
            };
            if m.start < start {
                self.put(m.part(m.start, start));
            }
            if m.end > end {
                self.put(m.part(end, m.end));
            }
            removed += m.end.min(end) - m.start.max(start);
        }
    }

    /// Splits the record that holds `addr` inside it, if any, so a record starts at `addr`.
    pub fn split_at(&mut self, addr: u64) {
        let found = self
            .records
            .range(..addr)
            .next_back()
            .filter(|(_, m)| m.end > addr)
            .map(|(&k, _)| k);
        let Some(key) = found else {
            return;
        };
        // In place: the lower part keeps its key, and only the upper part is inserted; the bytes
        // mapped do not change.
        if let Some(m) = self.records.get_mut(&key) {
            let upper = m.part(addr, m.end);
            m.end = addr;
            self.records.insert(upper.start, upper);
        }
    }

    /// The splits a change of `[start, end)` makes: each end that falls inside a record.
    pub fn splits(&self, start: u64, end: u64) -> usize {
        let inside = |a: u64| self.find(a).is_some_and(|m| m.start < a);
        usize::from(inside(start)) + usize::from(end > start && inside(end))
    }

    /// Changes every record in `[start, end)`, split at both ends first; holes are passed over.
    pub fn update(&mut self, start: u64, end: u64, mut f: impl FnMut(&mut Mapping)) {
        if end <= start {
            return;
        }
        // One record that is exactly the range changes alone.
        if let Some(m) = self.records.get_mut(&start)
            && m.end == end
        {
            f(m);
            return;
        }
        self.split_at(start);
        self.split_at(end);
        for (_, m) in self.records.range_mut(start..end) {
            f(m);
        }
    }

    /// Joins every record with the one before it where the two agree, over the whole map; the
    /// joined records stay.
    pub fn join_all(&mut self) {
        let old = std::mem::take(&mut self.records);
        let mut cur: Option<Mapping> = None;
        for (_, m) in old {
            cur = match cur {
                Some(mut c) if c.agrees_with(&m) => {
                    c.end = m.end;
                    Some(c)
                }
                Some(c) => {
                    self.records.insert(c.start, c);
                    Some(m)
                }
                None => Some(m),
            };
        }
        if let Some(c) = cur {
            self.records.insert(c.start, c);
        }
    }

    /// The count of mappings as the kernel holds them: runs of records that agree. Changes
    /// nothing.
    /// The records as the kernel would show them: each run of records that agree folded into
    /// one (the display counterpart of `joined_count`).
    pub fn joined(&self) -> Vec<Mapping> {
        let mut out: Vec<Mapping> = Vec::with_capacity(self.records.len());
        for m in self.records.values() {
            match out.last_mut() {
                Some(c) if c.agrees_with(m) => c.end = m.end,
                _ => out.push(m.clone()),
            }
        }
        out
    }

    pub fn joined_count(&self) -> usize {
        let mut n = 0;
        let mut prev: Option<&Mapping> = None;
        for m in self.records.values() {
            if !prev.is_some_and(|p| p.agrees_with(m)) {
                n += 1;
            }
            prev = Some(m);
        }
        n
    }

    /// Whether the count of records plus `extra` passes `limit`, after a join of the records
    /// when the plain count would refuse. `splits` names a range whose splits count beside.
    pub fn over_count(&mut self, extra: usize, splits: Option<(u64, u64)>, limit: usize) -> bool {
        let total = |m: &AddressMap| m.count() + extra + splits.map_or(0, |(s, e)| m.splits(s, e));
        if total(self) <= limit {
            return false;
        }
        self.join_all();
        total(self) > limit
    }

    /// The lowest blocker of `[start, end)`: the start of the lowest record that overlaps, or of
    /// a reserved range extended one page down.
    fn lowest_blocker(&self, start: u64, end: u64) -> Option<u64> {
        let rec = self.overlapping(start, end).next().map(|m| m.start);
        let res = self
            .reserved
            .iter()
            .map(|&(lo, hi)| (lo.saturating_sub(PAGE), hi))
            .filter(|&(lo, hi)| start < hi && end > lo)
            .map(|(lo, _)| lo)
            .min();
        match (rec, res) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// The highest end of a blocker of `[start, end)`.
    fn highest_blocker_end(&self, start: u64, end: u64) -> Option<u64> {
        let rec = self.overlapping(start, end).last().map(|m| m.end);
        let res = self
            .reserved
            .iter()
            .map(|&(lo, hi)| (lo.saturating_sub(PAGE), hi))
            .filter(|&(lo, hi)| start < hi && end > lo)
            .map(|(_, hi)| hi)
            .max();
        rec.max(res)
    }

    /// The free-range search, top-down from `top`: the place of `len` bytes (a page multiple)
    /// that ends highest at or below `top`, or `None` below the lowest placed address.
    pub fn find_free(&self, len: u64, top: u64) -> Option<u64> {
        if len == 0 || !aligned(len) {
            return None;
        }
        let mut end = page_down(top.min(USER_TOP));
        loop {
            let start = end.checked_sub(len)?;
            if start < LOWEST {
                return None;
            }
            match self.lowest_blocker(start, end) {
                None => return Some(start),
                Some(b) => end = page_down(b),
            }
        }
    }

    /// A search with the huge-page rule: `len + 2 MiB` is searched, and the place within it
    /// equals `offset` modulo 2 MiB. `None` when no room holds the larger range.
    pub fn find_free_huge(&self, len: u64, top: u64, offset: u64) -> Option<u64> {
        let low = self.find_free(len.checked_add(HUGE)?, top)?;
        let rem = offset.wrapping_sub(low) & (HUGE - 1);
        Some(if rem == 0 { low + HUGE } else { low + rem })
    }

    /// A bottom-up search in `[low, high)`.
    pub fn find_free_up(&self, len: u64, low: u64, high: u64) -> Option<u64> {
        if len == 0 || !aligned(len) {
            return None;
        }
        let mut start = page_up(low.max(LOWEST))?;
        loop {
            let end = start.checked_add(len)?;
            if end > high {
                return None;
            }
            match self.highest_blocker_end(start, end) {
                None => return Some(start),
                Some(e) => start = page_up(e)?,
            }
        }
    }

    /// The pages of the records that carry the lock mark.
    pub fn locked_pages(&self) -> u64 {
        self.iter()
            .filter(|m| m.locked)
            .map(|m| m.len() / PAGE)
            .sum()
    }

    /// The locked pages within `[start, end)`.
    pub fn locked_pages_in(&self, start: u64, end: u64) -> u64 {
        self.overlapping(start, end)
            .filter(|m| m.locked)
            .map(|m| (m.end.min(end) - m.start.max(start)) / PAGE)
            .sum()
    }

    /// The pages of data.
    pub fn data_pages(&self) -> u64 {
        self.iter()
            .filter(|m| m.is_data())
            .map(|m| m.len() / PAGE)
            .sum()
    }

    /// The bytes of `[start, end)` that records hold.
    pub fn bytes_in(&self, start: u64, end: u64) -> u64 {
        self.overlapping(start, end)
            .map(|m| m.end.min(end) - m.start.max(start))
            .sum()
    }

    /// The data bytes of `[start, end)`.
    pub fn data_bytes_in(&self, start: u64, end: u64) -> u64 {
        self.overlapping(start, end)
            .filter(|m| m.is_data())
            .map(|m| m.end.min(end) - m.start.max(start))
            .sum()
    }

    /// The record a fork's child starts with: the parent's less the don't-fork mappings, with
    /// no lock mark and no `MCL_FUTURE`, no AIO context, and the peaks reset.
    pub fn fork_copy(&self) -> AddressMap {
        let mut child = AddressMap {
            records: BTreeMap::new(),
            reserved: self.reserved.clone(),
            mapped: 0,
            peak: 0,
            peak_resident: 0,
            brk_start: self.brk_start,
            brk_end: self.brk_end,
            layout: self.layout,
            mcl_future: false,
            membarrier: self.membarrier,
            data_len: self.data_len,
            code: self.code,
            data: self.data,
            args: self.args,
            env: self.env,
            stack: self.stack,
            auxv: self.auxv.clone(),
            vdso: self.vdso,
            aio: crate::io::aio::Contexts::new(),
        };
        for m in self.iter().filter(|m| !m.dont_fork) {
            let mut m = m.clone();
            m.locked = false;
            child.put(m);
        }
        child.peak = child.mapped;
        child
    }

    /// Checks the record's invariants: records sorted, not empty, not overlapping, the mapped
    /// bytes their sum. Tests only.
    #[cfg(test)]
    pub fn check(&self) -> Result<(), String> {
        let mut prev_end = 0;
        let mut sum = 0;
        for (&k, m) in &self.records {
            if k != m.start || m.is_empty() || m.start < prev_end {
                return Err(format!("bad record {:#x}..{:#x}", m.start, m.end));
            }
            prev_end = m.end;
            sum += m.len();
        }
        if sum != self.mapped {
            return Err(format!("mapped {} but records hold {sum}", self.mapped));
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "record.test.rs"]
mod tests;
