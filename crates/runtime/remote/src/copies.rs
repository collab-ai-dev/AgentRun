//! The cell's record of present copies, as a publication's `send` asks it: the node-to-cell call
//! `POST /internal/v1/origins/{origin_id}/copies:present` with the node's identity token, at
//! most 4,096 distinct names a call, answered with each name's `present` copy or none.
//!
//! A node with no cell (a standalone node) has no present copy. A call the cell does not answer
//! (a transport failure, a refusal, a body that does not decode) fails the lookup; the `send`
//! step then stores each of its names as a new copy, which is always correct.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use agentrun_artifact_format::ObjectName;
use agentrun_error::BoxError;
use agentrun_identity::CopyId;
use agentrun_internal_api::models::{OriginCopiesAnswer, OriginCopiesRequest};
use agentrun_publication::target::PRESENT_BATCH;
use agentrun_remote_reads::BoxFuture;
use bytes::Bytes;

use crate::error::RemoteError;

pub use agentrun_publication::target::CopyRegistry;

/// One node-to-cell exchange: a JSON body posted to a path of the cell's API servers, answered
/// with the status and the body.
pub trait CellCalls: Send + Sync + std::fmt::Debug + 'static {
    /// POSTs `body` to `path` (from `/internal/v1/`), within the call's own bound.
    fn post<'a>(
        &'a self,
        path: &'a str,
        body: &'a serde_json::Value,
    ) -> BoxFuture<'a, std::result::Result<(u16, Bytes), BoxError>>;
}

/// The path of the lookup on `origin`.
pub fn present_path(origin: &str) -> String {
    format!("/internal/v1/origins/{origin}/copies:present")
}

fn unanswered(reason: impl Into<String>) -> BoxError {
    BoxError::new(RemoteError::refused(
        format!(
            "the cell did not say which copies are present: {}",
            reason.into()
        ),
        true,
    ))
}

/// The cell's record of present copies over the node-to-cell calls, or none.
#[derive(Clone, Debug, Default)]
pub struct CellCopies {
    cell: Option<Arc<dyn CellCalls>>,
}

impl CellCopies {
    /// No cell: no name has a present copy.
    pub fn none() -> Self {
        CellCopies { cell: None }
    }

    /// The record the cell behind `cell` keeps.
    pub fn over(cell: Arc<dyn CellCalls>) -> Self {
        CellCopies { cell: Some(cell) }
    }

    /// Whether lookups reach a cell.
    pub fn asks_a_cell(&self) -> bool {
        self.cell.is_some()
    }

    async fn ask(
        cell: &dyn CellCalls,
        origin: &str,
        batch: &[ObjectName],
        found: &mut BTreeMap<ObjectName, CopyId>,
    ) -> std::result::Result<(), BoxError> {
        let request = OriginCopiesRequest {
            names: batch.iter().map(ToString::to_string).collect(),
        };
        let body = serde_json::to_value(&request).map_err(|e| unanswered(e.to_string()))?;
        let path = present_path(origin);
        let (status, answer) = cell.post(&path, &body).await?;
        if !(200..300).contains(&status) {
            return Err(unanswered(format!(
                "{path} answered {status}: {}",
                String::from_utf8_lossy(&answer[..answer.len().min(512)])
            )));
        }
        let answer: OriginCopiesAnswer = agentrun_internal_api::boundary::from_slice(&answer)
            .map_err(|e| unanswered(format!("{path} answered a body that does not decode: {e}")))?;
        let asked: BTreeSet<&ObjectName> = batch.iter().collect();
        for item in answer.copies {
            let (Ok(name), Some(copy)) = (ObjectName::parse(&item.name), item.copy) else {
                continue;
            };
            // A copy the node cannot name is no copy it can reuse.
            if let (true, Ok(copy)) = (asked.contains(&name), CopyId::parse(&copy)) {
                found.insert(name, copy);
            }
        }
        Ok(())
    }
}

impl CopyRegistry for CellCopies {
    async fn present(
        &self,
        origin: &str,
        names: &[ObjectName],
    ) -> std::result::Result<Vec<Option<CopyId>>, BoxError> {
        let Some(cell) = &self.cell else {
            return Ok(vec![None; names.len()]);
        };
        // The lookup names each name once: the call refuses a name repeated.
        let distinct: Vec<ObjectName> = names
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let mut found = BTreeMap::new();
        for batch in distinct.chunks(PRESENT_BATCH) {
            CellCopies::ask(cell.as_ref(), origin, batch, &mut found).await?;
        }
        Ok(names.iter().map(|name| found.get(name).copied()).collect())
    }
}

#[cfg(test)]
#[path = "copies.test.rs"]
mod tests;
