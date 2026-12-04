---
id: 2
title: "node-api start refuses a workload whose root realizations are served only"
type: bug
labels: [type/bug, area/node, area/control-plane, priority/p2]
status: open
opened: 2026-12-04
milestone: M6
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

- [ ] A served-only create placed on a serving node runs, or is never placed there.
- [ ] A node-api test covers a workload with `rootfs = [Served]`.

## References

- `crates/runtime/node-api/src/start.rs` (`workload_start`)
- `crates/runtime/node-api/src/facts/inventory.rs` (`root_realization`)
- `crates/control-plane/api/src/config.rs` (`d_rootfs`), `crates/control-plane/placement/src/engine.rs`
- Commit `bf7ee00`
- `docs/contracts/placement.md`, `docs/node/remote-process.md`
