//! The end of durable disk versions: each minute, ask the store to end those whose end time is
//! ten minutes past, a page after the other until one comes back short. From its end time on no
//! list and no create is told of a version; the ten minutes are for clocks that disagree.
//!
//! The store ends each version in a transaction of its own. One that it cannot end is counted
//! and passed by: the next page begins behind it, so it keeps no later one alive.

use std::time::Duration;

use agentrun_internal_api::models::{DiskVersionExpiryPlace, DiskVersionExpiryRequest};

use crate::context::{Context, Ports};
use crate::error::Result;
use crate::master::call;
use crate::store::StoreApi;
use crate::tenure::Held;

/// The versions of one page at most.
pub const PAGE: u32 = 256;

/// How long past its end time a version is ended.
pub const GRACE: Duration = Duration::from_secs(600);

/// The time between two passes.
pub const INTERVAL: Duration = Duration::from_secs(60);

/// What the step remembers between rounds.
#[derive(Debug, Default)]
pub struct ExpiryMemory {
    last: Option<Duration>,
    /// Where a pass that ran out of time goes on.
    place: Option<DiskVersionExpiryPlace>,
}

/// One step; answers the versions ended.
pub async fn run<P: Ports>(ctx: &Context<P>, memory: &mut ExpiryMemory, held: Held) -> Result<u64> {
    let now = ctx.clock.monotonic();
    let is_due = memory
        .last
        .is_none_or(|last| now.saturating_sub(last) >= INTERVAL);
    if memory.place.is_none() && !is_due {
        return Ok(0);
    }
    if memory.place.is_none() {
        memory.last = Some(now);
    }
    let mut ended = 0;
    while ctx.tenure.holds_fence(held.fence) {
        let request = DiskVersionExpiryRequest {
            grace_secs: GRACE.as_secs(),
            limit: PAGE,
            after: memory.place.clone(),
        };
        let page = ctx
            .store
            .expire_disk_versions(&request)
            .await
            .map_err(call("end disk versions"))?;
        ended += page.ended;
        let metrics = &ctx.metrics;
        metrics.disk_versions_expired_total.add(page.ended);
        metrics.disk_version_expiry_failures_total.add(page.failed);
        let behind = page.next.as_ref().map_or(0, |next| {
            let due = i64::try_from(next.expires_at_ms).unwrap_or(i64::MAX);
            let grace = i64::try_from(GRACE.as_millis()).unwrap_or(i64::MAX);
            (ctx.now_ms().saturating_sub(due).saturating_sub(grace) / 1_000).max(0)
        });
        metrics.disk_version_expiry_behind_seconds.set(behind);
        memory.place = page.next;
        if memory.place.is_none() {
            break;
        }
    }
    Ok(ended)
}

#[cfg(test)]
#[path = "expiry.test.rs"]
mod tests;
