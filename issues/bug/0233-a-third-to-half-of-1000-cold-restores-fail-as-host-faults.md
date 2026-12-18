---
id: 233
title: "At sandbox-lab's cold shape, 1,000 restores at once, a third to half fail as host faults on both VMMs, and the node logs no reason"
type: bug
labels: [type/bug, area/control-plane, area/node, priority/p2, needs/x86-kvm]
status: closed
opened: 2026-12-11
milestone: M7
closed: 2026-12-17
resolution: fixed in 3d02b73 (placement counts a busy refusal as want of room, the node logs each refusal's code, the acceptance sizes the node's queue to its burst) and in 58b10ba (the node example states what a burst needs of the queue); the lab check, all 1,000 restores of `r2.cold-restores` placed on both backends, is carried by issue 0235
---

## Summary

The `r2.cold-restores` scenario on the lab host, tree E (`50f1417e` with the fixes of issues 0221 to 0228 and 0231), at
sandbox-lab's cold shape: 1,000 restores sent at once, two bursts over the same checkpoints (cold, then warm). Every turn failed,
and every failure was the cell's `503 capacity_unavailable`, "the nodes tried failed the create": a third to half of the restores
failed as host faults on both VMMs, and the node logged no reason.

## Environment

The x86_64 KVM acceptance host (240 CPUs), tree E; Firecracker and Cloud Hypervisor; one consumer node with
`node.placement.worker_queue_capacity = 256` and 240 placement workers (one for each CPU).

## Steps to reproduce

```sh
acceptance --exact r2.cold-restores --test-threads 1 --nocapture
```

with sandbox-lab's cold shape (1,000 restores at once, two bursts) and the node file's queue at 256.

## Expected behavior

Every restore of the burst is placed and answered. One the node cannot take for want of a placement place is refused as busy
and placed elsewhere or ends with no capacity, never as a host fault (`docs/control-plane/scheduling.md`, "Refusal memory":
`node_busy` and `node_fault` only weigh in the node's score). The node logs each refusal with its code.

## Actual behavior

Every turn failed; a third to half of the restores ended `503 capacity_unavailable`, "the nodes tried failed the create", counted
as host faults, with no reason in the node's log.

## Logs and evidence

| Quantity | Value |
|---|---:|
| Restores sent at once | 1,000 |
| Placement workers (one for each CPU) | 240 |
| `worker_queue_capacity` | 256 |
| Creates the node holds at once (`docs/contracts/placement.md`: workers plus queue) | 496 |
| Restores refused busy when all 1,000 arrive before any is done | 504 |
| Restores that failed in a turn | a third to half |

Every failed restore answered the cell's `503 capacity_unavailable` with "the nodes tried failed the create". The node logged
nothing for the refused creates.

## Analysis

The located cause had three parts:

1. **The node's queue held half the burst.** The frames queue holds one place for each create the node can have in flight,
   `node.placement_workers` plus `node.placement.worker_queue_capacity`; a create past them is refused `node_busy`. 240 + 256 = 496
   of 1,000. Fewer failed in a turn whose first restores ended before its last arrived.
2. **Placement counted a busy refusal as a host fault.** `Engine::remember` (`crates/control-plane/placement/src/engine.rs`)
   counted `NodeFault` and `NodeBusy` alike in `fault_refusals`, so a create every node refused as busy ended as if every node
   had failed it.
3. **The node logged no refusal.** `crates/runtime/node-api/src/placement.rs` answered the refusal and logged nothing but a
   refused live offer.

Main (`3d02b73`) fixes each: `Engine::remember` counts only `NodeFault` as a fault (a busy refusal still weighs in the node's
fault score); `log_refusal` logs every refusal with its code, detail and subject, busy at debug and the others at info; and the
acceptance's `own_node_lines` (`crates/tools/bench/tests/acceptance/real.rs`) writes `worker_queue_capacity` as the burst's
restores, at least 256, beside the stocks the burst needs. The node example (`deploy/agentrund.example.toml`) put
`# Hold a whole burst` on `worker_queue_capacity = 256`; since 58b10ba it says that a burst of N restores on one node needs a
queue of at least N less the placement workers, 496 of 1,000 at 256 on a 240-CPU host.

Main's lab run of 2026-12-17 passed `r2.cold-restores` on Firecracker. Its Cloud Hypervisor failure has other causes: a restore
that kept the builder's pmem path (4,000 `PmemFileOpen` `EACCES` lines; fixed in 2c902d0, which points each pmem device at this
node's file) and a harness that inferred which node was the producer instead of naming it when it made the checkpoint. The
cell client of main's scenario retried each refusal for up to 40 s, which hid 503s; since ce4c068 the scenario's bursts send
each restore once (issue 0235).

## Proposed next steps

None in the code. The lab run of `r2.cold-restores` at sandbox-lab's cold shape on both backends is carried by issue 0235.

## Acceptance criteria

- [x] A create every node refused as busy ends with no capacity, not as host faults.
- [x] The node logs every refusal with its code.
- [x] The acceptance sizes the node's queue to its burst, and the example says what a burst needs.
- [ ] `r2.cold-restores` at sandbox-lab's cold shape places all 1,000 restores on both backends, each sent once.

## References

- Design: `docs/contracts/placement.md` (the frames queue), `docs/node/admission-and-capacity.md` (the placement settings),
  `docs/control-plane/scheduling.md` ("Refusal memory").
- Code: `crates/control-plane/placement/src/engine.rs` (`Engine::remember`), `crates/runtime/node-api/src/placement.rs`
  (`log_refusal`), `crates/tools/bench/tests/acceptance/real.rs` (`own_node_lines`), `deploy/agentrund.example.toml`
  (`[node.placement]`).
- Scenarios: `r2.cold-restores` (`crates/tools/bench/tests/acceptance/cold.rs`).
- Related: issues 0235, 0236.
- Found during the cold-restore work on feat/align, where it was issue 0198; restored on 2026-12-17 under its new number.
