---
id: 183
title: "A take whose caller leaves after the take's commit is never killed on a real backend: the taken sandbox stays running past 70 s"
type: bug
labels: [type/bug, area/control-plane, priority/p2, needs/x86-kvm]
status: open
opened: 2026-12-11
milestone: M8
---

## Summary

`v03.take-disconnect` (d) now gets past the `after_restore` hook that issue 0127 fixed, and fails at its next check on both real backends: the API server does not kill the sandbox that a gone caller's take took. After 70 s the taken sandbox's record still reads `running`. The simulated backend passes the same step.

## Checking each step

## Environment

Branch `feat/kvm`. Seen on the x86_64 KVM acceptance host with the Firecracker and Cloud Hypervisor kits.

## Steps to reproduce

On a real backend (the x86_64 KVM acceptance host, kit environment `kit-fc.sh` or `kit-ch.sh`):

```sh
acceptance --exact v03.take-disconnect --test-threads 1 --nocapture
```

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

A take whose caller leaves after the take's commit is never killed on a real backend: the taken sandbox stays running past 70 s.

## Logs and evidence

The scenario reports the fault that names this issue; its message carries the values it read.

## Analysis

Observed in a run. Not yet fixed.

## Proposed next steps

- Build or fix what the summary names, in the crate it points to.
- Remove the fault string that names this issue from the scenario once it holds.

## Acceptance criteria

- [ ] `v03.take-disconnect` runs on a real backend without a fault naming issue 0183.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the cell, mounts and remote-process work.
- Scenarios: `v03.take-disconnect` (`crates/tools/bench/tests/acceptance/`).
- Related: issue 0127.
