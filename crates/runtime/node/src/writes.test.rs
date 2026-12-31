//! How often each flow of the engine takes the store's writers. A burst waits in line for them, so
//! one commit more in a create is felt by every create of the node: a count that grows here is a
//! decision, not a slip.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_identity::SandboxId;
use agentrun_node_store::{NodeState, WriterUse};

use crate::testing::{FakeNode, mutation, networked, sandbox};

/// The holds so far of the shard of `id` and of the node database, by use.
fn holds(node: &FakeNode, id: &SandboxId) -> Vec<(&'static str, WriterUse, u64)> {
    let engine = node.engine();
    let store = engine.store();
    let of = |name, writer: &agentrun_node_store::StoreWriter| {
        let uses = WriterUse::ALL.iter();
        uses.map(|of| (name, *of, writer.holds_of(*of)))
            .collect::<Vec<_>>()
    };
    let mut all = of("shard", store.shard_for(id).writer());
    all.extend(of("node", store.node().writer()));
    all
}

/// What `flow` of the sandbox `id` added to the holds.
fn taken(
    node: &FakeNode,
    id: &SandboxId,
    flow: impl FnOnce(),
) -> Vec<(&'static str, WriterUse, u64)> {
    let before = holds(node, id);
    flow();
    (holds(node, id).into_iter().zip(before))
        .map(|((name, of, now), (_, _, was))| (name, of, now - was))
        .filter(|(_, _, more)| *more > 0)
        .collect()
}

#[test]
fn the_flows_of_the_engine_hold_the_writers_as_counted() {
    for has_network in [false, true] {
        let node = FakeNode::new();
        let engine = node.engine();
        // The node's first run with a network has a block of marks reserved in the first shard, which
        // may be that of the sandbox counted here.
        let first = node.boot_request(sandbox());
        (engine.create_with_options(first, networked("sha256:policy"))).unwrap();
        let id = sandbox();
        let options = match has_network {
            true => networked("sha256:policy"),
            false => crate::StartOptions::default(),
        };
        let created = taken(&node, &id, || {
            let request = node.boot_request(id);
            engine.create_with_options(request, options).unwrap();
        });
        let snapped = taken(&node, &id, || {
            let request = crate::SnapshotRequest {
                mutation: mutation(),
                hook_timeout_ms: None,
            };
            engine.snapshot(id, request).unwrap();
        });
        let paused = taken(&node, &id, || {
            let request = crate::PauseRequest {
                mutation: mutation(),
                filesystem_only: false,
                drop_page_cache: false,
                hook_timeout_ms: None,
                archived: false,
            };
            engine.pause(id, request).unwrap();
        });
        let resumed = taken(&node, &id, || {
            let row = engine.resume(id, mutation()).unwrap();
            assert_eq!(row.state(), NodeState::Running);
        });
        let killed = taken(&node, &id, || {
            engine.kill(id, mutation()).unwrap();
        });
        let sorted = |mut all: Vec<(&'static str, WriterUse, u64)>| {
            all.sort_by_key(|(name, of, _)| (*name, format!("{of:?}")));
            all
        };
        let with = |own: &[(&'static str, WriterUse, u64)], network| {
            let mut all = own.to_vec();
            if has_network && network > 0 {
                all.push(("shard", WriterUse::Network, network));
            }
            sorted(all)
        };
        let step = |holds| ("shard", WriterUse::Step, holds);
        let seal = ("shard", WriterUse::Seal, 1);
        let records = |holds| ("node", WriterUse::StepRecords, holds);
        assert_eq!(
            [created, snapped, paused, resumed, killed].map(sorted),
            [
                with(&[("shard", WriterUse::Admission, 1), step(1)], 1),
                with(&[step(1), seal, records(1)], 0),
                // The end of a run gives its network back in the step's own commit.
                with(&[step(2), seal, records(1)], 0),
                with(&[step(2)], 1),
                with(&[step(2)], 0),
            ],
            "create, snapshot, pause, resume, kill; a network: {has_network}"
        );
    }
}
