use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::rpc::call;

fn record(xid: u32, procedure: u32, arguments: &[u8]) -> Vec<u8> {
    call(xid, NFS_PROGRAM, 3, procedure, 0, 0, arguments).split_off(4)
}

#[tokio::test]
async fn a_call_that_comes_again_gets_the_first_answer() {
    let replays = Replays::default();
    let worked = AtomicUsize::new(0);
    let ask = |record: Vec<u8>| {
        let (replays, worked) = (&replays, &worked);
        async move {
            let work = async {
                tokio::task::yield_now().await;
                Some(vec![worked.fetch_add(1, Ordering::SeqCst) as u8])
            };
            replays.answer(&record, work).await
        }
    };
    let remove = record(7, 12, b"a...");
    // Both at once: the second waits for the first.
    let (first, second) = tokio::join!(ask(remove.clone()), ask(remove.clone()));
    assert_eq!((first, second), (Some(vec![0]), Some(vec![0])));
    assert_eq!(ask(remove.clone()).await, Some(vec![0]));
    // Another call, and the same one of another time.
    assert_eq!(ask(record(7, 12, b"b...")).await, Some(vec![1]));
    assert_eq!(ask(record(8, 12, b"a...")).await, Some(vec![2]));
    // A read is asked again.
    for answer in [3, 4] {
        assert_eq!(ask(record(9, 6, b"a...")).await, Some(vec![answer]));
    }
    // Only the last ones are kept.
    for xid in 0..KEPT as u32 {
        ask(record(100 + xid, 12, b"a...")).await;
    }
    assert_eq!(replays.kept.lock().replies.len(), KEPT);
    let worked_before = worked.load(Ordering::SeqCst);
    ask(remove).await;
    assert_eq!(worked.load(Ordering::SeqCst), worked_before + 1);
}
