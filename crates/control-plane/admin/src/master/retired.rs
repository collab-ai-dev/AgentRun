//! Retired hosts: an operator who retires an incarnation says that its host is gone, and with it
//! the runs that nothing else holds. The store ends them, a page of the incarnation's anchors in
//! one transaction, under the tenure's fence; the round asks it page by page until no anchor is
//! active there.
//!
//! A sandbox with a replica, or whose restore there was not confirmed, waits for the step that
//! restores or reverts it, so such an incarnation is asked for again every minute. A new holder
//! starts from the store's list, and what the one before it ended is ended.

use std::collections::BTreeMap;

use crate::context::{Context, Ports};
use crate::error::Result;
use crate::facts::NodeIdentity;
use crate::master::call;
use crate::store::StoreApi;
use crate::tenure::Held;

/// How often the list of retired incarnations is read.
const LIST_EVERY_MS: i64 = 30_000;

/// Pages one round settles at most: 256 anchors.
const PAGES: usize = 4;

/// How long an incarnation waits where something is left at it, or the store refused it.
const AGAIN_MS: i64 = 60_000;

/// Where the settling of one incarnation stands.
#[derive(Clone, Debug, Default)]
struct Place {
    /// The last anchor that the pass came to.
    after: Option<String>,
    /// When it is asked for again.
    again_at: i64,
}

/// What the step remembers.
#[derive(Debug, Default)]
pub struct RetiredMemory {
    listed_at: Option<i64>,
    nodes: BTreeMap<NodeIdentity, Place>,
}

/// One step; answers the sandboxes that ended.
pub async fn run<P: Ports>(
    ctx: &Context<P>,
    memory: &mut RetiredMemory,
    held: Held,
) -> Result<u64> {
    let now_ms = ctx.now_ms();
    let is_due = |at: i64| now_ms.saturating_sub(at) >= LIST_EVERY_MS;
    if memory.listed_at.is_none_or(is_due) {
        let listed = ctx.store.retired_incarnations().await;
        let listed = listed.map_err(call("read the retired incarnations"))?;
        let nodes = listed.incarnations.iter().map(NodeIdentity::of_key);
        let mut known = std::mem::take(&mut memory.nodes);
        memory.nodes = nodes
            .map(|node| {
                let place = known.remove(&node).unwrap_or_default();
                (node, place)
            })
            .collect();
        memory.listed_at = Some(now_ms);
    }
    let mut left = PAGES;
    let mut ended = 0;
    let due: Vec<NodeIdentity> = (memory.nodes.iter())
        .filter(|(_, place)| place.again_at <= now_ms)
        .map(|(node, _)| node.clone())
        .collect();
    for node in due {
        while left > 0 && ctx.tenure.holds_fence(held.fence) {
            let Some(place) = memory.nodes.get_mut(&node) else {
                break;
            };
            left -= 1;
            let cell = &ctx.settings.cell_id;
            let after = place.after.as_deref();
            let answer = (ctx
                .store
                .settle_retired(&node.key(), cell, held.fence, after))
            .await;
            let page = match answer {
                Ok(page) => page,
                // The store does not answer: it answers no other either.
                Err(error) if error.code().is_none() => {
                    return Err(call("settle a retired incarnation")(error));
                }
                Err(error) => {
                    tracing::warn!(node = %node.node_id, %error, "a retired incarnation is not settled");
                    place.again_at = now_ms.saturating_add(AGAIN_MS);
                    break;
                }
            };
            ended += page.ended;
            ctx.metrics.host_lost_total.add(page.ended);
            if page.ended > 0 {
                tracing::info!(
                    node = %node.node_id,
                    instance = %node.instance_uid,
                    ended = page.ended,
                    waiting = page.waiting,
                    "sandboxes ended with their retired host"
                );
            }
            if page.settled {
                memory.nodes.remove(&node);
                break;
            }
            place.after = page.next;
            if place.after.is_none() {
                place.again_at = now_ms.saturating_add(AGAIN_MS);
                break;
            }
        }
    }
    let unsettled = i64::try_from(memory.nodes.len()).unwrap_or(i64::MAX);
    ctx.metrics.retired_unsettled.set(unsettled);
    Ok(ended)
}

#[cfg(test)]
#[path = "retired.test.rs"]
mod tests;
