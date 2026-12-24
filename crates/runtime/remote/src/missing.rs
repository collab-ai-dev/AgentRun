//! What the node says of a copy its origin does not hold: the node-to-cell call
//! `POST /internal/v1/origins/{origin_id}/copies:missing`, at most 256 copy keys a call.
//!
//! The cell then answers the copy to no publication, so the next one that has the object uploads
//! it again; it deletes nothing on the node's word. A copy is told once. One the cell did not take
//! is forgotten, and told again when a read misses it again.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use agentrun_internal_api::models::{OriginMissingAnswer, OriginMissingCopies};
use agentrun_remote_reads::MissingReport;
use parking_lot::Mutex;
use tokio::runtime::Handle;

use crate::copies::CellCalls;

/// The most copies one call names.
const BATCH: usize = 256;

/// The copies kept as told; past them the memory starts again, which costs a call told twice.
const REMEMBERED: usize = 4_096;

/// How long the first of a batch waits for others: a restore that misses one copy often misses
/// more.
const GATHER: Duration = Duration::from_secs(1);

#[derive(Debug, Default)]
struct Told {
    /// Told already, or about to be.
    known: BTreeSet<String>,
    /// To be told by the running task.
    pending: Vec<String>,
    running: bool,
}

/// Tells the cell of the copies the node's origin answered "no such key" for.
#[derive(Clone, Debug)]
pub struct MissingCopies(Arc<Reports>);

#[derive(Debug)]
struct Reports {
    cell: Arc<dyn CellCalls>,
    origin: String,
    runtime: Handle,
    told: Mutex<Told>,
}

/// The path of the report on `origin`.
pub fn missing_path(origin: &str) -> String {
    format!("/internal/v1/origins/{origin}/copies:missing")
}

impl MissingCopies {
    /// Reports of `origin` to the cell behind `cell`, sent on `runtime`.
    pub fn new(cell: Arc<dyn CellCalls>, origin: &str, runtime: Handle) -> Self {
        MissingCopies(Arc::new(Reports {
            cell,
            origin: origin.to_owned(),
            runtime,
            told: Mutex::default(),
        }))
    }
}

impl Reports {
    async fn tell(self: Arc<Self>) {
        loop {
            tokio::time::sleep(GATHER).await;
            let keys = {
                let mut told = self.told.lock();
                let some = told.pending.len().min(BATCH);
                if some == 0 {
                    told.running = false;
                    return;
                }
                told.pending.drain(..some).collect::<Vec<_>>()
            };
            if let Err(reason) = self.send(&keys).await {
                tracing::warn!(origin = self.origin, copies = keys.len(), %reason, "the cell was not told of missing copies");
                let mut told = self.told.lock();
                for key in &keys {
                    told.known.remove(key);
                }
            }
        }
    }

    async fn send(&self, keys: &[String]) -> Result<(), String> {
        let request = OriginMissingCopies::new(keys.to_vec());
        let body = serde_json::to_value(&request).map_err(|e| e.to_string())?;
        let path = missing_path(&self.origin);
        let answer = self.cell.post(&path, &body).await;
        let (status, answer) = answer.map_err(|e| e.to_string())?;
        if !(200..300).contains(&status) {
            return Err(format!("{path} answered {status}"));
        }
        let answer: OriginMissingAnswer = agentrun_internal_api::boundary::from_slice(&answer)
            .map_err(|e| format!("{path} answered a body that does not decode: {e}"))?;
        tracing::info!(
            origin = self.origin,
            copies = keys.len(),
            lost = answer.lost,
            "the cell was told of missing copies"
        );
        Ok(())
    }
}

impl MissingReport for MissingCopies {
    fn missing(&self, key: &str) {
        let reports = &self.0;
        let mut told = reports.told.lock();
        if told.known.contains(key) {
            return;
        }
        tracing::error!(
            origin = reports.origin,
            copy = key,
            "the origin does not hold a copy"
        );
        if told.known.len() >= REMEMBERED {
            told.known.clear();
        }
        told.known.insert(key.to_owned());
        told.pending.push(key.to_owned());
        if !std::mem::replace(&mut told.running, true) {
            reports.runtime.spawn(Arc::clone(reports).tell());
        }
    }
}

#[cfg(test)]
#[path = "missing.test.rs"]
mod tests;
