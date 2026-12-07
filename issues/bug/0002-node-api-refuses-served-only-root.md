---
id: 2
title: "node-api start refuses a workload whose root realizations are served only"
type: bug
labels: [type/bug, area/node, area/control-plane, priority/p2]
status: closed
opened: 2026-12-04
milestone: M6
closed: 2026-12-05
resolution: fixed in the commit after 3530fe3 (a start carries its allowed root realizations into the engine)
---

## Summary

`workload_start` in `crates/runtime/node-api/src/start.rs` refuses any workload whose `rootfs`
list is non-empty and lacks `RootfsRealization::Assembled` (`unsupported: a root realization other
than an assembled one`). Since `bf7ee00` a node's inventory states a served root while its remote
process serves, and the placement engine matches a request's root realizations against it, so
placement can now hand a node a served-only ask that the node then refuses. It only happens where an
operator configures a policy whose `rootfs` is `[served]` alone; the default is
`[served, assembled]`.

## Environment

- Commit: `1a7bf44` (`implementation`); any host (logic bug, no VM needed).

## Steps to reproduce

1. Configure a cell policy with `rootfs = ["served"]` (`crates/control-plane/api/src/config.rs`,
   field `rootfs`, default `d_rootfs()` = `[Served, Assembled]`).
2. Create a sandbox under that policy on a node whose remote process serves (its inventory states
   `RootRealization::Served`, `crates/runtime/node-api/src/facts/inventory.rs`).
3. Placement offers the node (`crates/control-plane/placement/src/engine.rs` matches
   `Subject::RootRealization`); the node's create arrives with `workload.rootfs = [Served]`.

## Expected behavior

A node that states a served root realizes the root as served (or the cell does not place a
served-only ask on it), and the create runs.

## Actual behavior

The node answers `unsupported` ("a root realization other than an assembled one") and the create
fails on every node that placement found eligible.

## Logs and evidence

```rust
// crates/runtime/node-api/src/start.rs, fn workload_start
if !workload.rootfs.is_empty()
    && !workload.rootfs.contains(&internal::RootfsRealization::Assembled)
{
    return Err(NodeApiError::unsupported(
        "a root realization other than an assembled one",
    ));
}
```

## Analysis

The refusal predates the inventory change: while no node stated a served root, placement could not
send a served-only ask, and the check was a guard. `bf7ee00` ("inventory states served roots and
device memory") made the ask reachable without lifting the guard.

## Proposed next steps

Either realize a served root at start (the start path then has to choose served when the list
names only `Served`), or keep the refusal and stop the inventory from stating `Served` until the
start honors it. The first serves density (no assembly copy); the second is the smaller change.

## Acceptance criteria

- [x] A served-only create placed on a serving node runs, or is never placed there.
- [x] A node-api test covers a workload with `rootfs = [Served]`.

## Resolution

The first proposal is built (a served root realized at start), following
`docs/node/disks/roots.md`, "Laying out a published disk", and `docs/lifecycle/create.md`, "The
pull's refusals":

- `RootSet` (`crates/runtime/node/src/entry/mod.rs`) is the start's allowed set, carried in
  `StartOptions::roots`; a list that names none allows both. The node API fills it from a
  workload's, an archived restore's and a fork child's `rootfs` (`start::root_set`), and no longer
  refuses a served-only list.
- A fetch (`Engine::fetch_closure`) serves a chained disk where `served` is allowed and the remote
  process serves, lays it out where `assembled` is allowed (a serving node then serves the memory
  alone), and refuses before any fetch otherwise: `node_fault` where only `served` is allowed and
  the node serves no disks now, else `node_infeasible`, both with the root set as the subject.
- A pull refuses a set without `served` (`node_infeasible`, the root set) before any place is
  taken.
- A disk the closure holds as a file starts under either.

The reading is recorded in `docs/decisions/open-questions-m0.md`, "What a node states of its
roots, memory and holdings".

Tests: `a_start_carries_the_root_realizations_it_allows` (`crates/runtime/node-api/src/start.test.rs`),
`a_serving_node_lays_out_the_disk_of_a_start_that_allows_no_served_root` and
`a_served_only_start_is_refused_before_any_fetch_where_its_disk_would_be_laid_out`
(`crates/runtime/node/src/entry/remote.test.rs`), `a_start_that_allows_no_served_root_pulls_nothing`
(`crates/runtime/node/src/entry/pull.test.rs`).

## References

- `crates/runtime/node-api/src/start.rs` (`workload_start`)
- `crates/runtime/node-api/src/facts/inventory.rs` (`root_realization`)
- `crates/control-plane/api/src/config.rs` (`d_rootfs`), `crates/control-plane/placement/src/engine.rs`
- Commit `bf7ee00`
- `docs/contracts/placement.md`, `docs/node/remote-process.md`
