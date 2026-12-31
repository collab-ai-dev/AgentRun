//! Joined transactions: the transactions that wait for one netfilter socket go to the kernel as
//! one batch. The caller that finds the socket free leads: it sends waiting transactions from
//! the head of the queue, a bounded number of messages at once, until its own is sent. Then it
//! lets the socket go, tells the head of the queue to lead, and answers the callers it sent for,
//! each on a wake of its own: the socket is in use again before the first of them runs. A batch
//! the kernel refuses applied nothing: the leader sends each of its transactions alone, and only
//! the refused one fails.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Instant;

use parking_lot::{Condvar, Mutex, MutexGuard};

use crate::error::{KernelSnafu, NetError, Result, SystemSnafu, UnansweredSnafu};
use crate::metrics::{NET_METRICS, TableSocket, TransactionEnd};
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

    /// Throws the socket away, which may hold answers nobody read: a send of it ended half way.
    fn reset(&mut self) {}
}

#[derive(Clone, Debug)]
enum Outcome {
    Applied,
    Failed(BatchError),
}

#[derive(Debug)]
enum Standing {
    Waits,
    /// Told to lead: the socket is free, or was a moment ago.
    Leads,
    Answered(Outcome),
}

/// One transaction and the caller that waits for it.
#[derive(Debug)]
struct Waiting {
    messages: Arc<Vec<Vec<u8>>>,
    since: Instant,
    standing: Mutex<Standing>,
    moved: Condvar,
}

impl Waiting {
    fn new(messages: Vec<Vec<u8>>) -> Arc<Self> {
        Arc::new(Waiting {
            messages: Arc::new(messages),
            since: Instant::now(),
            standing: Mutex::new(Standing::Waits),
            moved: Condvar::new(),
        })
    }

    fn is_answered(&self) -> bool {
        matches!(*self.standing.lock(), Standing::Answered(_))
    }

    /// Tells the caller to lead; one that has its answer needs no lead.
    fn lead(&self) {
        let mut standing = self.standing.lock();
        if matches!(*standing, Standing::Waits) {
            *standing = Standing::Leads;
            self.moved.notify_one();
        }
    }

    fn answer(&self, outcome: Outcome) {
        *self.standing.lock() = Standing::Answered(outcome);
        self.moved.notify_one();
    }

    /// Waits for the answer, or for the word to lead: then none. No time limits it: a caller that
    /// gave up would see its change applied later, and each send ends by itself.
    fn wait(&self) -> Option<Outcome> {
        let mut standing = self.standing.lock();
        loop {
            match &*standing {
                Standing::Answered(outcome) => return Some(outcome.clone()),
                Standing::Leads => {
                    *standing = Standing::Waits;
                    return None;
                }
                Standing::Waits => self.moved.wait(&mut standing),
            }
        }
    }
}

type Queue = Mutex<VecDeque<Arc<Waiting>>>;

/// One netfilter socket that joins the transactions waiting for it.
pub struct JoinedSocket<S> {
    queue: Queue,
    sender: Mutex<S>,
    socket: TableSocket,
    most_messages: usize,
    /// Runs between a leader's release of the socket and its look at the queue.
    #[cfg(test)]
    between: Option<Box<dyn Fn() + Send + Sync>>,
}

impl<S> std::fmt::Debug for JoinedSocket<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JoinedSocket")
            .field("socket", &self.socket)
            .finish_non_exhaustive()
    }
}

/// The socket while a caller leads. However the lead ends, the callers it took are answered and
/// the socket's next user is told: a leader that panics leaves nobody waiting.
struct Lead<'a, S: BatchSender> {
    of: &'a JoinedSocket<S>,
    sender: Option<MutexGuard<'a, S>>,
    /// The callers whose transactions are being sent.
    sending: Vec<Arc<Waiting>>,
}

impl<S: BatchSender> Drop for Lead<'_, S> {
    fn drop(&mut self) {
        if let Some(mut sender) = self.sender.take()
            && !self.sending.is_empty()
        {
            NET_METRICS.leader_panicked();
            sender.reset();
        }
        // The socket is free from here, and only now is the queue looked at. A caller queues
        // before it tries the socket: one that found it held is in the queue by now, or another
        // leader has taken it. A look before the release would miss it, and it would sleep on.
        #[cfg(test)]
        if let Some(between) = &self.of.between {
            between();
        }
        let next = self.of.queue.lock().front().map(Arc::clone);
        if let Some(next) = next {
            next.lead();
        }
        for waiting in self.sending.drain(..) {
            waiting.answer(Outcome::Failed(BatchError::Unanswered));
        }
    }
}

impl<S: BatchSender> JoinedSocket<S> {
    /// A socket of `sender`, `socket` by its name, whose batches carry [`MAX_BATCH_MESSAGES`].
    pub fn new(sender: S, socket: TableSocket) -> Self {
        JoinedSocket {
            queue: Mutex::new(VecDeque::new()),
            sender: Mutex::new(sender),
            socket,
            most_messages: MAX_BATCH_MESSAGES,
            #[cfg(test)]
            between: None,
        }
    }

    /// The same with at most `messages` in one batch: what comes next waits for no longer one.
    #[must_use]
    pub fn with_batches_of(mut self, messages: usize) -> Self {
        self.most_messages = messages.clamp(1, MAX_BATCH_MESSAGES);
        self
    }

    /// Applies one transaction, joined with whatever waits for the socket.
    pub fn apply(&self, transaction: &Transaction) -> Result<()> {
        self.apply_as(transaction, self.socket.what())
    }

    /// [`Self::apply`], its error naming `what` (the caller's change) in place of the socket's
    /// ruleset.
    pub fn apply_as(&self, transaction: &Transaction, what: &'static str) -> Result<()> {
        let messages = transaction.encode();
        if messages.is_empty() {
            return Ok(());
        }
        let mine = Waiting::new(messages);
        // Always before the first try for the socket: see the end of a lead.
        self.queue.lock().push_back(Arc::clone(&mine));
        loop {
            if let Some(sender) = self.sender.try_lock() {
                self.lead(sender, &mine);
            }
            if let Some(outcome) = mine.wait() {
                return self.answer(outcome, what);
            }
        }
    }

    /// Sends what waits, from the head, until `mine` is sent, or another leader has taken it.
    fn lead<'a>(&'a self, sender: MutexGuard<'a, S>, mine: &Arc<Waiting>) {
        let mut lead = Lead {
            of: self,
            sender: Some(sender),
            sending: Vec::new(),
        };
        let mut sent: Vec<(Arc<Waiting>, Outcome)> = Vec::new();
        loop {
            // The callers of a batch before the leader's own wait for nothing more.
            for (waiting, outcome) in sent.drain(..) {
                waiting.answer(outcome);
            }
            if mine.is_answered() {
                break;
            }
            lead.sending = take_batch(&mut self.queue.lock(), self.most_messages);
            let is_last = lead.sending.iter().any(|one| Arc::ptr_eq(one, mine));
            let Some(sender) = lead.sender.as_mut().filter(|_| !lead.sending.is_empty()) else {
                break;
            };
            let outcomes = self.send(sender, &lead.sending);
            sent.extend(std::mem::take(&mut lead.sending).into_iter().zip(outcomes));
            if is_last {
                break;
            }
        }
        drop(lead);
        for (waiting, outcome) in sent {
            waiting.answer(outcome);
        }
    }

    fn send(&self, sender: &mut S, batch: &[Arc<Waiting>]) -> Vec<Outcome> {
        let begun = Instant::now();
        for waiting in batch {
            NET_METRICS
                .transaction_waited(self.socket, begun.saturating_duration_since(waiting.since));
        }
        let outcomes = send_joined(sender, batch);
        NET_METRICS.batch_sent(self.socket, batch.len(), begun.elapsed());
        outcomes
    }

    fn answer(&self, outcome: Outcome, what: &'static str) -> Result<()> {
        let (end, answer) = match outcome {
            Outcome::Applied => (TransactionEnd::Applied, Ok(())),
            Outcome::Failed(error) => {
                let end = match error {
                    BatchError::Refused { .. } => TransactionEnd::Refused,
                    _ => TransactionEnd::Unknown,
                };
                (end, Err(batch_error(what, error)))
            }
        };
        NET_METRICS.transaction_ended(self.socket, end);
        answer
    }
}

/// Sends `batch` as one, and each of its transactions alone where that did not apply or where
/// nothing says whether it did: each is idempotent.
fn send_joined<S: BatchSender>(sender: &mut S, batch: &[Arc<Waiting>]) -> Vec<Outcome> {
    let all: Vec<_> = batch.iter().map(|one| Arc::clone(&one.messages)).collect();
    let failed = match sender.send(&all) {
        Ok(()) => return vec![Outcome::Applied; batch.len()],
        Err(error) => error,
    };
    match &failed {
        // A new socket is made at the next send; this one's failure is every part's.
        BatchError::Socket(_) => return vec![Outcome::Failed(failed); batch.len()],
        BatchError::Refused { .. } if batch.len() == 1 => return vec![Outcome::Failed(failed)],
        _ => {}
    }
    let mut alone = Vec::with_capacity(all.len());
    for one in &all {
        let outcome = match sender.send(std::slice::from_ref(one)) {
            Ok(()) => Outcome::Applied,
            Err(error) => Outcome::Failed(error),
        };
        let is_silent = matches!(outcome, Outcome::Failed(BatchError::Unanswered));
        alone.push(outcome);
        // A kernel that answers nothing twice is not asked for each of the rest in turn.
        if is_silent {
            break;
        }
    }
    alone.resize(all.len(), Outcome::Failed(BatchError::Unanswered));
    alone
}

/// Takes the transactions of the next batch from the head: at least one, then while the batch
/// stays within `most` messages.
fn take_batch(queue: &mut VecDeque<Arc<Waiting>>, most: usize) -> Vec<Arc<Waiting>> {
    let mut batch = Vec::new();
    let mut messages = 0;
    while let Some(next) = queue.front() {
        let count = next.messages.len();
        if !batch.is_empty() && messages + count > most {
            break;
        }
        messages += count;
        batch.extend(queue.pop_front());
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
