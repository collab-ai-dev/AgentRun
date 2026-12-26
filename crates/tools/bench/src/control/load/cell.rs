//! The rows a store holds before it is measured, and what the cases name of them.

use std::time::{SystemTime, UNIX_EPOCH};

use agentrun_cp_store::Store;
use agentrun_cp_store::backend::{Access, Tx};
use agentrun_cp_store::logic::{anchors, archives, nodes, templates, tenants, toolkits};
use agentrun_identity::{NodeTag, SandboxId, TenantId, Uuid};
use agentrun_internal_api::feed::FeedMark;
use agentrun_internal_api::models::{
    AnchorCommand, NodeInstanceKey, StoreArchiveCommit, TenantRegistration,
};
use clap::Args;
use serde::Serialize;

use super::bodies;
use crate::error::{Result, part, refuse};

/// The sandboxes whose rows one transaction of the fill writes.
const TOGETHER: usize = 200;

/// The name of the tools release the templates are pinned to.
const TOOLS: &str = "bench-1";

/// What the store holds before the first case, and the size of what the cases write.
#[derive(Clone, Debug, Args, Serialize)]
pub struct Fill {
    /// Tombstones of killed sandboxes.
    #[arg(long, default_value_t = 100_000)]
    pub tombstones: usize,
    /// Anchors of sandboxes that were resumed and run.
    #[arg(long, default_value_t = 10_000)]
    pub active: usize,
    /// Anchors of paused sandboxes.
    #[arg(long, default_value_t = 5_000)]
    pub archived: usize,
    /// The objects of each archive.
    #[arg(long, default_value_t = 30)]
    pub objects: usize,
    /// Templates of one version.
    #[arg(long, default_value_t = 1_000)]
    pub templates: usize,
    /// Admitted nodes.
    #[arg(long, default_value_t = 500)]
    pub nodes: usize,
    /// The objects one collection round takes, of which the nodes claim half.
    #[arg(long, default_value_t = 1_000)]
    pub candidates: usize,
}

/// A filled store.
pub struct Cell {
    pub store: Store,
    pub tenant: TenantId,
    pub tag: NodeTag,
    pub nodes: Vec<NodeInstanceKey>,
    /// Sandboxes with an active anchor.
    pub active: Vec<String>,
    /// The names of the templates of [`Cell::tenant`].
    pub templates: Vec<String>,
    pub objects: usize,
    /// The objects of a collection round.
    pub candidates: usize,
    /// The place of the feeds once the store was filled.
    pub mark: FeedMark,
    /// Confirms a resume before it is asked, which the store refuses: the run must say so.
    pub broken: bool,
}

/// Unix milliseconds.
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// An archive, and the commands that resume the sandbox and let it run.
pub struct Archived {
    pub sandbox: String,
    pub commit: StoreArchiveCommit,
    pub resume: AnchorCommand,
    pub confirm: AnchorCommand,
    pub kill: AnchorCommand,
}

impl Cell {
    /// Writes `fill` to an empty store.
    pub fn fill(store: &Store, fill: &Fill) -> Result<Cell> {
        let write =
            |step: &'static str,
             body: &dyn Fn(&mut dyn Tx) -> agentrun_cp_store::error::Result<()>| {
                store.call_blocking(Access::Write, body).map_err(part(step))
            };
        let tenant = store
            .call_blocking(Access::Write, &|tx| {
                tenants::register(tx, &TenantRegistration::new("bench".to_owned()))
            })
            .map_err(part("giving the store a tenant"))?;
        let tools = bodies::tools()?;
        write("giving the store a tools release", &|tx| {
            toolkits::stage(tx, TOOLS, &tools)?;
            toolkits::activate(tx, TOOLS).map(drop)
        })?;
        let tag_of = |n: usize| format!("{n:08}");
        // One owner and one target at the least.
        let nodes: Vec<NodeInstanceKey> = (0..fill.nodes.max(2))
            .map(|n| NodeInstanceKey {
                node_id: format!("node-{n}"),
                instance_uid: Uuid::now_v7(),
            })
            .collect();
        let ids = TenantId::parse(&tenant.record.tenant_id)
            .ok()
            .zip(NodeTag::parse(&tag_of(0)).ok());
        let Some((tenant, tag)) = ids else {
            return refuse(format!(
                "the store named a tenant that is no ID: {:?}",
                tenant.record.tenant_id
            ));
        };
        let cell = Cell {
            store: store.clone(),
            tenant,
            tag,
            nodes,
            active: Vec::new(),
            templates: Vec::new(),
            objects: fill.objects,
            candidates: fill.candidates,
            mark: FeedMark::new("", 0),
            broken: false,
        };
        for (n, node) in cell.nodes.iter().enumerate() {
            let record = bodies::node_record(node, &tag_of(n))?;
            write("giving the store a node", &|tx| {
                nodes::register(tx, &record).map(drop)
            })?;
        }
        cell.fill_anchors(fill)
    }

    fn fill_anchors(mut self, fill: &Fill) -> Result<Cell> {
        for n in 0..fill.templates {
            let name = format!("t{n}");
            let template = bodies::template(&self.tenant.to_string(), &name, Uuid::now_v7())?;
            self.write("giving the store a template", &|tx| {
                templates::register(tx, &template).map(drop)
            })?;
            self.templates.push(name);
        }
        let mut left = fill.tombstones;
        while left > 0 {
            let some = left.min(TOGETHER);
            let kills = (0..some)
                .map(|_| {
                    Ok((
                        self.sandbox().to_string(),
                        bodies::kill(None, Uuid::now_v7())?,
                    ))
                })
                .collect::<Result<Vec<_>>>()?;
            self.write("giving the store a tombstone", &|tx| {
                for (sandbox, kill) in &kills {
                    anchors::put(tx, sandbox, kill)?;
                }
                Ok(())
            })?;
            left -= some;
        }
        for (count, runs) in [(fill.archived, false), (fill.active, true)] {
            for _ in 0..count {
                let one = self.archived(self.objects, false)?;
                self.write("giving the store an anchor", &|tx| {
                    archives::commit(tx, &one.commit)?;
                    if runs {
                        anchors::put(tx, &one.sandbox, &one.resume)?;
                        anchors::put(tx, &one.sandbox, &one.confirm)?;
                    }
                    Ok(())
                })?;
                if runs {
                    self.active.push(one.sandbox);
                }
            }
        }
        let horizon = self
            .store
            .call_blocking(Access::Read, &|tx| tx.horizon())
            .map_err(part("reading the feeds' place"))?;
        let stamp = u64::try_from(horizon.stamp).unwrap_or(0);
        self.mark = FeedMark::new(horizon.epoch, stamp);
        Ok(self)
    }

    fn write(
        &self,
        step: &'static str,
        body: &dyn Fn(&mut dyn Tx) -> agentrun_cp_store::error::Result<()>,
    ) -> Result<()> {
        self.store
            .call_blocking(Access::Write, body)
            .map_err(part(step))
    }

    /// A sandbox the store has not heard of, born on the first node.
    pub fn sandbox(&self) -> SandboxId {
        SandboxId::from_uuid(self.tenant, Uuid::now_v7(), self.tag)
    }

    /// The bodies of a new sandbox's archive of `objects` objects and of what follows it. With
    /// `settles`, its commit ends a pause operation that has to be there.
    pub fn archived(&self, objects: usize, settles: bool) -> Result<Archived> {
        let (owner, target) = (&self.nodes[0], &self.nodes[1]);
        let (sandbox, pause, resume) = (self.sandbox(), Uuid::now_v7(), Uuid::now_v7());
        let now = now_ms();
        let (commit, artifact) = bodies::archive(owner, sandbox, pause, settles, objects, now)?;
        Ok(Archived {
            sandbox: sandbox.to_string(),
            resume: bodies::resume(target, &artifact, resume, now)?,
            confirm: bodies::confirm(target, resume)?,
            kill: bodies::kill(Some(target), Uuid::now_v7())?,
            commit,
        })
    }
}
