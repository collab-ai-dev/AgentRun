---
id: 180
title: "A Firecracker restore with a network spends 2.7 ms taking its VMM process, and the driver reports no process pool claim: its snapshot level runs 25 % behind sandbox-lab's"
type: performance
labels: [type/performance, area/vmm, area/guest, area/node, priority/p2]
status: open
opened: 2026-12-11
milestone: M8
---

## Summary

With every create naming a native network, the Firecracker snapshot level's p50 is 11.6 to 11.8 ms against sandbox-lab's 9.25 ms on the same host. The `vmm_process` phase (the node's take of a VMM process, between the network's lend and the restore's layout) costs 2.75 ms a restore on Firecracker, and the Firecracker driver reports no `agentrun_process_pool_claims_total` at all. Cloud Hypervisor, on the same node settings, claims a pooled process on every restore (33 hits of 33) and its snapshot level matches sandbox-lab's (11.0 to 11.1 ms against 11.1 ms).

## Environment

The x86_64 KVM acceptance host, branch `feat/kvm`, release build.

## Workload and method

The levels measure (`r1.measure.levels`) and the burst scenarios, with the node's phase metrics.

## Measurements

As the summary quotes them.

## Target

The budget the design sets for the path, or the native baseline the summary compares against.

## Analysis

The summary names where the time goes; the fix is not built.

## Proposed next steps

- Build or fix what the summary names, in the crate it points to.
- Remove the fault string that names this issue from the scenario once it holds.

## Acceptance criteria

- [ ] The behaviour the summary describes holds, with a unit or acceptance test that fails without the fix.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the burst work on VMM lifecycle off the restore path.
