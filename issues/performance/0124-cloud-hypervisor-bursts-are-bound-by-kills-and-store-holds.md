---
id: 124
title: "Cloud Hypervisor bursts are bound by kills of 26 to 57 ms and store writer holds of 1.6 to 2.5 ms"
type: performance
labels: [type/performance, area/vmm, priority/p2]
status: open
opened: 2026-12-11
milestone: M8
---

## Summary

A closed-loop burst of 256 restores at 32 in flight runs about 265 creates a second on Cloud Hypervisor against sandbox-lab's 1,414, and 1,003 on Firecracker. With issue 0098's phases, a Cloud Hypervisor kill's `kill_vmm` takes 26 to 57 ms (Firecracker 4 to 7 ms). The store writer's hold in its bursts is 1.6 to 2.5 ms (Firecracker 0.08 ms), and `running_commit` averages 6 ms. Each worker deletes before its next create, so the kill bounds the rate.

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
- Related: issue 0098.
