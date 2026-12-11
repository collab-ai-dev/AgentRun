---
id: 162
title: "A restarted remote process never takes its devices back: START_USER_RECOVERY answers EBUSY because the new process opened the device first"
type: bug
labels: [type/bug, area/vmm, area/remote, area/guest, priority/p1]
status: closed
opened: 2026-12-11
milestone: M8
closed: 2026-12-11
resolution: "fixed in ad6dc5d (a recovering server opens the character device once START_USER_RECOVERY answered)"
---

## Summary

After a `SIGKILL` of the remote process, the next one fails to take back every device a running guest stands on: each recovery's `START_USER_RECOVERY` answers `EBUSY` for its whole 5 s retry, the backings end, and the keepers end every guest as `backing_lost`. The design keeps the guests: they stall until the new process reopens their backings. Found by `further.05-hydration` on Firecracker and Cloud Hypervisor.

## Environment

Branch `feat/kvm`. Seen on the x86_64 KVM acceptance host with the Firecracker and Cloud Hypervisor kits.

## Steps to reproduce

On a real backend (the x86_64 KVM acceptance host, kit environment `kit-fc.sh` or `kit-ch.sh`):

```sh
acceptance --exact further.05-hydration --test-threads 1 --nocapture
```

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

A restarted remote process never takes its devices back: START_USER_RECOVERY answers EBUSY because the new process opened the device first.

## Logs and evidence

The scenario reports the fault that names this issue; its message carries the values it read.

## Analysis

Observed in a run. Resolved: fixed in ad6dc5d (a recovering server opens the character device once START_USER_RECOVERY answered).

## Proposed next steps

None: fixed in ad6dc5d (a recovering server opens the character device once START_USER_RECOVERY answered).

## Acceptance criteria

- [x] Fixed in ad6dc5d (a recovering server opens the character device once START_USER_RECOVERY answered).

## References

- Found during the cell, mounts and remote-process work.
- Scenarios: `further.05-hydration` (`crates/tools/bench/tests/acceptance/`).
- Fix: `ad6dc5d`.
