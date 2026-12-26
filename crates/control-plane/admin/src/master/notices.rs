//! Node notices: what the store holds owed to nodes (the release of a kept copy; the cancel of a
//! fork child). Read 256 at a time in order; send 16 at a time (a release to the newest admitted
//! incarnation of its node, a cancel to the exact incarnation it names); forget each one
//! answered, and each cancel whose incarnation is no longer admitted; keep the rest. A node whose
//! fact stream does not speak, or that left a notice of this round unanswered, is not asked. A
//! round goes on behind the last notice it came to and starts over after the last page, so notices
//! that nobody answers delay the others by a round and never hide them. Both answers are
//! idempotent on the node.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use agentrun_internal_api::models::{
    NodeArtifactReleaseRequest, NodeCancelCreateRequest, NodeInstanceKey, NodeNotice,
    NodeNoticeKind,
};

use crate::context::{Context, Ports};
use crate::error::Result;
use crate::facts::NodeIdentity;
use crate::join::each;
use crate::master::{RoundFacts, STEP_CONCURRENCY, call, within};
use crate::metrics::Target;
use crate::nodes::{NodeApi, NodeTarget};
use crate::registry::Registry;
use crate::store::StoreApi;
use crate::tenure::Held;
use parking_lot::Mutex;

/// Notices one page reads.
pub const PAGE: u32 = 256;

/// Pages one round reads at most.
pub const PAGES: usize = 16;

/// How long a node has to do what a notice says. One that needs longer is told again.
const TELL_WITHIN: Duration = Duration::from_secs(5);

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

/// What one round delivers by.
struct Delivery<'a, P: Ports> {
    ctx: &'a Context<P>,
    registry: &'a Registry,
    facts: &'a RoundFacts,
    now_ms: i64,
    /// The nodes that left a notice of this round unanswered.
    silent: Mutex<BTreeSet<NodeIdentity>>,
}

impl<P: Ports> Delivery<'_, P> {
    /// Whether `target` is worth a call now.
    fn speaks(&self, target: &NodeIdentity) -> bool {
        let view = self.facts.view(target);
        view.is_some_and(|view| view.live(self.now_ms)) && !self.silent.lock().contains(target)
    }

    async fn send(&self, target: &NodeTarget, notice: &NodeNotice) -> bool {
        let (nodes, n) = (&self.ctx.nodes, &notice.notice);
        let answer = match n.kind {
            NodeNoticeKind::ReleaseKeptCopy => {
                let release = NodeArtifactReleaseRequest {
                    tenant_id: n.tenant_id.clone(),
                };
                let sent = nodes.release_artifact(target, &n.subject, &release);
                within("release a kept copy", TELL_WITHIN, sent).await.err()
            }
            NodeNoticeKind::CancelForkChild => {
                let cancel = NodeCancelCreateRequest {
                    instance_uid: target.instance_uid,
                };
                let sent = nodes.cancel_create(target, &n.subject, &cancel);
                within("cancel a fork child", TELL_WITHIN, sent).await.err()
            }
        };
        let Some(error) = answer else {
            return true;
        };
        self.ctx
            .metrics
            .call_failures_total
            .with(Target::Node)
            .inc();
        if error.code().is_none() {
            self.silent.lock().insert(NodeIdentity {
                node_id: target.node_id.clone(),
                instance_uid: target.instance_uid,
            });
        }
        false
    }

    /// Whether the notice was delivered, or has nobody to go to, and is forgotten.
    async fn deliver(&self, notice: &NodeNotice) -> bool {
        match route(notice, self.registry) {
            Route::Keep => return false,
            Route::Forget => {}
            Route::Send(target) => {
                let node = NodeIdentity {
                    node_id: target.node_id.clone(),
                    instance_uid: target.instance_uid,
                };
                if !self.speaks(&node) || !self.send(&target, notice).await {
                    return false;
                }
            }
        }
        match self.ctx.store.forget_notice(notice).await {
            Ok(()) => {
                self.ctx.metrics.notices_total.inc();
                true
            }
            Err(error) => {
                tracing::debug!(notice = notice.notice_id, error = %error, "an answered notice was not forgotten");
                false
            }
        }
    }
}

/// Where the next round goes on, and what the pass over the notices found until there.
#[derive(Debug, Default)]
pub struct NoticeMemory {
    /// The number of the last notice a round came to, zero for one that reads from the first.
    after: AtomicU64,
    /// The notices that this pass left, and when the oldest of them was written.
    left: i64,
    oldest: Option<i64>,
}

/// One step; answers the notices forgotten.
pub async fn run<P: Ports>(
    ctx: &Context<P>,
    registry: &Registry,
    facts: &RoundFacts,
    memory: &mut NoticeMemory,
    held: Held,
) -> Result<usize> {
    let mut forgotten = 0;
    let delivery = Delivery {
        ctx,
        registry,
        facts,
        now_ms: ctx.now_ms(),
        silent: Mutex::default(),
    };
    let NoticeMemory {
        after,
        left,
        oldest,
    } = memory;
    let after: &AtomicU64 = after;
    for _ in 0..PAGES {
        if !ctx.tenure.holds_fence(held.fence) {
            break;
        }
        let from = after.load(Ordering::Relaxed);
        if from == 0 {
            (*left, *oldest) = (0, None);
        }
        let page = ctx
            .store
            .notices(from, PAGE)
            .await
            .map_err(call("read node notices"))?;
        let mut calls = Vec::with_capacity(page.notices.len());
        for notice in &page.notices {
            let delivery = &delivery;
            calls.push(async move {
                // Where the time runs out, the next round goes on behind this one.
                after.store(notice.notice_id, Ordering::Relaxed);
                (notice, delivery.deliver(notice).await)
            });
        }
        each(calls, STEP_CONCURRENCY, |(notice, is_forgotten)| {
            if is_forgotten {
                forgotten += 1;
            } else {
                *left = left.saturating_add(1);
                let at = notice.created_at;
                *oldest = Some(oldest.map_or(at, |oldest| oldest.min(at)));
            }
        })
        .await;
        after.store(page.next.unwrap_or_default(), Ordering::Relaxed);
        if page.next.is_none() {
            let age_ms = oldest.map_or(0, |at| ctx.now_ms().saturating_sub(at));
            ctx.metrics.open_notices.set(*left);
            (ctx.metrics.oldest_notice_age_seconds).set(age_ms.max(0) / 1_000);
            break;
        }
    }
    Ok(forgotten)
}

#[cfg(test)]
#[path = "notices.test.rs"]
mod tests;
