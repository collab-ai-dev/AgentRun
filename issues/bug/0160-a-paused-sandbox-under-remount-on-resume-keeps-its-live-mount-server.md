---
id: 160
title: "A sandbox paused under remount_on_resume keeps its live mount's server running"
type: bug
labels: [type/bug, area/vmm, area/publication, priority/p2]
status: closed
opened: 2026-12-11
milestone: M8
closed: 2026-12-11
resolution: "fixed in e842cb7 (a pause releases its live mounts' servers after its capture and before its seal, whatever the capture policy)"
---

## Summary

`further.10-live-mounts` fails on Firecracker with "1 servers run for the paused sandbox". The pause of a sandbox whose live mount is captured under `remount_on_resume` answers `paused` while the mount's NFS server still runs: nothing releases it. Under `detach_on_pause` the servers are released before the capture and the same check passes.

## Environment

Branch `feat/kvm`. Seen on the x86_64 KVM acceptance host with the Firecracker and Cloud Hypervisor kits.

## Steps to reproduce

On a real backend (the x86_64 KVM acceptance host, kit environment `kit-fc.sh` or `kit-ch.sh`):

```sh
acceptance --exact further.10-live-mounts --test-threads 1 --nocapture
```

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

A sandbox paused under remount_on_resume keeps its live mount's server running.

## Logs and evidence

The scenario reports the fault that names this issue; its message carries the values it read.

## Analysis

Observed in a run. Resolved: fixed in e842cb7 (a pause releases its live mounts' servers after its capture and before its seal, whatever the capture policy).

## Proposed next steps

None: fixed in e842cb7 (a pause releases its live mounts' servers after its capture and before its seal, whatever the capture policy).

## Acceptance criteria

- [x] Fixed in e842cb7 (a pause releases its live mounts' servers after its capture and before its seal, whatever the capture policy).

## References

- Found during the cell, mounts and remote-process work.
- Scenarios: `further.10-live-mounts` (`crates/tools/bench/tests/acceptance/`).
- Fix: `e842cb7`.
