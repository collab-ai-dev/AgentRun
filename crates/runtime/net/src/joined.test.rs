use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use parking_lot::Mutex;

use super::*;
use crate::nft::model::{Command, Item, TableRef, Transaction, Value};

/// Longer than any step here takes on a busy machine.
const LONG: Duration = Duration::from_secs(20);

type Sent = Arc<Mutex<Vec<usize>>>;
type Answer = Box<dyn FnMut(usize) -> std::result::Result<(), BatchError> + Send>;

/// A kernel that records each batch's count of transactions, and refuses each batch with a
/// transaction of `refuse_len` messages; `answers` stand before that for the first sends.
struct FakeKernel {
    batches: Sent,
    refuse_len: Option<usize>,
    answers: VecDeque<Answer>,
    resets: Arc<Mutex<usize>>,
}

impl BatchSender for FakeKernel {
    fn send(&mut self, transactions: &[Arc<Vec<Vec<u8>>>]) -> std::result::Result<(), BatchError> {
        self.batches.lock().push(transactions.len());
        if let Some(mut answer) = self.answers.pop_front() {
            answer(transactions.len())?;
        }
        if let Some(len) = self.refuse_len
            && let Some(index) = transactions.iter().position(|t| t.len() == len)
        {
            return Err(BatchError::Refused {
                transaction: Some(index),
                errno: 2,
            });
        }
        Ok(())
    }

    fn reset(&mut self) {
        *self.resets.lock() += 1;
    }
}

fn transaction(elements: usize) -> Transaction {
    let mut tx = Transaction::new();
    for mark in 0..elements {
        tx.push(Command::AddElements {
            table: TableRef::inet("ar_hub"),
            set: "open".into(),
            items: vec![Item::key(Value::mark(mark as u32))],
        });
    }
    tx
}

fn kernel(refuse_len: Option<usize>) -> (FakeKernel, Sent) {
    let batches = Sent::default();
    let kernel = FakeKernel {
        batches: Arc::clone(&batches),
        refuse_len,
        answers: VecDeque::new(),
        resets: Arc::default(),
    };
    (kernel, batches)
}

fn fails(error: BatchError) -> Answer {
    Box::new(move |_| Err(error.clone()))
}

/// A send that says it began and then waits for the word to end as `answer`.
fn held(answer: std::result::Result<(), BatchError>) -> (Answer, Receiver<()>, Sender<()>) {
    let (began, has_begun) = channel();
    let (go, may_go) = channel();
    let send = Box::new(move |_| {
        began.send(()).unwrap();
        may_go.recv_timeout(LONG).unwrap();
        answer.clone()
    });
    (send, has_begun, go)
}

fn until(what: &str, holds: impl Fn() -> bool) {
    let deadline = Instant::now() + LONG;
    while !holds() {
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_lone_transaction_goes_alone() {
    let (kernel, batches) = kernel(None);
    let socket = JoinedSocket::new(kernel, TableSocket::HubSlots);
    socket.apply(&transaction(2)).unwrap();
    socket.apply(&Transaction::new()).unwrap();
    assert_eq!(*batches.lock(), vec![1]);
}

/// Those that come while the first is with the kernel go as one batch; the refused part of it
/// fails alone.
#[test]
fn what_waits_for_the_socket_joins_and_a_refusal_fails_only_its_part() {
    let (mut kernel, batches) = kernel(Some(3));
    let (send, has_begun, go) = held(Ok(()));
    kernel.answers.push_back(send);
    let socket = JoinedSocket::new(kernel, TableSocket::HubSlots);
    std::thread::scope(|scope| {
        let first = scope.spawn(|| socket.apply(&transaction(1)));
        has_begun.recv_timeout(LONG).unwrap();
        let others: Vec<_> = (0..5)
            .map(|i| {
                // The third has three messages: the kernel refuses it.
                let size = if i == 2 { 3 } else { 1 };
                let socket = &socket;
                scope.spawn(move || (size, socket.apply(&transaction(size))))
            })
            .collect();
        until("five callers wait", || socket.queue.lock().len() == 5);
        go.send(()).unwrap();
        first.join().unwrap().unwrap();
        for other in others {
            match other.join().unwrap() {
                (3, result) => assert_eq!(result.unwrap_err().errno(), Some(2)),
                (_, result) => result.unwrap(),
            }
        }
    });
    assert_eq!(*batches.lock(), vec![1, 5, 1, 1, 1, 1, 1]);
}

/// The socket is in use again before the callers just sent for have run: each wakes by itself,
/// and none stands before the next leader.
#[test]
fn the_next_leader_is_told_before_the_answered_ones() {
    let (kernel, _) = kernel(None);
    let socket = JoinedSocket::new(kernel, TableSocket::HubGates);
    let member = Waiting::new(vec![vec![0]]);
    let next = Waiting::new(vec![vec![0]]);
    socket
        .queue
        .lock()
        .extend([Arc::clone(&member), Arc::clone(&next)]);
    let mut lead = Lead {
        of: &socket,
        sender: socket.sender.try_lock(),
        sending: Vec::new(),
    };
    lead.sending = vec![socket.queue.lock().pop_front().unwrap()];
    lead.sending.clear();
    drop(lead);
    assert!(matches!(*next.standing.lock(), Standing::Leads));
    assert!(matches!(*member.standing.lock(), Standing::Waits));
    assert!(socket.sender.try_lock().is_some(), "the socket is free");
}

#[test]
fn a_caller_told_to_lead_after_its_answer_keeps_the_answer() {
    let waiting = Waiting::new(vec![vec![0]]);
    waiting.answer(Outcome::Applied);
    waiting.lead();
    assert!(matches!(waiting.wait(), Some(Outcome::Applied)));
    let waiting = Waiting::new(vec![vec![0]]);
    waiting.lead();
    assert!(waiting.wait().is_none(), "the word to lead");
    assert!(matches!(*waiting.standing.lock(), Standing::Waits));
}

/// A caller that comes between a leader's last send and its look at the queue finds the socket
/// free and leads itself; one that found it held a moment before is seen by the look. Neither
/// needs a later transaction to wake it.
#[test]
fn a_caller_that_queues_while_the_leader_lets_go_is_led() {
    let (kernel, batches) = kernel(None);
    let mut socket = JoinedSocket::new(kernel, TableSocket::HubGates);
    let late = Waiting::new(vec![vec![0]]);
    let queue: Arc<Mutex<Vec<Arc<Waiting>>>> = Arc::new(Mutex::new(vec![Arc::clone(&late)]));
    let (came, has_come) = channel();
    let coming = Arc::clone(&queue);
    socket.between = Some(Box::new(move || {
        for waiting in coming.lock().drain(..) {
            came.send(waiting).unwrap();
        }
    }));
    let socket = Arc::new(socket);
    // The hook cannot reach the socket it is a part of: a thread beside it queues for it, and the
    // hook's own channel tells when.
    let beside = Arc::clone(&socket);
    let queues = std::thread::spawn(move || {
        let waiting = has_come.recv_timeout(LONG).unwrap();
        beside.queue.lock().push_back(waiting);
        beside.apply(&transaction(1))
    });
    socket.apply(&transaction(1)).unwrap();
    queues.join().unwrap().unwrap();
    until("the late caller has its answer", || late.is_answered());
    let sent: usize = batches.lock().iter().sum();
    assert_eq!(sent, 3);
}

/// Many callers at once, some refused: each returns with its own answer.
#[test]
fn every_caller_of_a_crowd_returns() {
    let (kernel, batches) = kernel(Some(3));
    let socket = JoinedSocket::new(kernel, TableSocket::Root);
    std::thread::scope(|scope| {
        for caller in 0..8 {
            let socket = &socket;
            scope.spawn(move || {
                for round in 0..200 {
                    let size = 1 + (caller + round) % 3;
                    let refused = socket.apply(&transaction(size)).is_err();
                    assert_eq!(refused, size == 3);
                }
            });
        }
    });
    assert!(batches.lock().len() >= 200);
    assert!(socket.queue.lock().is_empty());
}

/// A panic of the sender ends the call it stands in and no other: those of its batch learn that
/// nothing is known, the socket is thrown away, and the next caller leads.
#[test]
fn a_leader_that_panics_hands_the_lead_on() {
    let (mut kernel, batches) = kernel(None);
    let (send, has_begun, go) = held(Ok(()));
    kernel.answers.push_back(send);
    kernel
        .answers
        .push_back(Box::new(|_| panic!("a sender's defect")));
    let resets = Arc::clone(&kernel.resets);
    let socket = JoinedSocket::new(kernel, TableSocket::HubSlots);
    std::thread::scope(|scope| {
        let first = scope.spawn(|| socket.apply(&transaction(1)));
        has_begun.recv_timeout(LONG).unwrap();
        let batch: Vec<_> = (0..3)
            .map(|_| scope.spawn(|| socket.apply(&transaction(1))))
            .collect();
        until("three callers wait", || socket.queue.lock().len() == 3);
        go.send(()).unwrap();
        first.join().unwrap().unwrap();
        let ends: Vec<_> = batch.into_iter().map(|caller| caller.join()).collect();
        let panicked = ends.iter().filter(|end| end.is_err()).count();
        assert_eq!(panicked, 1, "the leader alone");
        for error in ends.into_iter().flatten().map(Result::unwrap_err) {
            assert!(matches!(error, NetError::Unanswered { .. }), "{error:?}");
        }
    });
    assert_eq!(*resets.lock(), 1);
    socket.apply(&transaction(1)).unwrap();
    assert_eq!(*batches.lock(), vec![1, 3, 1]);
}

/// Where nothing says whether a batch applied, each part goes once more alone: it is idempotent.
/// A kernel that is silent then too is not waited for once for each part.
#[test]
fn what_nobody_knows_of_is_sent_once_more() {
    let sends = |answers: Vec<Answer>, waiting: usize| {
        let (mut kernel, batches) = kernel(None);
        kernel.answers.extend(answers);
        let batch: Vec<_> = (0..waiting).map(|_| Waiting::new(vec![vec![0]])).collect();
        let outcomes = send_joined(&mut kernel, &batch);
        let applied = outcomes
            .iter()
            .filter(|outcome| matches!(outcome, Outcome::Applied))
            .count();
        assert_eq!(outcomes.len(), waiting);
        (batches.lock().clone(), applied)
    };
    for lost in [BatchError::AcknowledgementsLost, BatchError::Unanswered] {
        assert_eq!(sends(vec![fails(lost.clone())], 1), (vec![1, 1], 1));
        assert_eq!(sends(vec![fails(lost)], 3), (vec![3, 1, 1, 1], 3));
    }
    let silent = || fails(BatchError::Unanswered);
    assert_eq!(sends(vec![silent(), silent()], 4), (vec![4, 1], 0));
    // A socket that failed is made again at the next send; a refusal of one alone is final.
    let broken = fails(BatchError::Socket("broken".into()));
    assert_eq!(sends(vec![broken], 3), (vec![3], 0));
    let refused = fails(BatchError::Refused {
        transaction: None,
        errno: 1,
    });
    assert_eq!(sends(vec![refused], 1), (vec![1], 0));
}

#[test]
fn a_batch_keeps_within_its_message_bound() {
    let queue = |counts: &[usize]| -> VecDeque<_> {
        counts
            .iter()
            .map(|count| Waiting::new(vec![Vec::new(); *count]))
            .collect()
    };
    let mut pending = queue(&[1_000, 30, 1]);
    assert_eq!(take_batch(&mut pending, MAX_BATCH_MESSAGES).len(), 1);
    assert_eq!(take_batch(&mut pending, MAX_BATCH_MESSAGES).len(), 2);
    assert_eq!(take_batch(&mut pending, MAX_BATCH_MESSAGES).len(), 0);
    assert_eq!(
        take_batch(&mut queue(&[2_000, 1]), MAX_BATCH_MESSAGES).len(),
        1
    );
    let (kernel, _) = kernel(None);
    let socket = JoinedSocket::new(kernel, TableSocket::HubSlots).with_batches_of(4);
    assert_eq!(
        take_batch(&mut queue(&[2, 2, 1]), socket.most_messages).len(),
        2
    );
}

#[test]
fn each_joined_callers_error_names_its_own_change() {
    let (fake, _batches) = kernel(Some(3));
    let socket = JoinedSocket::new(fake, TableSocket::HubSlots);
    let refused = socket
        .apply_as(&transaction(3), "a slot's build")
        .unwrap_err();
    assert!(refused.to_string().contains("a slot's build"), "{refused}");
    let refused = socket.apply(&transaction(3)).unwrap_err();
    assert!(
        refused.to_string().contains("the hub's tables"),
        "{refused}"
    );
    socket.apply_as(&transaction(1), "a gate").unwrap();
}
