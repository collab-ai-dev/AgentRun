//! Remembered answers: a request that starts something is remembered under its idempotency key
//! for the sandbox, across connections.
//!
//! The request claims its key before it runs. A second request with the same key and content
//! waits for that outcome; different content is `conflict`. An answer is remembered within the
//! wire's bounds (entries, bytes, the largest answer); a failure that changed nothing is not; an
//! outcome that cannot be known stays `indeterminate` until the key is forgotten. A remembered
//! start names its execution, so a retry attaches from the first byte; the key is forgotten with
//! that execution.

use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};

use agentrun_guest_wire::AgentError;
use agentrun_guest_wire::idempotency::{
    REMEMBERED_ANSWER_BYTES, REMEMBERED_ANSWERS, REMEMBERED_BYTES,
};
use agentrun_guest_wire::operations::AgentResponse;

/// A remembered answer and the execution it started.
#[derive(Clone, Debug, PartialEq)]
pub struct Remembered {
    /// The answer.
    pub answer: AgentResponse,
    /// The execution the request started or named.
    pub started: Option<u64>,
}

/// How a claimed request ended.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// It answered.
    Answer(Remembered),
    /// It failed and changed nothing: forgotten.
    Unchanged(AgentError),
    /// Whether it took effect cannot be known.
    Indeterminate,
}

/// What a waiting request hears.
pub type Resolution = Outcome;

/// What a request finds under its key.
#[derive(Debug)]
pub enum Claim {
    /// The key is this request's: run it, then finish.
    Run,
    /// The same request runs: wait for its outcome.
    Wait(Receiver<Resolution>),
    /// The same request answered.
    Answer(Remembered),
    /// The key holds another request.
    Conflict,
    /// The key's outcome cannot be known.
    Indeterminate,
    /// No room for another key.
    Exhausted,
}

#[derive(Debug)]
enum Entry {
    Running {
        digest: [u8; 32],
        waiters: Vec<SyncSender<Resolution>>,
    },
    Answered {
        digest: [u8; 32],
        remembered: Remembered,
        bytes: usize,
    },
    Indeterminate {
        digest: [u8; 32],
    },
}

impl Entry {
    fn digest(&self) -> &[u8; 32] {
        match self {
            Entry::Running { digest, .. }
            | Entry::Answered { digest, .. }
            | Entry::Indeterminate { digest } => digest,
        }
    }
}

/// The keys of one sandbox.
#[derive(Debug)]
pub struct RememberedTable {
    entries: HashMap<String, Entry>,
    /// Answered keys, oldest first: the first evicted.
    answered: VecDeque<String>,
    bytes: usize,
    max_entries: usize,
    max_bytes: usize,
    max_answer: usize,
    max_waiters: usize,
}

impl Default for RememberedTable {
    fn default() -> RememberedTable {
        RememberedTable::new(
            REMEMBERED_ANSWERS,
            REMEMBERED_BYTES,
            REMEMBERED_ANSWER_BYTES,
        )
    }
}

impl RememberedTable {
    /// A table of at most `max_entries` keys and `max_bytes` of answers, each at most
    /// `max_answer`.
    pub fn new(max_entries: usize, max_bytes: usize, max_answer: usize) -> RememberedTable {
        RememberedTable {
            entries: HashMap::new(),
            answered: VecDeque::new(),
            bytes: 0,
            max_entries,
            max_bytes,
            max_answer,
            max_waiters: 32,
        }
    }

    /// Claims `key` for a request whose content digests to `digest`.
    pub fn claim(&mut self, key: &str, digest: [u8; 32]) -> Claim {
        if let Some(entry) = self.entries.get_mut(key) {
            if entry.digest() != &digest {
                return Claim::Conflict;
            }
            return match entry {
                Entry::Running { waiters, .. } => {
                    if waiters.len() >= self.max_waiters {
                        return Claim::Exhausted;
                    }
                    let (sender, receiver) = sync_channel(1);
                    waiters.push(sender);
                    Claim::Wait(receiver)
                }
                Entry::Answered { remembered, .. } => Claim::Answer(remembered.clone()),
                Entry::Indeterminate { .. } => Claim::Indeterminate,
            };
        }
        while self.entries.len() >= self.max_entries {
            if !self.evict_oldest() {
                return Claim::Exhausted;
            }
        }
        self.entries.insert(
            key.to_string(),
            Entry::Running {
                digest,
                waiters: Vec::new(),
            },
        );
        Claim::Run
    }

    /// Ends the claim on `key` with `outcome`, which every waiter hears. `bytes` is the size of
    /// an answer.
    pub fn finish(&mut self, key: &str, outcome: Outcome, bytes: usize) {
        let Some(Entry::Running { digest, waiters }) = self.entries.remove(key) else {
            return;
        };
        for waiter in waiters {
            let _ = waiter.try_send(outcome.clone());
        }
        match outcome {
            Outcome::Answer(remembered) if bytes <= self.max_answer => {
                self.entries.insert(
                    key.to_string(),
                    Entry::Answered {
                        digest,
                        remembered,
                        bytes,
                    },
                );
                self.answered.push_back(key.to_string());
                self.bytes += bytes;
                while self.bytes > self.max_bytes && self.evict_oldest() {}
            }
            Outcome::Answer(_) | Outcome::Unchanged(_) => {}
            Outcome::Indeterminate => {
                self.entries
                    .insert(key.to_string(), Entry::Indeterminate { digest });
            }
        }
    }

    /// Forgets `key`: its execution was forgotten.
    pub fn forget(&mut self, key: &str) {
        if let Some(Entry::Answered { bytes, .. }) = self.entries.remove(key) {
            self.bytes = self.bytes.saturating_sub(bytes);
            self.answered.retain(|answered| answered != key);
        }
    }

    /// Forgets every key that is not running: a clone starts a new request namespace.
    pub fn clear(&mut self) {
        self.entries
            .retain(|_, entry| matches!(entry, Entry::Running { .. }));
        self.answered.clear();
        self.bytes = 0;
    }

    /// Keys held.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether no key is held.
    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn evict_oldest(&mut self) -> bool {
        while let Some(key) = self.answered.pop_front() {
            if let Some(Entry::Answered { bytes, .. }) = self.entries.get(&key) {
                self.bytes = self.bytes.saturating_sub(*bytes);
                self.entries.remove(&key);
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
#[path = "remember.test.rs"]
mod tests;
