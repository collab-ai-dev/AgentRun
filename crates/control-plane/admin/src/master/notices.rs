//! Node notices: what the store holds owed to nodes (the release of a kept copy; the cancel of a
//! fork child). Read 256 at a time in order; send 16 at a time (a release to the newest admitted
//! incarnation of its node, a cancel to the exact incarnation it names); forget each one
//! answered, and each cancel whose incarnation is no longer admitted; keep the rest. A round goes
//! on where the last one stopped and starts over after the last page, so notices that nobody
//! answers delay the others by a round and never hide them. Both answers are idempotent on the node.

use agentrun_internal_api::models::{
    NodeArtifactReleaseRequest, NodeCancelCreateRequest, NodeInstanceKey, NodeNotice,
    NodeNoticeKind,
};

use crate::context::{Context, Ports};
use crate::error::Result;
use crate::join::join_chunked;
use crate::master::{STEP_CONCURRENCY, call};
use crate::metrics::Target;
use crate::nodes::{NodeApi, NodeTarget};
use crate::registry::Registry;
use crate::store::StoreApi;
use crate::tenure::Held;

/// Notices one page reads.
pub const PAGE: u32 = 256;

/// Pages one round reads at most.
pub const PAGES: usize = 16;

/// Where a notice goes, or `None` when it is forgotten unsent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Route {
    /// Send it to this incarnation.
    Send(NodeTarget),
    /// Forget it: its incarnation is no longer admitted.
    Forget,
    /// Keep it: no admitted incarnation can take it now.
    Keep,
}

/// Where a notice goes.
pub fn route(notice: &NodeNotice, registry: &Registry) -> Route {
    let n = &notice.notice;
    match n.kind {
        NodeNoticeKind::ReleaseKeptCopy => match registry.newest_admitted(&n.node_id) {
            Some(record) => Route::Send(NodeTarget::of(record)),
            None => Route::Keep,
        },
        NodeNoticeKind::CancelForkChild => {
            let Some(instance_uid) = n.instance_uid else {
                return Route::Forget;
            };
            let key = NodeInstanceKey {
                node_id: n.node_id.clone(),
                instance_uid,
            };
            match registry.target(&key) {
                Some(target) => Route::Send(target),
                None => Route::Forget,
            }
        }
    }
}

async fn deliver<P: Ports>(ctx: &Context<P>, registry: &Registry, notice: &NodeNotice) -> bool {
    let n = &notice.notice;
    let answered = match route(notice, registry) {
        Route::Keep => return false,
        Route::Forget => true,
        Route::Send(target) => match n.kind {
            NodeNoticeKind::ReleaseKeptCopy => ctx
                .nodes
                .release_artifact(
                    &target,
                    &n.subject,
                    &NodeArtifactReleaseRequest {
                        tenant_id: n.tenant_id.clone(),
                    },
                )
                .await
                .is_ok(),
            NodeNoticeKind::CancelForkChild => ctx
                .nodes
                .cancel_create(
                    &target,
                    &n.subject,
                    &NodeCancelCreateRequest {
                        instance_uid: target.instance_uid,
                    },
                )
                .await
                .is_ok(),
        },
    };
    if !answered {
        ctx.metrics.call_failures_total.with(Target::Node).inc();
        return false;
    }
    match ctx.store.forget_notice(notice).await {
        Ok(()) => {
            ctx.metrics.notices_total.inc();
            true
        }
        Err(error) => {
            tracing::debug!(notice = notice.notice_id, error = %error, "an answered notice was not forgotten");
            false
        }
    }
}

/// Where the next round goes on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NoticeMemory {
    /// The number of the last notice read, zero for a round that reads from the first one.
    after: u64,
}

/// One step; answers the notices forgotten.
pub async fn run<P: Ports>(
    ctx: &Context<P>,
    registry: &Registry,
    memory: &mut NoticeMemory,
    held: Held,
) -> Result<usize> {
    let mut forgotten = 0;
    for _ in 0..PAGES {
        if !ctx.tenure.holds_fence(held.fence) {
            break;
        }
        let page = ctx
            .store
            .notices(memory.after, PAGE)
            .await
            .map_err(call("read node notices"))?;
        let mut calls = Vec::with_capacity(page.notices.len());
        for n in &page.notices {
            calls.push(deliver(ctx, registry, n));
        }
        let results = join_chunked(calls, STEP_CONCURRENCY).await;
        forgotten += results.iter().filter(|r| **r).count();
        memory.after = page.next.unwrap_or_default();
        if page.next.is_none() {
            break;
        }
    }
    Ok(forgotten)
}

#[cfg(test)]
#[path = "notices.test.rs"]
mod tests;
