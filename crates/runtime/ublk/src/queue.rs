//! A queue's tags: which the kernel holds, which the server serves, and when the queue ends.
//!
//! A tag is fetched (the kernel holds it until a request arrives), served (the server holds it
//! from the request to its answer) and committed with the next fetch. When its device stops,
//! the kernel aborts each held fetch; the queue ends when every tag has ended.

use std::time::{Duration, Instant};

use agentrun_ublk_sys::abi::{UBLK_IO_RES_ABORT, UBLK_IO_RES_OK};

/// A tag's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TagState {
    /// Not yet fetched.
    Idle,
    /// Fetched or committed: the kernel holds it.
    Fetching,
    /// A request arrived and the server holds it.
    Serving { since: Instant },
    /// The kernel aborted it (the device stops) or its command failed.
    Ended,
}

/// What one completion of a tag's command means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TagEvent {
    /// A request is in the tag's descriptor: serve it.
    Request(u16),
    /// The kernel aborted the tag's fetch: the device stops.
    Aborted(u16),
    /// The tag's command failed with `errno` (or broke the protocol): the queue fails.
    Failed { tag: u16, errno: i32 },
}

/// No tag: past either end of the list of the tags being served.
const NO_TAG: u16 = u16::MAX;

/// The tags of one queue. Each request asks when the oldest one arrived and whether the queue
/// ended, so the tags being served are a list in the order of their arrival, and the ended ones a
/// count: no answer looks at every tag.
#[derive(Clone, Debug)]
pub struct QueueState {
    q_id: u16,
    tags: Vec<TagState>,
    /// The tags before and after each one that is served.
    links: Vec<(u16, u16)>,
    /// The first and the last tag of that list.
    oldest: u16,
    newest: u16,
    serving: usize,
    ended: usize,
}

impl QueueState {
    /// A queue of `depth` tags, none fetched.
    pub fn new(q_id: u16, depth: u16) -> Self {
        QueueState {
            q_id,
            tags: vec![TagState::Idle; usize::from(depth)],
            links: vec![(NO_TAG, NO_TAG); usize::from(depth)],
            oldest: NO_TAG,
            newest: NO_TAG,
            serving: 0,
            ended: 0,
        }
    }

    /// Tag `tag` is `state` from here on. Tags come to be served in the order of their times.
    fn set(&mut self, tag: u16, state: TagState) {
        let Some(old) = self.tags.get_mut(usize::from(tag)) else {
            return;
        };
        match std::mem::replace(old, state) {
            TagState::Serving { .. } => self.unlink(tag),
            TagState::Ended => self.ended -= 1,
            TagState::Idle | TagState::Fetching => {}
        }
        match state {
            TagState::Serving { .. } => self.link(tag),
            TagState::Ended => self.ended += 1,
            TagState::Idle | TagState::Fetching => {}
        }
    }

    fn link(&mut self, tag: u16) {
        let before = std::mem::replace(&mut self.newest, tag);
        if let Some(links) = self.links.get_mut(usize::from(tag)) {
            *links = (before, NO_TAG);
        }
        match self.links.get_mut(usize::from(before)) {
            Some(links) => links.1 = tag,
            None => self.oldest = tag,
        }
        self.serving += 1;
    }

    fn unlink(&mut self, tag: u16) {
        let gone = (NO_TAG, NO_TAG);
        let (before, after) = (self.links.get_mut(usize::from(tag)))
            .map_or(gone, |links| std::mem::replace(links, gone));
        match self.links.get_mut(usize::from(before)) {
            Some(links) => links.1 = after,
            None => self.oldest = after,
        }
        match self.links.get_mut(usize::from(after)) {
            Some(links) => links.0 = before,
            None => self.newest = before,
        }
        self.serving -= 1;
    }

    /// The queue's ID.
    pub fn q_id(&self) -> u16 {
        self.q_id
    }

    /// Arms the queue: every tag not yet fetched is fetched now; answers those tags.
    pub fn arm(&mut self) -> Vec<u16> {
        let mut armed = Vec::new();
        for (tag, state) in self.tags.iter_mut().enumerate() {
            if *state == TagState::Idle {
                *state = TagState::Fetching;
                armed.push(tag as u16);
            }
        }
        armed
    }

    /// The driver never got tag `tag`'s fetch, so it answers none: the tag ended.
    pub fn never_fetched(&mut self, tag: u16) {
        self.set(tag, TagState::Ended);
    }

    /// The completion of tag `tag`'s fetch or commit with `result`, at `now`.
    pub fn complete(&mut self, tag: u16, result: i32, now: Instant) -> TagEvent {
        let Some(state) = self.tag(tag) else {
            return TagEvent::Failed { tag, errno: 22 };
        };
        match (state, result) {
            (TagState::Fetching, UBLK_IO_RES_OK) => {
                self.set(tag, TagState::Serving { since: now });
                TagEvent::Request(tag)
            }
            (_, UBLK_IO_RES_ABORT) => {
                self.set(tag, TagState::Ended);
                TagEvent::Aborted(tag)
            }
            (_, result) => {
                self.set(tag, TagState::Ended);
                TagEvent::Failed {
                    tag,
                    errno: if result < 0 { -result } else { 22 },
                }
            }
        }
    }

    /// Tag `tag`'s answer is committed with its next fetch; false where the server did not hold
    /// it.
    pub fn answered(&mut self, tag: u16) -> bool {
        let is_served = matches!(self.tag(tag), Some(TagState::Serving { .. }));
        if is_served {
            self.set(tag, TagState::Fetching);
        }
        is_served
    }

    /// The oldest tag, where the server has held it for `stall` or longer at `now`: the device is
    /// judged stuck.
    pub fn stalled(&self, now: Instant, stall: Duration) -> Option<u16> {
        let since = self.oldest_serving()?;
        (now.saturating_duration_since(since) >= stall).then_some(self.oldest)
    }

    /// When the server's oldest held request arrived, if it holds one.
    pub fn oldest_serving(&self) -> Option<Instant> {
        match self.tag(self.oldest)? {
            TagState::Serving { since } => Some(since),
            _ => None,
        }
    }

    /// The tags the kernel holds.
    pub fn held_by_kernel(&self) -> usize {
        self.tags
            .iter()
            .filter(|s| **s == TagState::Fetching)
            .count()
    }

    /// The tags the server holds.
    pub fn serving(&self) -> usize {
        self.serving
    }

    /// Whether every tag has ended.
    pub fn is_ended(&self) -> bool {
        self.ended == self.tags.len()
    }

    /// Tag `tag`'s state.
    pub fn tag(&self, tag: u16) -> Option<TagState> {
        self.tags.get(usize::from(tag)).copied()
    }
}

/// The user data of a ring thread's submission: a queue's slot on the thread and a tag.
pub fn command_token(slot: u32, tag: u16) -> u64 {
    (u64::from(slot) << 16) | u64::from(tag)
}

/// The slot and tag of a submission's user data.
pub fn split_token(token: u64) -> (u32, u16) {
    ((token >> 16) as u32, (token & 0xffff) as u16)
}

#[cfg(test)]
#[path = "queue.test.rs"]
mod tests;
