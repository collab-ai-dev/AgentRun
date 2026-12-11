---
id: 152
title: "The guest's memory guard lowers a rescued limit only at its next memory event: a workload that lets go keeps the raised limit"
type: bug
labels: [type/bug, area/vmm, area/guest, priority/p3]
status: in-progress
opened: 2026-12-11
milestone: M8
---

## Summary

The Linux agent's memory guard waits on the workload cgroup's `memory.events` with no timeout, unless a churn count is running. A rescue raises the workload's limit. When the workload then lets go of that memory, no event fires, so the guard never looks again and never lowers the limit. The raised limit stays until some later event, which may never come. `further.03-guest-health` saw this on Cloud Hypervisor. On Firecracker the same check passed, presumably because an event happened to fire.

## Environment

Branch `feat/kvm`. Seen on the x86_64 KVM acceptance host with the Firecracker and Cloud Hypervisor kits.

## Steps to reproduce

On a real backend (the x86_64 KVM acceptance host, kit environment `kit-fc.sh` or `kit-ch.sh`):

```sh
acceptance --exact further.03-guest-health --test-threads 1 --nocapture
```

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

The guest's memory guard lowers a rescued limit only at its next memory event: a workload that lets go keeps the raised limit.

## Logs and evidence

The scenario reports the fault that names this issue; its message carries the values it read.

## Analysis

Observed in a run. Not yet fixed.

## Proposed next steps

- Build or fix what the summary names, in the crate it points to.
- Remove the fault string that names this issue from the scenario once it holds.

## Acceptance criteria

- [ ] `further.03-guest-health` runs on a real backend without a fault naming issue 0152.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the node disk, capture and memory work.
- Scenarios: `further.03-guest-health` (`crates/tools/bench/tests/acceptance/`).
