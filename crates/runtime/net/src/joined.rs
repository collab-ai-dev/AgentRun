//! Joined transactions: the transactions that wait for one netfilter socket go to the kernel as
//! one batch. The caller that finds the socket free leads: it sends waiting transactions from
//! the head of the queue, up to [`MAX_BATCH_MESSAGES`] messages in all, answers each, and repeats
//! until its own is answered; then it tells the head of the queue to lead. A caller that finds
//! the socket held waits for its own answer. A batch the kernel refuses applied nothing: the
//! leader sends each of its transactions alone, and only the refused one fails.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use parking_lot::{Condvar, Mutex};

use crate::error::{KernelSnafu, NetError, Result, SystemSnafu, UnansweredSnafu};
use crate::nft::model::Transaction;

/// The most messages one batch carries; a first transaction above it goes alone.
pub const MAX_BATCH_MESSAGES: usize = 1_024;

/// How one batch went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BatchError {
    /// The kernel refused the batch: nothing applied. `transaction` names the refused part,
    /// where the kernel's answer says.
    Refused {
        /// The index of the refused transaction in the batch.
        transaction: Option<usize>,
        /// The errno.
        errno: i32,
    },
    /// The kernel's acknowledgements were lost (`ENOBUFS` on receive): the batch may or may
    /// not have applied.
    AcknowledgementsLost,
    /// No answer came in time.
    Unanswered,
    /// The socket failed; the sender makes a new one at the next send.
    Socket(String),
}

/// What sends a batch of transactions over one netfilter socket.
pub trait BatchSender: Send {
    /// Sends the transactions' messages as one batch and waits for every acknowledgement.
    fn send(&mut self, transactions: &[Arc<Vec<Vec<u8>>>]) -> std::result::Result<(), BatchError>;
}

#[derive(Clone, Debug)]
enum Outcome {
    Applied,
    Failed(BatchError),
}

struct Pending {
    id: u64,
    messages: Arc<Vec<Vec<u8>>>,
}

#[derive(Default)]
struct Queue {
    next_id: u64,
    pending: VecDeque<Pending>,
    results: HashMap<u64, Outcome>,
    leading: bool,
    lead_next: Option<u64>,
}

/// One netfilter socket that joins the transactions waiting for it.
pub struct JoinedSocket<S> {
    queue: Mutex<Queue>,
    wake: Condvar,
    sender: Mutex<S>,
    what: &'static str,
}

impl<S> std::fmt::Debug for JoinedSocket<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JoinedSocket")
            .field("what", &self.what)
            .finish()
    }
}

impl<S: BatchSender> JoinedSocket<S> {
    /// A socket of `sender`; `what` names its ruleset in errors.
    pub fn new(sender: S, what: &'static str) -> Self {
        JoinedSocket {
            queue: Mutex::new(Queue::default()),
            wake: Condvar::new(),
            sender: Mutex::new(sender),
            what,
        }
    }

    /// Applies one transaction, joined with whatever waits for the socket.
    pub fn apply(&self, transaction: &Transaction) -> Result<()> {
        self.apply_as(transaction, self.what)
    }

    /// [`Self::apply`], its error naming `what` (the caller's change) in place of the socket's
    /// ruleset.
    pub fn apply_as(&self, transaction: &Transaction, what: &'static str) -> Result<()> {
        let messages = transaction.encode();
        if messages.is_empty() {
            return Ok(());
        }
        let mut queue = self.queue.lock();
        let id = queue.next_id;
        queue.next_id += 1;
        queue.pending.push_back(Pending {
            id,
            messages: Arc::new(messages),
        });
        loop {
            if let Some(outcome) = queue.results.remove(&id) {
                return answer(outcome, what);
            }
            if !queue.leading || queue.lead_next == Some(id) {
                queue.leading = true;
                queue.lead_next = None;
                break;
            }
            self.wake.wait(&mut queue);
        }
        loop {
            let batch = take_batch(&mut queue.pending);
            drop(queue);
            let outcomes = self.send(&batch);
            queue = self.queue.lock();
            for (pending, outcome) in batch.iter().zip(outcomes) {
                queue.results.insert(pending.id, outcome);
            }
            if let Some(outcome) = queue.results.remove(&id) {
                queue.leading = false;
                queue.lead_next = queue.pending.front().map(|pending| pending.id);
                if queue.lead_next.is_some() {
                    queue.leading = true;
                }
                self.wake.notify_all();
                return answer(outcome, what);
            }
            self.wake.notify_all();
        }
    }

    fn send(&self, batch: &[Pending]) -> Vec<Outcome> {
        let mut sender = self.sender.lock();
        let all: Vec<Arc<Vec<Vec<u8>>>> = batch.iter().map(|p| Arc::clone(&p.messages)).collect();
        match sender.send(&all) {
            Ok(()) => vec![Outcome::Applied; batch.len()],
            // The socket failed or nothing answered: every part fails, and the next send makes
            // a new socket.
            Err(error @ (BatchError::Socket(_) | BatchError::Unanswered)) => {
                vec![Outcome::Failed(error); batch.len()]
            }
            // Lost acknowledgements of one transaction: it is idempotent, so it goes once more.
            Err(BatchError::AcknowledgementsLost) if batch.len() == 1 => match sender.send(&all) {
                Ok(()) => vec![Outcome::Applied],
                Err(error) => vec![Outcome::Failed(error)],
            },
            Err(error) if batch.len() == 1 => vec![Outcome::Failed(error)],
            // A refused or unacknowledged batch: each part goes alone.
            Err(_) => all
                .iter()
                .map(|one| match sender.send(std::slice::from_ref(one)) {
                    Ok(()) => Outcome::Applied,
                    Err(error) => Outcome::Failed(error),
                })
                .collect(),
        }
    }
}

fn answer(outcome: Outcome, what: &'static str) -> Result<()> {
    match outcome {
        Outcome::Applied => Ok(()),
        Outcome::Failed(error) => Err(batch_error(what, error)),
    }
}

/// Takes the transactions of the next batch from the head: at least one, then while the batch
/// stays within [`MAX_BATCH_MESSAGES`].
fn take_batch(pending: &mut VecDeque<Pending>) -> Vec<Pending> {
    let mut batch = Vec::new();
    let mut messages = 0;
    while let Some(next) = pending.front() {
        let count = next.messages.len();
        if !batch.is_empty() && messages + count > MAX_BATCH_MESSAGES {
            break;
        }
        messages += count;
        if let Some(next) = pending.pop_front() {
            batch.push(next);
        }
        if messages >= MAX_BATCH_MESSAGES {
            break;
        }
    }
    batch
}

fn batch_error(what: &'static str, error: BatchError) -> NetError {
    match error {
        BatchError::Refused { errno, .. } => KernelSnafu { what, errno }.build(),
        BatchError::AcknowledgementsLost => KernelSnafu {
            what,
            errno: 105, // ENOBUFS
        }
        .build(),
        BatchError::Unanswered => UnansweredSnafu { what }.build(),
        BatchError::Socket(reason) => {
            snafu::IntoError::into_error(SystemSnafu { what }, std::io::Error::other(reason))
        }
    }
}

#[cfg(test)]
#[path = "joined.test.rs"]
mod tests;
