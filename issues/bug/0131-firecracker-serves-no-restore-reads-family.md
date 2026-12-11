---
id: 131
title: "Firecracker serves no vmm_restore_reads_total, and the driver interface's collect_metrics has no caller"
type: bug
labels: [type/bug, area/vmm, area/node, priority/p3]
status: open
opened: 2026-12-11
milestone: M8
---

## Summary

After issue 0125, the node's `/metrics` serves the process pool's families and the backends' existing driver families. Cloud Hypervisor's `vmm_restore_reads_total` is among them, but Firecracker has no such family, although the metrics page lists it as a VMM backend family. The driver interface's `collect_metrics` still has no caller.

## Environment

Branch `feat/kvm`. Found by code reading; the platform does not matter.

## Steps to reproduce

None recorded: the gap was found by reading the code against the design; no run reproduces it alone.

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

Firecracker serves no vmm_restore_reads_total, and the driver interface's collect_metrics has no caller.

## Logs and evidence

None: the evidence is the code path the summary names.

## Analysis

Inferred from code reading; marked as a hypothesis until a run confirms it. Not yet fixed.

## Proposed next steps

- Build or fix what the summary names, in the crate it points to.
- Remove the fault string that names this issue from the scenario once it holds.

## Acceptance criteria

- [ ] The behaviour the summary describes holds, with a unit or acceptance test that fails without the fix.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the latency and density work on restores and pools.
- Related: issue 0125.
