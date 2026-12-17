---
id: 233
title: "At sandbox-lab's cold shape, 1,000 restores at once, a third to half fail as host faults on both VMMs, and the node logs no reason"
type: bug
labels: [type/bug, area/control-plane, area/node, priority/p1, needs/x86-kvm]
status: in-progress
opened: 2026-12-17
milestone: M8
---

## Summary

The `r2.cold-restores` scenario on the lab host, tree E (`50f1417e` with issues 0221 to 0228 and
0231), at sandbox-lab's cold shape: 1,000 restores sent at once, two bursts over the same checkpoints
(cold, then warm). Every turn fails, and every failure is the cell's `503 capacity_unavailable`,
"the nodes tried failed the create": a third to half of the restores fail as host faults on both VMMs, and the node
logs no reason.

## Restored from feat/align

This record was issue 0198 on feat/align (`d520c429`). The rebuild of feat/align onto main (`3d02b73`) dropped
the file, and another branch has since taken its number, so it is restored here as 0233. Only the record's opening
summary survived; the cause and the fixes are rebuilt from the main repair's findings and main's code.

What main carries (`a8188cb6`, branch `feat/vmtest`):

- The cause: the node's placement queue. `node.placement.worker_queue_capacity` (256) plus the placement workers (240
  on the lab host) held 496 of the 1,000 restores; each one past them was refused as busy, and the cell counted a busy
  refusal as a host fault.
- Placement now counts a busy refusal as want of room: `Engine::remember`
  (`crates/control-plane/placement/src/engine.rs`) counts only `NodeFault` as a fault, so a create every node refused
  as busy ends with no capacity.
- The acceptance sizes the queue to its burst: `own_node_lines` (`crates/tools/bench/tests/acceptance/real.rs`) writes
  `worker_queue_capacity` as the burst's restores (at least 256).
- In progress on this branch: `deploy/agentrund.example.toml` still sets `worker_queue_capacity = 256` under a
  "Hold a whole burst" comment, and states other sizes below the node's defaults. The repair documents that a burst of
  N restores on one node needs a queue of at least N less the placement workers.

## Environment

The x86_64 KVM acceptance host, tree E, both VMMs.

## Steps to reproduce

```sh
acceptance --exact r2.cold-restores --test-threads 1 --nocapture
```

with sandbox-lab's cold shape (1,000 restores at once, two bursts) and the node file's queue at 256.

## Expected behavior

Every restore of the burst is placed and answered; one the node cannot take for want of a placement place is refused
as no capacity, not as a host fault.

## Actual behavior

Every turn fails; a third to half of the restores end `503 capacity_unavailable`, "the nodes tried failed the create",
classed as host faults, with no reason in the node's log.

## Logs and evidence

Every failed restore answered the cell's `503 capacity_unavailable` with the message "the nodes tried failed the create".
The record's per-turn table did not survive the rebuild.

## Analysis

256 queue places and 240 workers hold 496 restores. The rest were refused busy, and the cell read the refusals as
faults. See the main-side list above.

## Proposed next steps

- Finish the node example's sizes and its queue comment.
- Run `r2.cold-restores` at the cold shape on main on the lab host.

## Acceptance criteria

- [ ] `r2.cold-restores` at sandbox-lab's cold shape places all 1,000 restores, with no host fault.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Code: `crates/control-plane/placement/src/engine.rs` (`Engine::remember`), `crates/tools/bench/tests/acceptance/real.rs`
  (`own_node_lines`), `deploy/agentrund.example.toml` (`[node.placement]`).
- Scenarios: `r2.cold-restores` (`crates/tools/bench/tests/acceptance/`).
- Related: issues 0164, 0236.
