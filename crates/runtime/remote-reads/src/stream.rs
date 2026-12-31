//! Miss widening and sequential streams (a disk's lower broker only).
//!
//! | Rule | Value |
//! |---|---|
//! | A foreground miss widens forward to the end of its aligned window | 256 KiB |
//! | Sequential streams kept per object | 8 |
//! | A miss at a stream's end, or at most four chunks past it, continues the stream | — |
//! | A continuing miss widens by the first window once, then by twice the stream's last window | Up to 4 MiB |
//! | A window asked ahead of a stream is twice the stream's last window and becomes its last | Up to 4 MiB |
//!
//! A claim counts as a run of a stream only when the read goes on to fetch it.

/// How one miss widens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Widening {
    /// The chunk after the widened run.
    pub end: u64,
    /// The chunk after the run cut to the first window.
    pub base_end: u64,
    /// The stream the miss continues, if any.
    pub stream: Option<usize>,
    /// Whether the window is doubled past the first window.
    pub doubled: bool,
}

#[derive(Clone, Copy, Debug)]
struct Stream {
    end: u64,
    window: u64,
    runs: u32,
    used: u64,
}

/// The sequential streams of one object.
#[derive(Debug, Default)]
pub struct Streams {
    slots: Vec<Stream>,
    clock: u64,
}

/// The window rules, in chunks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowRules {
    /// The first window.
    pub first: u64,
    /// The longest window.
    pub max: u64,
    /// Streams kept per object.
    pub streams: usize,
    /// Chunks past a stream's end a miss may land and still continue it.
    pub slack: u64,
}

impl Streams {
    /// How a miss at chunk `miss`, whose read lacks chunks up to `lacks_end`, widens.
    pub fn plan(&self, miss: u64, lacks_end: u64, rules: WindowRules) -> Widening {
        let first = rules.first.max(1);
        let found = self
            .slots
            .iter()
            .position(|s| s.end <= miss && miss <= s.end + rules.slack);
        match found {
            None => {
                let aligned = (miss + 1).div_ceil(first) * first;
                let end = aligned.max(lacks_end);
                Widening {
                    end,
                    base_end: end,
                    stream: None,
                    doubled: false,
                }
            }
            Some(index) => {
                let stream = self.slots[index];
                let window = if stream.runs <= 1 {
                    first
                } else {
                    (stream.window * 2).min(rules.max.max(first))
                };
                let base_end = (miss + first).max(lacks_end);
                let end = (miss + window).max(lacks_end);
                Widening {
                    end,
                    base_end,
                    stream: Some(index),
                    doubled: end > base_end,
                }
            }
        }
    }

    /// Records a claim from `miss` to `claimed_end` as a run of the stream the plan named, or of a
    /// new stream (the least recently used one goes past the limit).
    pub fn record(&mut self, widening: &Widening, miss: u64, claimed_end: u64, rules: WindowRules) {
        self.clock += 1;
        let window = claimed_end.saturating_sub(miss).max(1);
        match widening.stream {
            Some(index) if index < self.slots.len() => {
                let stream = &mut self.slots[index];
                stream.end = claimed_end;
                stream.window = window;
                stream.runs = stream.runs.saturating_add(1);
                stream.used = self.clock;
            }
            _ => {
                let fresh = Stream {
                    end: claimed_end,
                    window,
                    runs: 1,
                    used: self.clock,
                };
                if self.slots.len() < rules.streams.max(1) {
                    self.slots.push(fresh);
                } else if let Some(oldest) = self.slots.iter_mut().min_by_key(|s| s.used) {
                    *oldest = fresh;
                }
            }
        }
    }

    /// The window after the last one of the stream that ends at `from`: the stream's place and the
    /// window's length. None where no stream ends there: another reader asked it, or the stream
    /// went past the limit.
    pub fn next_window(&self, from: u64, rules: WindowRules) -> Option<(usize, u64)> {
        let index = self.slots.iter().position(|s| s.end == from)?;
        let longest = rules.max.max(rules.first.max(1));
        Some((index, (self.slots[index].window * 2).min(longest)))
    }

    /// Records a window of `window` chunks that ends at `end`, asked ahead of the stream at
    /// `index`, as the stream's last.
    pub fn record_ahead(&mut self, index: usize, end: u64, window: u64) {
        self.clock += 1;
        if let Some(stream) = self.slots.get_mut(index) {
            stream.end = end;
            stream.window = window;
            stream.runs = stream.runs.saturating_add(1);
            stream.used = self.clock;
        }
    }

    /// The last window of the stream that ends at `end` was cut to `window` chunks and ends at
    /// `cut`.
    pub fn shorten(&mut self, end: u64, cut: u64, window: u64) {
        if let Some(stream) = self.slots.iter_mut().find(|s| s.end == end) {
            stream.end = cut;
            stream.window = window;
        }
    }

    /// The streams kept.
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    /// Whether no stream is kept.
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }
}

#[cfg(test)]
#[path = "stream.test.rs"]
mod tests;
