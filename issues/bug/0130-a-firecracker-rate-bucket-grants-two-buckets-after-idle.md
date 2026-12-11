---
id: 130
title: "A Firecracker disk rate bucket grants about two buckets after an idle spell: a restored best-effort sandbox writes 120 MiB in 4.1 s under a 20 MiB/s ceiling"
type: bug
labels: [type/bug, area/vmm, priority/p3]
status: open
opened: 2026-12-11
milestone: M8
---

## Summary

On Firecracker, a restored best-effort sandbox whose disk sat idle for about 30 s writes about 38 MiB (about two 1 s buckets) before its 20 MiB/s class ceiling holds: 120 MiB in 4.09 to 4.12 s, 4 of 4 runs, under the 4.5 s floor `further.02-service-classes` allows. Written right after the restore, the ceiling is exact (5.02 s). A boot (4.6 to 4.9 s) and a resume (4.7 to 5.0 s) are within the floor. This is the last fault keeping `further.02` red on Firecracker.

## Environment

Branch `feat/kvm`. Seen on the x86_64 KVM acceptance host with the Firecracker and Cloud Hypervisor kits.

## Steps to reproduce

On a real backend (the x86_64 KVM acceptance host, kit environment `kit-fc.sh` or `kit-ch.sh`):

```sh
acceptance --exact further.02-service-classes --test-threads 1 --nocapture
```

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

A Firecracker disk rate bucket grants about two buckets after an idle spell: a restored best-effort sandbox writes 120 MiB in 4.1 s under a 20 MiB/s ceiling.

## Logs and evidence

The scenario reports the fault that names this issue; its message carries the values it read.

## Analysis

Observed in a run. Not yet fixed.

## Proposed next steps

- Build or fix what the summary names, in the crate it points to.
- Remove the fault string that names this issue from the scenario once it holds.

## Acceptance criteria

- [ ] `further.02-service-classes` runs on a real backend without a fault naming issue 0130.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the latency and density work on restores and pools.
- Scenarios: `further.02-service-classes` (`crates/tools/bench/tests/acceptance/`).
