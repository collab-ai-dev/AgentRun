use std::collections::VecDeque;

use agentrun_error::BoxError;
use agentrun_remote_reads::BoxFuture;
use bytes::Bytes;
use serde_json::{Value, json};

use super::*;
use crate::error::RemoteError;

/// A cell that answers each call with the next status, then 200, and keeps what it was sent.
#[derive(Debug, Default)]
struct Cell {
    statuses: Mutex<VecDeque<Option<u16>>>,
    calls: Mutex<Vec<(String, Vec<String>)>>,
}

impl CellCalls for Cell {
    fn post<'a>(
        &'a self,
        path: &'a str,
        request: &'a Value,
    ) -> BoxFuture<'a, Result<(u16, Bytes), BoxError>> {
        Box::pin(async move {
            let request: OriginMissingCopies = serde_json::from_value(request.clone()).unwrap();
            let lost = request.keys.len();
            self.calls.lock().push((path.to_owned(), request.keys));
            match self.statuses.lock().pop_front() {
                Some(None) => Err(BoxError::new(RemoteError::refused("no answer", true))),
                Some(Some(status)) => Ok((status, Bytes::new())),
                None => Ok((200, Bytes::from(json!({"lost": lost}).to_string()))),
            }
        })
    }
}

impl Cell {
    fn told(&self) -> Vec<Vec<String>> {
        self.calls.lock().iter().map(|(_, k)| k.clone()).collect()
    }
}

fn key(n: usize) -> String {
    format!("objects/sha256:{n:064x}.0190f0e87c1a70008000000000000001")
}

async fn later() {
    tokio::time::sleep(GATHER * 2).await;
}

#[tokio::test(start_paused = true)]
async fn a_copy_is_told_once_with_those_missed_beside_it() {
    let cell = Arc::new(Cell::default());
    let report = MissingCopies::new(cell.clone(), "o1", Handle::current());
    for n in [1, 2, 1, 2] {
        report.missing(&key(n));
    }
    later().await;
    report.missing(&key(1));
    later().await;
    assert_eq!(cell.told(), [vec![key(1), key(2)]]);
    assert_eq!(
        cell.calls.lock()[0].0,
        "/internal/v1/origins/o1/copies:missing"
    );
    // A task that ended starts again, and a call takes no more than the contract lets it.
    for n in 10..310 {
        report.missing(&key(n));
    }
    later().await;
    later().await;
    let sizes: Vec<usize> = cell.told().iter().map(Vec::len).collect();
    assert_eq!(sizes, [2, BATCH, 300 - BATCH]);
}

#[tokio::test(start_paused = true)]
async fn a_copy_the_cell_did_not_take_is_told_when_it_is_missed_again() {
    let cell = Arc::new(Cell::default());
    cell.statuses.lock().extend([None, Some(503)]);
    let report = MissingCopies::new(cell.clone(), "o1", Handle::current());
    for told in 1..=3 {
        report.missing(&key(1));
        later().await;
        assert_eq!(cell.told().len(), told);
    }
    report.missing(&key(1));
    later().await;
    assert_eq!(cell.told().len(), 3);
}
