---
id: 111
title: "A Cloud Hypervisor VMM's exit watcher runs every exit callback on a 64 KiB stack: in a burst it overflowed and aborted the control process"
type: bug
labels: [type/bug, area/vmm, area/guest, priority/p1]
status: closed
opened: 2026-12-11
milestone: M8
closed: 2026-12-11
resolution: "fixed in 74b6d7b"
---

## Summary

The Cloud Hypervisor driver gives each VMM a thread of 64 KiB (`WATCHER_STACK`) that waits on its pidfd. When the VMM exits, that thread calls `ExitSignal::fire`, which runs every callback registered for the exit synchronously on the same stack. During the `burst` level of `r1.measure.levels` (256 restores, 32 in flight, a debug `agentrund`), one watcher overflowed its stack. The whole control process aborted, and every in-flight create failed with a transport error.

## Environment

Branch `feat/kvm`. Seen on the x86_64 KVM acceptance host with the Firecracker and Cloud Hypervisor kits.

## Steps to reproduce

On a real backend (the x86_64 KVM acceptance host, kit environment `kit-fc.sh` or `kit-ch.sh`):

```sh
acceptance --exact r1.measure.levels --test-threads 1 --nocapture
```

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

A Cloud Hypervisor VMM's exit watcher runs every exit callback on a 64 KiB stack: in a burst it overflowed and aborted the control process.

## Logs and evidence

The scenario reports the fault that names this issue; its message carries the values it read.

## Analysis

Observed in a run. Resolved: fixed in 74b6d7b.

## Proposed next steps

None: fixed in 74b6d7b.

## Acceptance criteria

- [x] Fixed in 74b6d7b.

## References

- Found during the burst work on VMM lifecycle off the restore path.
- Scenarios: `r1.measure.levels` (`crates/tools/bench/tests/acceptance/`).
- Fix: `74b6d7b`.
