---
id: 90
title: "Firecracker's harvest waits the snapshot bound (at least 120 s), not the 2 s control bound: a stalled VMM holds a round instead of failing it"
type: bug
labels: [type/bug, area/harness, area/vmm, area/guest, priority/p2]
status: closed
opened: 2026-12-11
milestone: M8
closed: 2026-12-11
resolution: "fixed in 4355fe3"
---

## Summary

The Firecracker driver bounds `PUT /dirty-pages/harvest` by the snapshot bound: the larger of 120 s and the guest's memory at 64 MiB/s. The design bounds the harvest by the 2 s control request, and only the settle that follows waits up to 120 s: - V09 in `docs/implementation/acceptance.md`; - KP-RD1 in `docs/implementation/fault-injection.md`; - Rounds in `docs/node/memory/capture.md`. So a VMM that stalls in a harvest holds the round, and the handoff's budget with it, for two minutes instead of failing the round. `v09.late-harvest` as specified (a 3 s `SIGSTOP`) cannot reach the timeout path at all.

## Environment

Branch `feat/kvm`. Seen on the x86_64 KVM acceptance host with the Firecracker and Cloud Hypervisor kits.

## Steps to reproduce

On a real backend (the x86_64 KVM acceptance host, kit environment `kit-fc.sh` or `kit-ch.sh`):

```sh
acceptance --exact v09.late-harvest --test-threads 1 --nocapture
```

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

Firecracker's harvest waits the snapshot bound (at least 120 s), not the 2 s control bound: a stalled VMM holds a round instead of failing it.

## Logs and evidence

The scenario reports the fault that names this issue; its message carries the values it read.

## Analysis

Observed in a run. Resolved: fixed in 4355fe3.

## Proposed next steps

None: fixed in 4355fe3.

## Acceptance criteria

- [x] Fixed in 4355fe3.

## References

- Found during the node disk, capture and memory work.
- Scenarios: `v09.late-harvest` (`crates/tools/bench/tests/acceptance/`).
- Fix: `4355fe3`.
