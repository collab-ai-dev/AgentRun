//! Template targets: read the store's template generation; read the distributed set again when it
//! moved and at least every 30 s; read the pushed toolkits every round; push the set, the toolkits
//! and the tools images and kernels to each admitted node whose accepted set differs. A node that
//! joins is told in the round that sees it.
//!
//! A push carries the tenure's fence and a revision that rises whenever the set changes; a node
//! accepts a higher fence, or the same fence with a higher revision.

use std::collections::BTreeMap;
use std::time::Duration;

use agentrun_internal_api::models::{
    PushedToolkit, RegisteredTemplateRef, TemplateTargetPush, ToolsImage, ToolsKernel,
    ToolsReleaseState, ToolsReleases,
};

use crate::context::{Context, Ports};
use crate::error::Result;
use crate::facts::NodeIdentity;
use crate::master::{Policies, call};
use crate::metrics::Target;
use crate::nodes::{NodeApi, NodeTarget};
use crate::registry::Registry;
use crate::store::{PolicyRead, StoreApi};
use crate::tenure::Held;

/// The longest the distributed set goes unread.
pub const SET_MAX_AGE: Duration = Duration::from_secs(30);

/// The most templates a push carries.
pub const MAX_TEMPLATES: usize = 1024;

/// What a push carries besides its fence and revision.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TargetSet {
    pub templates: Vec<RegisteredTemplateRef>,
    pub toolkits: Vec<PushedToolkit>,
    pub tools: Vec<ToolsImage>,
    pub kernels: Vec<ToolsKernel>,
}

/// The tools images and kernels every node should hold: those of every release not retired.
pub fn tools_of(releases: &ToolsReleases) -> (Vec<ToolsImage>, Vec<ToolsKernel>) {
    let mut images = Vec::new();
    let mut kernels = Vec::new();
    for release in releases
        .releases
        .iter()
        .filter(|r| r.state != ToolsReleaseState::Retired)
    {
        images.extend(release.images.iter().cloned());
        kernels.extend(release.kernels.iter().flatten().cloned());
    }
    (images, kernels)
}

/// What the step remembers between rounds.
#[derive(Debug, Default)]
pub struct TargetsMemory {
    generation: Option<u64>,
    read_at: Option<Duration>,
    templates: Vec<RegisteredTemplateRef>,
    tools: Vec<ToolsImage>,
    kernels: Vec<ToolsKernel>,
    set: Option<TargetSet>,
    revision: u64,
    acked: BTreeMap<NodeIdentity, (u64, u64)>,
}

impl TargetsMemory {
    /// Forgets what nodes accepted (a new tenure pushes everything again).
    pub fn forget_acks(&mut self) {
        self.acked.clear();
    }

    /// The revision of the current set.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The memory after its tenure ended: nothing read and nothing accepted, with the revision
    /// kept. The store gives a holder that claims again within its lease the fence it had, and
    /// a node takes a push of a fence it knows only at a higher revision: one counted again
    /// from 0 would be refused until the fence moved.
    pub fn ended(&self) -> Self {
        TargetsMemory {
            revision: self.revision,
            ..TargetsMemory::default()
        }
    }

    /// Moves to `set`, raising the revision when it changed.
    pub fn adopt(&mut self, set: TargetSet) -> bool {
        if self.set.as_ref() == Some(&set) {
            return false;
        }
        self.set = Some(set);
        self.revision = self.revision.saturating_add(1);
        true
    }

    /// Whether `node` holds the current set at `fence`.
    pub fn current(&self, node: &NodeIdentity, fence: u64) -> bool {
        self.acked.get(node) == Some(&(fence, self.revision))
    }
}

/// One step.
pub async fn run<P: Ports>(
    ctx: &Context<P>,
    registry: &Registry,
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
    if moved || stale {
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
        let (tools, kernels) = tools_of(&releases);
        memory.templates = distributed.templates;
        memory.templates.truncate(MAX_TEMPLATES);
        memory.tools = tools;
        memory.kernels = kernels;
        memory.read_at = Some(now);
        if generation.is_some() {
            memory.generation = generation;
        }
    }
    let toolkits = ctx
        .store
        .pushed_toolkits()
        .await
        .map_err(call("read the pushed toolkits"))?;
    memory.adopt(TargetSet {
        templates: memory.templates.clone(),
        toolkits: toolkits.toolkits,
        tools: memory.tools.clone(),
        kernels: memory.kernels.clone(),
    });
    let Some(set) = memory.set.clone() else {
        return Ok(());
    };
    let push = TemplateTargetPush {
        fence: held.fence,
        revision: memory.revision,
        templates: set.templates,
        toolkits: Some(set.toolkits),
        tools: Some(set.tools),
        kernels: Some(set.kernels),
    };
    let admitted = registry.admitted_records();
    memory
        .acked
        .retain(|node, _| admitted.iter().any(|r| NodeIdentity::of(r) == *node));
    for record in admitted {
        let node = NodeIdentity::of(&record);
        if memory.current(&node, held.fence) || !ctx.tenure.holds_fence(held.fence) {
            continue;
        }
        match ctx
            .nodes
            .push_targets(&NodeTarget::of(&record), &push)
            .await
        {
            Ok(ack) => {
                if !ack.refused.is_empty() {
                    tracing::info!(node = %node.node_id, refused = ack.refused.len(), "a node refused some template targets");
                }
                memory
                    .acked
                    .insert(node, (ack.accepted_fence, ack.accepted_revision));
                ctx.metrics.target_pushes_total.inc();
            }
            Err(error) => {
                ctx.metrics.call_failures_total.with(Target::Node).inc();
                tracing::debug!(node = %node.node_id, error = %error, "a template target push failed");
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "targets.test.rs"]
mod tests;
