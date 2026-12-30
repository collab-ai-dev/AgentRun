//! A stream's last bytes, addressed by offset. A ring keeps a floor of bytes whatever the budget,
//! and grows past it to its most only while the shared budget has room; past what it may keep it
//! drops its oldest bytes, so a detached process never blocks on its output.
//!
//! Bytes are kept as the chunks they were read in and handed out as slices of them, so an output
//! frame carries the bytes the pipe was read into, never a copy.

use std::collections::VecDeque;

use bytes::Bytes;

use crate::budget::ByteBudget;

/// What a ring may keep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RingLimits {
    /// The bytes a ring keeps whatever the budget.
    pub floor: u64,
    /// The most bytes a ring keeps.
    pub max: u64,
}

/// One output stream's retained bytes, from `start` to `end`.
#[derive(Debug, Default)]
pub struct OutputRing {
    start: u64,
    len: u64,
    chunks: VecDeque<Bytes>,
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
        self.len += data.len() as u64;
        self.chunks.push_back(data);
        let need = self.budget_need(0, limits);
        if need > 0 {
            self.borrowed += budget.take_up_to(need);
        }
        let keep = limits.floor.min(limits.max) + self.borrowed;
        let unread = client.map_or(0, |client| self.unread(client));
        self.drop_front(self.len.saturating_sub(keep.max(unread)));
        self.settle(limits, budget);
    }

    /// Drops every byte past the floor and gives its budget back: the output of an exited
    /// process when another stream wants room. Answers the budget given back.
    pub fn shrink_to_floor(&mut self, limits: RingLimits, budget: &ByteBudget) -> u64 {
        let before = self.borrowed;
        self.drop_front(self.len.saturating_sub(limits.floor));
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

    /// The kept bytes from `offset`, at most `max` of them, in one slice of one chunk: the
    /// offset of the first byte answered (later than `offset` where the bytes between are no
    /// longer kept) and the bytes. `None` when nothing is kept at or after `offset`.
    pub fn read(&self, offset: u64, max: usize) -> Option<(u64, Bytes)> {
        let from = offset.max(self.start);
        if from >= self.end() || max == 0 {
            return None;
        }
        let mut chunk_start = self.start;
        for chunk in &self.chunks {
            let chunk_end = chunk_start + chunk.len() as u64;
            if from < chunk_end {
                let skip = (from - chunk_start) as usize;
                let take = (chunk.len() - skip).min(max);
                return Some((from, chunk.slice(skip..skip + take)));
            }
            chunk_start = chunk_end;
        }
        None
    }

    /// Gives back budget the ring holds past what it keeps beyond the floor.
    fn settle(&mut self, limits: RingLimits, budget: &ByteBudget) {
        let held = self.len.saturating_sub(limits.floor);
        if held < self.borrowed {
            budget.give(self.borrowed - held);
            self.borrowed = held;
        }
    }

    fn drop_front(&mut self, mut bytes: u64) {
        while bytes > 0 {
            let Some(front) = self.chunks.front_mut() else {
                break;
            };
            let front_len = front.len() as u64;
            if front_len <= bytes {
                bytes -= front_len;
                self.start += front_len;
                self.len -= front_len;
                self.chunks.pop_front();
            } else {
                let cut = bytes as usize;
                *front = front.slice(cut..);
                self.start += bytes;
                self.len -= bytes;
                bytes = 0;
            }
        }
    }
}

#[cfg(test)]
#[path = "ring.test.rs"]
mod tests;
