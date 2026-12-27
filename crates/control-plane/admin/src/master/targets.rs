//! Template targets: read the store's template generation; read the distributed set again when it
//! moved and at least every 30 s; read the pushed toolkits every round; push the set, the toolkits
//! and the tools images and kernels to each admitted node whose accepted set differs and whose
//! fact stream speaks. A node that joins or comes back is told in the round after its first frame,
//! and so is one whose control process started again: it is heard on a new stream.
//!
//! A push carries the tenure's fence and a revision that rises whenever the set changes; a node
//! accepts a higher fence, or the same fence with a higher revision, and answers a push it holds
//! already as it did the first time. The pushes run side by side, a node that did not take one
//! waits before the next, and a round whose time runs out goes on behind the last node it served.

use std::collections::BTreeMap;
use std::time::Duration;

use agentrun_internal_api::models::{
    PushedToolkit, RegisteredTemplateRef, TemplateTargetPush, ToolsImage, ToolsKernel,
    ToolsReleaseState, ToolsReleases,
};

use crate::context::{Context, Ports};
use crate::error::Result;
use crate::facts::NodeIdentity;
use crate::join::each;
use crate::master::{Policies, RoundFacts, call};
use crate::metrics::Target;
use crate::nodes::{EncodedPush, NodeApi, NodeTarget};
use crate::registry::Registry;
use crate::store::{PolicyRead, StoreApi};
use crate::tenure::Held;

/// The longest the distributed set goes unread.
pub const SET_MAX_AGE: Duration = Duration::from_secs(30);

/// Pushes sent at once.
pub const PUSHES: usize = 32;

/// How long a node that did not take a push waits for the next one: from the first to the last.
pub const AGAIN: (Duration, Duration) = (Duration::from_secs(5), Duration::from_secs(60));

/// What a push carries besides its fence and revision.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TargetSet {
    pub templates: Vec<RegisteredTemplateRef>,
    /// None before the toolkits were read once: a push without them lets a node keep what it has.
    pub toolkits: Option<Vec<PushedToolkit>>,
    pub tools: Vec<ToolsImage>,
    pub kernels: Vec<ToolsKernel>,
}

/// The tools images and kernels every node should hold: those of every release not retired.
/// The files stand in the order the releases name them, each once: a file that two releases ship
/// is one file for a node.
pub fn tools_of(releases: &ToolsReleases) -> (Vec<ToolsImage>, Vec<ToolsKernel>) {
    let mut images: Vec<ToolsImage> = Vec::new();
    let mut kernels: Vec<ToolsKernel> = Vec::new();
    for release in releases
        .releases
        .iter()
        .filter(|r| r.state != ToolsReleaseState::Retired)
    {
        for image in &release.images {
            if !images.contains(image) {
                images.push(image.clone());
            }
        }
        for kernel in release.kernels.iter().flatten() {
            if !kernels.contains(kernel) {
                kernels.push(kernel.clone());
            }
        }
    }
    (images, kernels)
}

/// What a node answered to its last push.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Acked {
    fence: u64,
    revision: u64,
    /// The stream that the node was heard on when it was told. A control process keeps the set in
    /// its memory, so one that is heard on another stream may have to be told again.
    stream: u64,
}

/// What the step remembers between rounds.
#[derive(Debug, Default)]
pub struct TargetsMemory {
    generation: Option<u64>,
    read_at: Option<Duration>,
    templates: Vec<RegisteredTemplateRef>,
    toolkits: Option<Vec<PushedToolkit>>,
    tools: Vec<ToolsImage>,
    kernels: Vec<ToolsKernel>,
    set: Option<TargetSet>,
    revision: u64,
    acked: BTreeMap<NodeIdentity, Acked>,
    /// The nodes that did not take the last push: how often in a row, and when they are asked
    /// again.
    waiting: BTreeMap<NodeIdentity, (u32, Duration)>,
    /// The push of the current revision as it is sent, once for all nodes.
    encoded: Option<EncodedPush>,
    /// The last node served.
    after: Option<NodeIdentity>,
    /// Whether the store had no room for some versions when it was read last.
    is_cut: bool,
}

impl TargetsMemory {
    /// The revision of the current set.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Moves to `set`, raising the revision when it changed.
    pub fn adopt(&mut self, set: TargetSet) -> bool {
        if self.set.as_ref() == Some(&set) {
            return false;
        }
        self.set = Some(set);
        self.revision = self.revision.saturating_add(1);
        self.encoded = None;
        true
    }

    /// The push of the current set under `fence`.
    fn push(&mut self, fence: u64) -> Result<Option<EncodedPush>> {
        if let Some(encoded) = &self.encoded {
            return Ok(Some(encoded.clone()));
        }
        let Some(set) = &self.set else {
            return Ok(None);
        };
        let push = TemplateTargetPush {
            fence,
            revision: self.revision,
            templates: set.templates.clone(),
            toolkits: set.toolkits.clone(),
            tools: Some(set.tools.clone()),
            kernels: Some(set.kernels.clone()),
        };
        let encoded = EncodedPush::of(&push).map_err(call("encode the template targets"))?;
        self.encoded = Some(encoded.clone());
        Ok(Some(encoded))
    }

    /// Takes the fence and revision that a node heard on `stream` accepted, or that it gave no
    /// answer, at `now`.
    fn answered(
        &mut self,
        node: NodeIdentity,
        stream: u64,
        accepted: Option<(u64, u64)>,
        now: Duration,
    ) {
        match accepted {
            Some((fence, revision)) => {
                self.waiting.remove(&node);
                let acked = Acked {
                    fence,
                    revision,
                    stream,
                };
                self.acked.insert(node.clone(), acked);
            }
            None => {
                let (failures, at) = self.waiting.entry(node.clone()).or_default();
                *at = now + AGAIN.0.saturating_mul(1 << (*failures).min(8)).min(AGAIN.1);
                *failures = failures.saturating_add(1);
            }
        }
        self.after = Some(node);
    }

    /// Whether `node`, heard on `stream`, holds the current set at `fence`. Of a node that is not
    /// heard, what it answered last stands.
    pub fn current(&self, node: &NodeIdentity, stream: Option<u64>, fence: u64) -> bool {
        self.acked.get(node).is_some_and(|acked| {
            (acked.fence, acked.revision) == (fence, self.revision)
                && stream.is_none_or(|stream| stream == acked.stream)
        })
    }
}

/// Reads the distributed set again and remembers it, as of `now` and `generation`.
async fn read_set<P: Ports>(
    ctx: &Context<P>,
    memory: &mut TargetsMemory,
    now: Duration,
    generation: Option<u64>,
) -> Result<()> {
    let distributed = ctx
        .store
        .distributed_templates()
        .await
        .map_err(call("read the distributed templates"))?;
    let releases = ctx
        .store
        .tools_releases()
        .await
        .map_err(call("read the tools releases"))?;
    (memory.tools, memory.kernels) = tools_of(&releases);
    memory.templates = distributed.templates;
    let left_out = i64::from(distributed.left_out);
    if left_out > 0 && !memory.is_cut {
        tracing::warn!(
            left_out,
            "nodes are not told of every version that starts restore"
        );
    }
    memory.is_cut = left_out > 0;
    ctx.metrics.templates_not_pushed.set(left_out);
    memory.read_at = Some(now);
    if generation.is_some() {
        memory.generation = generation;
    }
    Ok(())
}

/// One step. A part of the set that was not read stands as it was read last, so that the rest of
/// it still reaches the nodes; the step then ends with that read's failure.
pub async fn run<P: Ports>(
    ctx: &Context<P>,
    registry: &Registry,
    facts: &RoundFacts,
    policies: &Policies,
    memory: &mut TargetsMemory,
    held: Held,
) -> Result<()> {
    let now = ctx.clock.monotonic();
    let held_policies = policies.mark();
    let generation = match ctx.store.policy_snapshot(held_policies.as_ref()).await {
        Ok(PolicyRead::Unchanged {
            template_generation,
        }) => Some(template_generation),
        Ok(PolicyRead::Changed(snapshot)) => {
            let g = snapshot.template_generation;
            policies.set(*snapshot);
            Some(g)
        }
        Err(error) => {
            ctx.metrics.call_failures_total.with(Target::Store).inc();
            tracing::debug!(error = %error, "the policy snapshot was not read");
            None
        }
    };
    let moved = generation.is_some() && generation != memory.generation;
    let stale = memory
        .read_at
        .is_none_or(|at| now.saturating_sub(at) >= SET_MAX_AGE);
    let mut unread = None;
    if moved || stale {
        match read_set(ctx, memory, now, generation).await {
            Ok(()) => {}
            // A set that was never read is no set: a node would let go of all it holds.
            Err(error) if memory.read_at.is_none() => return Err(error),
            Err(error) => unread = Some(error),
        }
    }
    let toolkits = ctx.store.pushed_toolkits().await;
    match toolkits.map_err(call("read the pushed toolkits")) {
        Ok(read) => memory.toolkits = Some(read.toolkits),
        Err(error) => unread = Some(error),
    }
    push_set(ctx, registry, facts, memory, held, now).await?;
    unread.map_or(Ok(()), Err)
}

/// Pushes the set as it was read last to each node that is not known to hold it.
async fn push_set<P: Ports>(
    ctx: &Context<P>,
    registry: &Registry,
    facts: &RoundFacts,
    memory: &mut TargetsMemory,
    held: Held,
    now: Duration,
) -> Result<()> {
    memory.adopt(TargetSet {
        templates: memory.templates.clone(),
        toolkits: memory.toolkits.clone(),
        tools: memory.tools.clone(),
        kernels: memory.kernels.clone(),
    });
    let is_admitted = |node: &NodeIdentity| registry.get_identity(node).is_some_and(|r| r.admitted);
    memory.acked.retain(|node, _| is_admitted(node));
    memory.waiting.retain(|node, _| is_admitted(node));
    let now_ms = ctx.now_ms();
    let mut owed: Vec<(NodeIdentity, u64, NodeTarget)> = Vec::new();
    let mut without = 0i64;
    for record in registry.records().filter(|record| record.admitted) {
        let node = NodeIdentity::of(record);
        // A node that does not speak costs a connection attempt each round, and takes nothing.
        let speaking = facts.view(&node).filter(|view| view.live(now_ms));
        let stream = speaking.map(|view| view.stream);
        if memory.current(&node, stream, held.fence) {
            continue;
        }
        without += 1;
        let waits = memory.waiting.get(&node).is_some_and(|(_, at)| *at > now);
        if let Some(stream) = stream
            && !waits
        {
            owed.push((node, stream, NodeTarget::of(record)));
        }
    }
    ctx.metrics.nodes_without_targets.set(without);
    if owed.is_empty() {
        return Ok(());
    }
    let Some(push) = memory.push(held.fence)? else {
        return Ok(());
    };
    if let Some(last) = &memory.after {
        let behind = owed.partition_point(|(node, ..)| node <= last);
        owed.rotate_left(behind);
    }
    let mut calls = Vec::with_capacity(owed.len());
    for (node, stream, target) in &owed {
        let push = &push;
        calls.push(async move {
            if !ctx.tenure.holds_fence(held.fence) {
                return None;
            }
            Some((node, *stream, ctx.nodes.push_targets(target, push).await))
        });
    }
    each(calls, PUSHES, |answer| {
        let Some((node, stream, answer)) = answer else {
            return;
        };
        let accepted = match answer {
            Ok(ack) => {
                if !ack.refused.is_empty() {
                    tracing::info!(node = %node.node_id, refused = ack.refused.len(), "a node refused some template targets");
                }
                ctx.metrics.target_pushes_total.inc();
                Some((ack.accepted_fence, ack.accepted_revision))
            }
            Err(error) => {
                ctx.metrics.call_failures_total.with(Target::Node).inc();
                tracing::debug!(node = %node.node_id, error = %error, "a template target push failed");
                None
            }
        };
        memory.answered(node.clone(), stream, accepted, ctx.clock.monotonic());
    })
    .await;
    Ok(())
}

#[cfg(test)]
#[path = "targets.test.rs"]
mod tests;
