---
id: 130
title: "A Firecracker disk rate bucket grants about two buckets after an idle spell: a restored best-effort sandbox writes 120 MiB in 4.1 s under a 20 MiB/s ceiling"
type: bug
labels: [type/bug, area/vmm, priority/p3]
status: closed
opened: 2026-12-11
closed: 2026-12-31
milestone: M8
resolution: "fixed: a disk's bucket is full at most once after idle time, and the scenario proves the asked ceiling"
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

A bucket was filled only once it ran empty, by the whole time since the last fill. A disk that had been idle spent its full bucket and then won the idle time a second time.

## Resolution

The disk limiter of Firecracker grants one full bucket after idle time and its whole rate after that. The scenario's other half, the ceiling a create asks for, failed for a reason of its own: its write was larger than what the guest's disk had free, so it ended early and was taken for a fast one. It now writes what fits, takes a write that ends early as an error, and fails where no limiter works.

## Acceptance criteria

- [x] `further.02-service-classes` runs on a real backend without a fault naming issue 0130.
- [x] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the latency and density work on restores and pools.
- Scenarios: `further.02-service-classes` (`crates/tools/bench/tests/acceptance/`).
