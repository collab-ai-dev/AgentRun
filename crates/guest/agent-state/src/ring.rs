//! A stream's last bytes, addressed by offset. A ring keeps a floor of bytes whatever the budget,
//! and grows past it to its most only while the shared budget has room; past what it may keep it
//! drops its oldest bytes, so a detached process never blocks on its output.
//!
//! A long read is kept as it came and handed out as slices of it, so its frames carry the bytes
//! the pipe was read into, never a copy. Short reads are copied behind each other: a stream of
//! short writes costs the memory that the ring counts, and one frame carries many of them.

use std::collections::VecDeque;

use bytes::Bytes;

use crate::budget::ByteBudget;

/// A push below this is copied behind the bytes before it.
const SHORT: usize = 8 << 10;
/// The most bytes that short pushes gather in one chunk.
const GATHERED: usize = 16 << 10;
/// A part of a chunk at least this long is handed out alone; a shorter one with what follows it.
const LONG: usize = 16 << 10;

/// What a ring may keep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RingLimits {
    /// The bytes a ring keeps whatever the budget.
    pub floor: u64,
    /// The most bytes a ring keeps.
    pub max: u64,
}

/// Bytes of a stream that lie behind each other in memory.
#[derive(Debug)]
struct Chunk {
    /// The offset of the first byte.
    start: u64,
    bytes: Kept,
}

#[derive(Debug)]
enum Kept {
    /// One read, as it came.
    Read(Bytes),
    /// Short reads, copied.
    Gathered(Vec<u8>),
}

impl Chunk {
    fn bytes(&self) -> &[u8] {
        match &self.bytes {
            Kept::Read(bytes) => bytes,
            Kept::Gathered(bytes) => bytes,
        }
    }

    fn end(&self) -> u64 {
        self.start + self.bytes().len() as u64
    }
}

/// One output stream's retained bytes, from `start` to `end`.
#[derive(Debug, Default)]
pub struct OutputRing {
    start: u64,
    len: u64,
    /// The chunks that hold a retained byte. The first may begin before `start`.
    chunks: VecDeque<Chunk>,
    /// Bytes taken from the shared budget: what the ring holds past its floor.
    borrowed: u64,
    closed: bool,
}

impl OutputRing {
    /// An empty ring at offset 0.
    pub fn new() -> OutputRing {
        OutputRing::default()
    }

    /// The offset of the first byte kept.
    pub fn start(&self) -> u64 {
        self.start
    }

    /// The offset past the last byte: every byte the stream has produced.
    pub fn end(&self) -> u64 {
        self.start + self.len
    }

    /// Bytes kept.
    pub fn len(&self) -> u64 {
        self.len
    }

    /// Whether the ring keeps no byte.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Bytes taken from the shared budget.
    pub fn borrowed(&self) -> u64 {
        self.borrowed
    }

    /// Whether the stream has ended: no byte follows `end`.
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// The stream ended.
    pub fn close(&mut self) {
        self.closed = true;
    }

    /// The budget a push of `bytes` would want beyond what the ring holds.
    pub fn budget_need(&self, bytes: u64, limits: RingLimits) -> u64 {
        let want = (self.len + bytes)
            .saturating_sub(limits.floor)
            .min(limits.max.saturating_sub(limits.floor));
        want.saturating_sub(self.borrowed)
    }

    /// The bytes kept that a client at `client` has not read.
    fn unread(&self, client: u64) -> u64 {
        self.end().saturating_sub(client.max(self.start))
    }

    /// How many more bytes the stream may produce before it would drop a byte a client at
    /// `client` has not read: a client further behind than what the ring holds, and what `budget`
    /// has left for it up to its most, stops the stream.
    pub fn room_for(&self, client: u64, limits: RingLimits, budget: &ByteBudget) -> u64 {
        let holds = limits.floor.min(limits.max) + self.borrowed;
        let may_hold = holds.saturating_add(budget.available()).min(limits.max);
        may_hold.saturating_sub(self.unread(client))
    }

    /// Appends `data`. Bytes past the floor are taken from `budget` as far as it has room; past
    /// what the ring may then keep, its oldest bytes are dropped, but none that an attached
    /// `client` has not read. Its reader asked for the room before it read, so what another stream
    /// took of the budget meanwhile puts a ring over by one read at most.
    pub fn push(
        &mut self,
        data: Bytes,
        client: Option<u64>,
        limits: RingLimits,
        budget: &ByteBudget,
    ) {
        if data.is_empty() {
            return;
        }
        self.keep(data);
        let need = self.budget_need(0, limits);
        if need > 0 {
            self.borrowed += budget.take_up_to(need);
        }
        let keep = limits.floor.min(limits.max) + self.borrowed;
        let unread = client.map_or(0, |client| self.unread(client));
        self.drop_front(self.len.saturating_sub(keep.max(unread)));
        self.settle(limits, budget);
    }

    /// Drops every byte past the floor, but none that an attached `client` has not read, and
    /// gives its budget back: the output of an exited process when another stream wants room.
    /// Answers the budget given back.
    pub fn shrink_to_floor(
        &mut self,
        client: Option<u64>,
        limits: RingLimits,
        budget: &ByteBudget,
    ) -> u64 {
        let before = self.borrowed;
        let unread = client.map_or(0, |client| self.unread(client));
        self.drop_front(self.len.saturating_sub(limits.floor.max(unread)));
        self.settle(limits, budget);
        before - self.borrowed
    }

    /// Drops every byte and gives the budget back.
    pub fn release(&mut self, budget: &ByteBudget) {
        let len = self.len;
        self.drop_front(len);
        budget.give(self.borrowed);
        self.borrowed = 0;
    }

    /// The kept bytes from `offset`, at most `max` of them: the offset of the first byte answered
    /// (later than `offset` where the bytes between are no longer kept) and the bytes, a slice of
    /// one long read or a copy of what several short ones left. `None` when nothing is kept at or
    /// after `offset`.
    pub fn read(&self, offset: u64, max: usize) -> Option<(u64, Bytes)> {
        let from = offset.max(self.start);
        if from >= self.end() || max == 0 {
            return None;
        }
        let first = self.chunks.partition_point(|chunk| chunk.end() <= from);
        let mut chunks = self.chunks.iter().skip(first);
        let chunk = chunks.next()?;
        let skip = (from - chunk.start) as usize;
        let part = chunk.bytes().get(skip..)?;
        if let Kept::Read(bytes) = &chunk.bytes
            && (part.len() >= max.min(LONG) || chunk.end() == self.end())
        {
            return Some((from, bytes.slice(skip..skip + part.len().min(max))));
        }
        let kept = usize::try_from(self.end() - from).unwrap_or(usize::MAX);
        let mut joined = Vec::with_capacity(kept.min(max));
        let mut part = Some(part);
        while let Some(bytes) = part
            && joined.len() < max
        {
            joined.extend_from_slice(&bytes[..bytes.len().min(max - joined.len())]);
            part = chunks.next().map(Chunk::bytes);
        }
        Some((from, Bytes::from(joined)))
    }

    /// Keeps `data` behind the last byte.
    fn keep(&mut self, data: Bytes) {
        let start = self.end();
        self.len += data.len() as u64;
        if data.len() >= SHORT {
            self.chunks.push_back(Chunk {
                start,
                bytes: Kept::Read(data),
            });
            return;
        }
        if let Some(Chunk {
            bytes: Kept::Gathered(last),
            ..
        }) = self.chunks.back_mut()
            && last.len() + data.len() <= GATHERED
        {
            last.extend_from_slice(&data);
            return;
        }
        self.chunks.push_back(Chunk {
            start,
            bytes: Kept::Gathered(data.to_vec()),
        });
    }

    /// Gives back budget the ring holds past what it keeps beyond the floor.
    fn settle(&mut self, limits: RingLimits, budget: &ByteBudget) {
        let held = self.len.saturating_sub(limits.floor);
        if held < self.borrowed {
            budget.give(self.borrowed - held);
            self.borrowed = held;
        }
    }

    fn drop_front(&mut self, bytes: u64) {
        let bytes = bytes.min(self.len);
        self.start += bytes;
        self.len -= bytes;
        while (self.chunks.front()).is_some_and(|chunk| chunk.end() <= self.start) {
            self.chunks.pop_front();
        }
    }
}

#[cfg(test)]
#[path = "ring.test.rs"]
mod tests;
