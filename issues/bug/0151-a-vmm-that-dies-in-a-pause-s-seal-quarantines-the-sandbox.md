---
id: 151
title: "A VMM that dies in a pause's disk seal quarantines the sandbox: the node never seals the writer again"
type: bug
labels: [type/bug, area/vmm, area/node, priority/p1]
status: closed
opened: 2026-12-11
milestone: M8
closed: 2026-12-11
resolution: "fixed in 1947976"
---

## Summary

When the VMM dies while the copy-on-write engine seals a disk's writer during a pause, the design has the node seal the writer again itself and complete the pause. Instead, the pause answers `operation_outcome_ambiguous` and the sandbox stays `quarantined`. This blocks V05 (d) in `v05.partial-writes`.

## Environment

Branch `feat/kvm`. Seen on the x86_64 KVM acceptance host with the Firecracker and Cloud Hypervisor kits.

## Steps to reproduce

On a real backend (the x86_64 KVM acceptance host, kit environment `kit-fc.sh` or `kit-ch.sh`):

```sh
acceptance --exact v05.partial-writes --test-threads 1 --nocapture
```

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

A VMM that dies in a pause's disk seal quarantines the sandbox: the node never seals the writer again.

## Logs and evidence

The scenario reports the fault that names this issue; its message carries the values it read.

## Analysis

Observed in a run. Resolved: fixed in 1947976.

## Proposed next steps

None: fixed in 1947976.

## Acceptance criteria

- [x] Fixed in 1947976.

## References

- Found during the real-backend scenario bodies.
- Scenarios: `v05.partial-writes` (`crates/tools/bench/tests/acceptance/`).
- Fix: `1947976`.
