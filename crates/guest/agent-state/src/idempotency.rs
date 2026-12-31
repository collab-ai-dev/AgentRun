//! Idempotency: a request that starts or changes something is remembered under its key, for
//! the sandbox, across connections.
//!
//! 1. A request claims its key before it runs and owns the claim until it ends.
//! 2. A second request with the same key and content waits for that outcome; different content
//!    is a conflict.
//! 3. An answer is remembered within the table's bounds; a failure that changed nothing is not.
//! 4. An outcome that cannot be known stays indeterminate for the life of the sandbox, under a
//!    bounded reservation taken before the request starts.

use std::collections::VecDeque;

use agentrun_guest_wire::IdempotencyKey;
use ahash::AHashMap;

use crate::bounds::AgentBounds;
use crate::processes::ProcessRef;

/// The digest of a request's content: two requests under one key are the same request when
/// their digests are equal.
pub type RequestDigest = [u8; 32];

/// The table's bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IdempotencyLimits {
    /// Answers remembered.
    pub entries: usize,
    /// Bytes of answers remembered.
    pub bytes: usize,
    /// The largest answer remembered; a larger one is forgotten.
    pub answer_max: usize,
    /// Keys whose outcome may never be known: reservations and indeterminate keys together.
    pub uncertain: usize,
    /// Requests waiting for another's outcome.
    pub waiters: usize,
}

impl IdempotencyLimits {
    /// The limits of `bounds`.
    pub fn of(bounds: &AgentBounds) -> IdempotencyLimits {
        IdempotencyLimits {
            entries: bounds.remembered_answers,
            bytes: bounds.remembered_bytes,
            answer_max: bounds.remembered_answer_max,
            uncertain: bounds.uncertain_keys,
            waiters: bounds.duplicate_waiters,
        }
    }
}

/// A remembered answer: the answer's frame body as the agent sent it and, for a request that
/// started a process, that process, so a retry attaches the retrying connection from the first
/// byte.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RememberedAnswer<A> {
    /// The answer.
    pub answer: A,
    /// The process the request started.
    pub started: Option<ProcessRef>,
}

/// The answer to a claim.
#[derive(Debug)]
pub enum Claim<A> {
    /// Run the request; finish the ticket with its outcome.
    Run(ClaimTicket),
    /// The same request already answered: its remembered answer.
    Answer(RememberedAnswer<A>),
    /// The same request runs: the waiter was registered and hears its outcome.
    Wait,
    /// The key is held by a different request.
    Conflict,
    /// The key's outcome cannot be known.
    Indeterminate,
    /// A bound is full; nothing was claimed.
    Exhausted {
        /// What is full.
        what: &'static str,
        /// Whether a place can come free: not of keys whose outcomes are all unknown, which stay
        /// for the life of the sandbox.
        retryable: bool,
    },
}

/// A running request's hold on its key.
#[derive(Debug, PartialEq, Eq)]
#[must_use = "a claim ticket must be finished with the request's outcome"]
pub struct ClaimTicket {
    key: String,
    generation: u64,
}

impl ClaimTicket {
    /// The key the ticket holds.
    pub fn key(&self) -> &str {
        &self.key
    }
}

/// How a claimed request ended.
#[derive(Debug)]
pub enum Outcome<A> {
    /// It answered: remembered when its answer is at most the largest remembered.
    Answer {
        /// The answer.
        answer: RememberedAnswer<A>,
        /// Its size in bytes.
        bytes: usize,
    },
    /// It failed and changed nothing: the key is free again, and waiters hear the failure.
    Unchanged(A),
    /// Whether it took effect cannot be known.
    Indeterminate,
}

/// What a waiter hears.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resolution<A> {
    /// The request's answer.
    Answer(RememberedAnswer<A>),
    /// The request failed and changed nothing.
    Unchanged(A),
    /// The outcome cannot be known.
    Indeterminate,
}

enum Entry<A, W> {
    Running {
        digest: RequestDigest,
        generation: u64,
        uncertain: bool,
        waiters: Vec<W>,
    },
    Remembered {
        digest: RequestDigest,
        generation: u64,
        answer: RememberedAnswer<A>,
        bytes: usize,
    },
    Indeterminate {
        digest: RequestDigest,
    },
}

/// The keys of one sandbox: running claims, remembered answers and indeterminate keys. `A` is an
/// answer, `W` a waiter the caller makes for a duplicate request.
pub struct IdempotencyTable<A, W> {
    limits: IdempotencyLimits,
    entries: AHashMap<String, Entry<A, W>>,
    order: VecDeque<(String, u64)>,
    remembered: usize,
    remembered_bytes: usize,
    uncertain: usize,
    /// Of those, the keys whose outcome is unknown for good.
    unknown: usize,
    waiters: usize,
    generation: u64,
}

impl<A, W> std::fmt::Debug for IdempotencyTable<A, W> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IdempotencyTable")
            .field("keys", &self.entries.len())
            .field("remembered", &self.remembered)
            .field("remembered_bytes", &self.remembered_bytes)
            .field("uncertain", &self.uncertain)
            .field("waiters", &self.waiters)
            .finish()
    }
}

impl<A: Clone, W> IdempotencyTable<A, W> {
    /// An empty table.
    pub fn new(limits: IdempotencyLimits) -> IdempotencyTable<A, W> {
        IdempotencyTable {
            limits,
            entries: AHashMap::new(),
            order: VecDeque::new(),
            remembered: 0,
            remembered_bytes: 0,
            uncertain: 0,
            unknown: 0,
            waiters: 0,
            generation: 0,
        }
    }

    /// Forgets every key: the guest is another sandbox's now. A claim that still runs then ends
    /// without changing anything, and its waiters are dropped with it.
    pub fn clear(&mut self) {
        // The count of claims goes on, so that no older ticket names a claim made from now on.
        let generation = self.generation;
        *self = IdempotencyTable::new(self.limits);
        self.generation = generation;
    }

    /// Answers remembered.
    pub fn remembered(&self) -> usize {
        self.remembered
    }

    /// Bytes of answers remembered.
    pub fn remembered_bytes(&self) -> usize {
        self.remembered_bytes
    }

    /// Keys reserved or left indeterminate.
    pub fn uncertain(&self) -> usize {
        self.uncertain
    }

    /// Keys whose outcome cannot be known.
    pub fn unknown(&self) -> usize {
        self.unknown
    }

    /// Requests waiting for another's outcome.
    pub fn waiters(&self) -> usize {
        self.waiters
    }

    /// The remembered answer of `key`, if `digest` is the request it remembers.
    pub fn remembered_answer(
        &self,
        key: &IdempotencyKey,
        digest: &RequestDigest,
    ) -> Option<RememberedAnswer<A>> {
        match self.entries.get(key.as_str()) {
            Some(Entry::Remembered {
                digest: held,
                answer,
                ..
            }) if held == digest => Some(answer.clone()),
            _ => None,
        }
    }

    /// Claims `key` for a request whose content is `digest`. With `uncertain`, the request may
    /// end with an outcome that cannot be known, and the claim reserves room for that first. A
    /// duplicate of a running request registers the waiter `make_waiter` makes.
    pub fn claim(
        &mut self,
        key: &IdempotencyKey,
        digest: RequestDigest,
        uncertain: bool,
        make_waiter: impl FnOnce() -> W,
    ) -> Claim<A> {
        match self.entries.get_mut(key.as_str()) {
            Some(Entry::Running {
                digest: held,
                waiters,
                ..
            }) => {
                if *held != digest {
                    return Claim::Conflict;
                }
                if self.waiters >= self.limits.waiters {
                    return Claim::Exhausted {
                        what: "duplicate waiters",
                        retryable: true,
                    };
                }
                waiters.push(make_waiter());
                self.waiters += 1;
                Claim::Wait
            }
            Some(Entry::Remembered {
                digest: held,
                answer,
                ..
            }) => {
                if *held == digest {
                    Claim::Answer(answer.clone())
                } else {
                    Claim::Conflict
                }
            }
            Some(Entry::Indeterminate { digest: held }) => {
                if *held == digest {
                    Claim::Indeterminate
                } else {
                    Claim::Conflict
                }
            }
            None => {
                if uncertain && self.uncertain >= self.limits.uncertain {
                    return Claim::Exhausted {
                        what: "uncertain keys",
                        retryable: self.unknown < self.limits.uncertain,
                    };
                }
                if uncertain {
                    self.uncertain += 1;
                }
                self.generation += 1;
                let generation = self.generation;
                self.entries.insert(
                    key.as_str().to_string(),
                    Entry::Running {
                        digest,
                        generation,
                        uncertain,
                        waiters: Vec::new(),
                    },
                );
                Claim::Run(ClaimTicket {
                    key: key.as_str().to_string(),
                    generation,
                })
            }
        }
    }

    /// Ends a claim with the request's outcome; answers the waiters with what each hears. A
    /// ticket that no longer names its claim changes nothing.
    pub fn finish(&mut self, ticket: ClaimTicket, outcome: Outcome<A>) -> Vec<(W, Resolution<A>)> {
        let Some(Entry::Running {
            digest,
            generation,
            uncertain,
            ..
        }) = self.entries.get(&ticket.key)
        else {
            return Vec::new();
        };
        if *generation != ticket.generation {
            return Vec::new();
        }
        let (digest, uncertain) = (*digest, *uncertain);
        let Some(Entry::Running { waiters, .. }) = self.entries.remove(&ticket.key) else {
            return Vec::new();
        };
        self.waiters -= waiters.len();
        let resolution = match outcome {
            Outcome::Answer { answer, bytes } => {
                if uncertain {
                    self.uncertain -= 1;
                }
                let resolution = Resolution::Answer(answer.clone());
                if bytes <= self.limits.answer_max {
                    self.remember(ticket, digest, answer, bytes);
                }
                resolution
            }
            Outcome::Unchanged(answer) => {
                if uncertain {
                    self.uncertain -= 1;
                }
                Resolution::Unchanged(answer)
            }
            Outcome::Indeterminate => {
                // The reservation becomes the key's for the life of the sandbox; a request that
                // reserved none is counted now, past the bound if it must.
                if !uncertain {
                    self.uncertain += 1;
                }
                self.unknown += 1;
                self.entries
                    .insert(ticket.key, Entry::Indeterminate { digest });
                Resolution::Indeterminate
            }
        };
        waiters
            .into_iter()
            .map(|waiter| (waiter, resolution.clone()))
            .collect()
    }

    /// Drops the waiters of the running request under `key` that nobody listens for any more.
    pub fn drop_waiters(&mut self, key: &IdempotencyKey, gone: impl Fn(&W) -> bool) {
        if let Some(Entry::Running { waiters, .. }) = self.entries.get_mut(key.as_str()) {
            let before = waiters.len();
            waiters.retain(|waiter| !gone(waiter));
            self.waiters -= before - waiters.len();
        }
    }

    /// Forgets the remembered answer of `key`, so the next request under it runs again: a
    /// running claim or an indeterminate key is kept. Answers whether an answer was forgotten.
    pub fn forget(&mut self, key: &str) -> bool {
        if !matches!(self.entries.get(key), Some(Entry::Remembered { .. })) {
            return false;
        }
        if let Some(Entry::Remembered { bytes, .. }) = self.entries.remove(key) {
            self.remembered -= 1;
            self.remembered_bytes -= bytes;
        }
        self.order.retain(|(held, _)| held != key);
        true
    }

    fn remember(
        &mut self,
        ticket: ClaimTicket,
        digest: RequestDigest,
        answer: RememberedAnswer<A>,
        bytes: usize,
    ) {
        self.order
            .push_back((ticket.key.clone(), ticket.generation));
        self.entries.insert(
            ticket.key,
            Entry::Remembered {
                digest,
                generation: ticket.generation,
                answer,
                bytes,
            },
        );
        self.remembered += 1;
        self.remembered_bytes += bytes;
        while self.remembered > self.limits.entries || self.remembered_bytes > self.limits.bytes {
            let Some((key, generation)) = self.order.pop_front() else {
                break;
            };
            let current = matches!(
                self.entries.get(&key),
                Some(Entry::Remembered { generation: held, .. }) if *held == generation
            );
            if current && let Some(Entry::Remembered { bytes, .. }) = self.entries.remove(&key) {
                self.remembered -= 1;
                self.remembered_bytes -= bytes;
            }
        }
    }
}

#[cfg(test)]
#[path = "idempotency.test.rs"]
mod tests;
