use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use parking_lot::Mutex;

use super::*;
use crate::nft::model::{Command, Item, TableRef, Transaction, Value};

/// A kernel that refuses any batch holding a transaction of `refused` elements, and records
/// every batch's transaction count.
struct FakeKernel {
    batches: Arc<Mutex<Vec<usize>>>,
    refuse_len: Option<usize>,
    lose_first: Arc<AtomicUsize>,
}

impl BatchSender for FakeKernel {
    fn send(&mut self, transactions: &[Arc<Vec<Vec<u8>>>]) -> std::result::Result<(), BatchError> {
        self.batches.lock().push(transactions.len());
        if self.lose_first.load(Ordering::SeqCst) > 0 {
            self.lose_first.fetch_sub(1, Ordering::SeqCst);
            return Err(BatchError::AcknowledgementsLost);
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

fn kernel(refuse_len: Option<usize>) -> (FakeKernel, Arc<Mutex<Vec<usize>>>) {
    let batches = Arc::new(Mutex::new(Vec::new()));
    (
        FakeKernel {
            batches: Arc::clone(&batches),
            refuse_len,
            lose_first: Arc::new(AtomicUsize::new(0)),
        },
        batches,
    )
}

#[test]
fn a_lone_transaction_goes_alone() {
    let (kernel, batches) = kernel(None);
    let socket = JoinedSocket::new(kernel, "the hub");
    socket.apply(&transaction(2)).unwrap();
    socket.apply(&Transaction::new()).unwrap();
    assert_eq!(*batches.lock(), vec![1]);
}

#[test]
fn concurrent_transactions_join_and_a_refusal_fails_only_its_part() {
    let (kernel, batches) = kernel(Some(3));
    let socket = Arc::new(JoinedSocket::new(kernel, "the hub"));
    let threads: Vec<_> = (0..16)
        .map(|i| {
            let socket = Arc::clone(&socket);
            std::thread::spawn(move || {
                // Transaction 5 has three messages: the kernel refuses it.
                let size = if i == 5 { 3 } else { 1 };
                (i, socket.apply(&transaction(size)))
            })
        })
        .collect();
    for thread in threads {
        let (i, result) = thread.join().unwrap();
        if i == 5 {
            let error = result.unwrap_err();
            assert_eq!(error.errno(), Some(2));
        } else {
            result.unwrap();
        }
    }
    let batches = batches.lock();
    // Every transaction was sent; the refused batch's parts went again alone.
    let alone = batches.iter().filter(|n| **n == 1).count();
    assert!(alone >= 1);
}

#[test]
fn lost_acknowledgements_send_once_more() {
    let (mut kernel, batches) = kernel(None);
    kernel.lose_first = Arc::new(AtomicUsize::new(1));
    let socket = JoinedSocket::new(kernel, "the hub");
    socket.apply(&transaction(1)).unwrap();
    assert_eq!(*batches.lock(), vec![1, 1]);
}

#[test]
fn a_batch_keeps_within_its_message_bound() {
    let mut pending = std::collections::VecDeque::new();
    for (id, count) in [(0u64, 1_000usize), (1, 30), (2, 1)] {
        pending.push_back(Pending {
            id,
            messages: Arc::new(vec![Vec::new(); count]),
        });
    }
    let first = take_batch(&mut pending);
    assert_eq!(first.len(), 1);
    let second = take_batch(&mut pending);
    assert_eq!(second.len(), 2);
    let mut big = std::collections::VecDeque::new();
    big.push_back(Pending {
        id: 9,
        messages: Arc::new(vec![Vec::new(); 2_000]),
    });
    assert_eq!(take_batch(&mut big).len(), 1);
}

#[test]
fn each_joined_callers_error_names_its_own_change() {
    let (fake, _batches) = kernel(Some(3));
    let socket = JoinedSocket::new(fake, "the hub's tables");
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
