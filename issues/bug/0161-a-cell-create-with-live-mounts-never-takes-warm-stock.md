---
id: 161
title: "A cell's create with live mounts never takes warm stock: the API server boots it instead"
type: bug
labels: [type/bug, area/vmm, area/control-plane, priority/p2]
status: closed
opened: 2026-12-11
milestone: M8
closed: 2026-12-11
resolution: "fixed in a0f09ad (a create whose mounts are all providers' volumes takes stock, and the take carries them)"
---

## Summary

A create through a cell that names a provider's live mount and prefers warm stock (`delivery.warm` `prefer`, the default) is booted, never served from stock: the API server's take path refuses every create with mounts, and its take request carries no mounts. `r2.warm-stock.live-mounts` fails on Firecracker: the create is served from `template`.

## Environment

Branch `feat/kvm`. Seen on the x86_64 KVM acceptance host with the Firecracker and Cloud Hypervisor kits.

## Steps to reproduce

On a real backend (the x86_64 KVM acceptance host, kit environment `kit-fc.sh` or `kit-ch.sh`):

```sh
acceptance --exact r2.warm-stock.live-mounts --test-threads 1 --nocapture
```

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

A cell's create with live mounts never takes warm stock: the API server boots it instead.

## Logs and evidence

The scenario reports the fault that names this issue; its message carries the values it read.

## Analysis

Observed in a run. Resolved: fixed in a0f09ad (a create whose mounts are all providers' volumes takes stock, and the take carries them).

## Proposed next steps

None: fixed in a0f09ad (a create whose mounts are all providers' volumes takes stock, and the take carries them).

## Acceptance criteria

- [x] Fixed in a0f09ad (a create whose mounts are all providers' volumes takes stock, and the take carries them).

## References

- Found during the cell, mounts and remote-process work.
- Scenarios: `r2.warm-stock.live-mounts` (`crates/tools/bench/tests/acceptance/`).
- Fix: `a0f09ad`.
