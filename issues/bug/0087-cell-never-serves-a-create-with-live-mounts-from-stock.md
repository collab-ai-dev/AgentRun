---
id: 87
title: "A cell never serves a create with live mounts from warm stock: the API server skips the take and sends no mounts"
type: bug
labels: [type/bug, area/harness, area/control-plane, area/node, priority/p2]
status: open
opened: 2026-12-11
milestone: M8
---

## Summary

A cell create that names live mounts is never served from warm stock, even when stock of its key is idle. It always boots. The cause is in the API server's take-first path (`crates/control-plane/api/src/warm.rs`): - `covering_profile` gives no profile for a create with mounts. - The take it sends hard-codes `mounts: None, live_fs: None`. The node side of a take with live mounts is built. This blocks the R2 scenario `r2.warm-stock.live-mounts` ("a take with live mounts").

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

A cell never serves a create with live mounts from warm stock: the API server skips the take and sends no mounts.

## Logs and evidence

The scenario reports the fault that names this issue; its message carries the values it read.

## Analysis

Observed in a run. Not yet fixed.

## Proposed next steps

- Build or fix what the summary names, in the crate it points to.
- Remove the fault string that names this issue from the scenario once it holds.

## Acceptance criteria

- [ ] `r2.warm-stock.live-mounts` runs on a real backend without a fault naming issue 0087.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the cell, mounts and remote-process work.
- Scenarios: `r2.warm-stock.live-mounts` (`crates/tools/bench/tests/acceptance/`).
