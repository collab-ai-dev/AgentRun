---
id: 140
title: "Under a Cloud Hypervisor burst the node's runtime polls a VMM's exit late: 0.8 ms at p50, 7 to 8 ms at p90 and up to 84 ms from the pidfd's readiness to the reap"
type: performance
labels: [type/performance, area/vmm, area/node, priority/p2]
status: open
opened: 2026-12-11
milestone: M8
---

## Summary

A kill waits for the VMM's exit, which the exit watch fires once it has reaped the process. In a Cloud Hypervisor burst of 256 at 32, the watch runs late: its task reaches the reap 0.8 to 0.9 ms after the pidfd turns readable at p50, 7.3 to 7.9 ms at p90, and up to 66 to 84 ms. The reap itself takes microseconds. The burst's `kill_vmm` is 21 to 26 ms mean.

## Environment

The x86_64 KVM acceptance host, branch `feat/kvm`, release build.

## Workload and method

The levels measure (`r1.measure.levels`) and the burst scenarios, with the node's phase metrics.

## Measurements

As the summary quotes them.

## Target

The budget the design sets for the path, or the native baseline the summary compares against.

## Analysis

The summary names where the time goes. Since 362eda37 the watch is no task of the runtime: one thread of each backend waits for the exits of all its VMMs, so a busy runtime no longer delays it. Whether the delay is gone under the burst was not measured, so the issue stays open.

## Proposed next steps

- Build or fix what the summary names, in the crate it points to.
- Remove the fault string that names this issue from the scenario once it holds.

## Acceptance criteria

- [ ] The behaviour the summary describes holds, with a unit or acceptance test that fails without the fix.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the burst work on VMM lifecycle off the restore path.
