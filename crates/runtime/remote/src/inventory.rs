//! The discovery records this process states for the control process: its provider inventory
//! and its interests, as node-local files under the run directory.
//!
//! - **The inventory** names each held manifest any of whose objects is complete in one of the
//!   node's object directories, in digest order, at most 1,024 (the rest stated as truncated),
//!   with the provider's room to serve and whether it drains. It is stated 200 ms after a change,
//!   at most every 2 s, and every 30 s with no change; each statement is valid for 120 s. A node
//!   that serves no peer states none.
//! - **The interests** are the digests the broker read without a hint, oldest first, at most 64,
//!   written whenever they change. A digest that is hinted leaves them.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use agentrun_artifact_format::ObjectName;
use agentrun_identity::ObjectDigest;
use agentrun_node_channel::records::discovery::{
    INTERESTS_RECORD, INVENTORY_RECORD, Interest, InterestsRecord, MAX_INTERESTS,
    MAX_INVENTORY_MANIFESTS, MAX_INVENTORY_VALID_SECS, ProviderInventoryRecord,
};
use agentrun_remote_reads::{Engine, InventoryClock};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::peer::admission::ProviderAdmission;
use crate::service::RemoteService;

/// How often the records are looked at.
pub const TICK: Duration = Duration::from_millis(200);

/// How often the held manifests' objects are looked for.
pub const SAMPLE_EVERY: Duration = Duration::from_secs(1);

/// The manifests of `entries` any of whose objects is complete in one of `dirs`, in digest
/// order, at most 1,024; and whether more are held.
pub fn held_complete(
    entries: &[(ObjectDigest, Vec<ObjectDigest>)],
    dirs: &[PathBuf],
) -> (Vec<ObjectDigest>, bool) {
    let complete = |object: &ObjectDigest| {
        let name = ObjectName::Content(*object).to_string();
        dirs.iter()
            .any(|dir| std::fs::symlink_metadata(dir.join(&name)).is_ok_and(|meta| meta.is_file()))
    };
    let mut held: Vec<ObjectDigest> = entries
        .iter()
        .filter(|(_, objects)| objects.iter().any(complete))
        .map(|(manifest, _)| *manifest)
        .collect();
    held.sort();
    let truncated = held.len() > MAX_INVENTORY_MANIFESTS;
    held.truncate(MAX_INVENTORY_MANIFESTS);
    (held, truncated)
}

/// What the inventory last stated.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Stated {
    manifests: Vec<ObjectDigest>,
    truncated: bool,
    draining: bool,
}

/// The parts the records are read from.
#[derive(Clone, Debug)]
pub struct InventoryParts {
    pub service: Arc<RemoteService>,
    pub engine: Option<Arc<Engine>>,
    /// The provider's admission; none where the node serves no peer.
    pub admission: Option<ProviderAdmission>,
    /// The directories whose objects are complete.
    pub dirs: Vec<PathBuf>,
    pub run_dir: PathBuf,
    /// This incarnation: its start, in Unix milliseconds.
    pub generation: u64,
}

/// States the records until `stop`.
pub async fn state(parts: InventoryParts, stop: CancellationToken) {
    let mut tick = tokio::time::interval(TICK);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut interests: Option<Vec<Interest>> = None;
    let mut clock = InventoryClock::new();
    let mut stated: Option<Stated> = None;
    let mut sampled: Option<(Instant, Stated)> = None;
    let mut sequence = 0u64;
    loop {
        tokio::select! {
            _ = tick.tick() => {}
            () = stop.cancelled() => return,
        }
        let now = Instant::now();
        if let Some(engine) = &parts.engine {
            let noted: Vec<Interest> = engine
                .discovery()
                .lock()
                .interests()
                .into_iter()
                .take(MAX_INTERESTS)
                .map(|interest| Interest {
                    digest: interest.digest,
                    blob: interest.blob,
                    tenant: interest.tenant,
                })
                .collect();
            if interests.as_ref() != Some(&noted) {
                let record = InterestsRecord {
                    interests: noted.clone(),
                };
                match write(&parts.run_dir.join(INTERESTS_RECORD), &record).await {
                    Ok(()) => interests = Some(noted),
                    Err(error) => tracing::debug!(%error, "the interests were not written"),
                }
            }
        }
        let Some(admission) = &parts.admission else {
            continue;
        };
        if sampled
            .as_ref()
            .is_none_or(|(at, _)| now.saturating_duration_since(*at) >= SAMPLE_EVERY)
        {
            let entries = parts.service.held_entries();
            let dirs = parts.dirs.clone();
            let Ok((manifests, truncated)) =
                tokio::task::spawn_blocking(move || held_complete(&entries, &dirs)).await
            else {
                continue;
            };
            let (_, _, draining) = admission.room();
            let sample = Stated {
                manifests,
                truncated,
                draining,
            };
            if stated.as_ref() != Some(&sample) {
                clock.changed(now);
            }
            sampled = Some((now, sample));
        }
        if clock.due(now) > now {
            continue;
        }
        let Some((_, sample)) = &sampled else {
            continue;
        };
        let (read_permits, buffer_bytes, _) = admission.room();
        sequence += 1;
        let record = ProviderInventoryRecord {
            generation: parts.generation,
            sequence,
            manifests: sample.manifests.clone(),
            truncated: sample.truncated,
            read_permits,
            buffer_bytes,
            draining: sample.draining,
            sampled_at_ms: unix_ms(),
            valid_for_secs: MAX_INVENTORY_VALID_SECS,
        };
        match write(&parts.run_dir.join(INVENTORY_RECORD), &record).await {
            Ok(()) => {
                clock.stated(now);
                stated = Some(sample.clone());
            }
            Err(error) => tracing::debug!(%error, "the provider inventory was not written"),
        }
    }
}

async fn write<T: serde::Serialize>(path: &Path, record: &T) -> Result<(), String> {
    let bytes = serde_json::to_vec(record).map_err(|error| error.to_string())?;
    let path = path.to_owned();
    match tokio::task::spawn_blocking(move || crate::records::store_bytes(&path, &bytes)).await {
        Ok(stored) => stored.map_err(|error| error.to_string()),
        Err(error) => Err(error.to_string()),
    }
}

fn unix_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        })
}

#[cfg(test)]
#[path = "inventory.test.rs"]
mod tests;
