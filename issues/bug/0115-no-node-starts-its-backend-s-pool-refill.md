---
id: 115
title: "No node starts its backend's pool refill: CPU shares are never written, and the read advice and pool stock depend on the same thread"
type: bug
labels: [type/bug, area/vmm, area/node, priority/p1]
status: closed
opened: 2026-12-11
milestone: M8
closed: 2027-01-01
resolution: "fixed: the start of a node starts its driver's refill between the inventory and the settling, and further.02-service-classes read the CPU shares of both classes on Firecracker and on Cloud Hypervisor"
---

## Summary

Nothing in the node calls `Driver::start_pool_refill`, so the driver's background work never runs on Firecracker or Cloud Hypervisor. Observed: no VMM leaf ever gets its class's CPU share (`cpu.weight` stays at the start weight 1000; a best-effort leaf never gets `cpu.idle`). Inferred: the same thread also sends Firecracker's "read normally" advice after a restore burst and refills the VMM process pool, so neither happens either.

## Environment

Branch `feat/kvm`. Found by code reading; the platform does not matter.

## Steps to reproduce

None recorded: the gap was found by reading the code against the design; no run reproduces it alone.

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

No node starts its backend's pool refill: CPU shares are never written, and the read advice and pool stock depend on the same thread.

## Logs and evidence

None: the evidence is the code path the summary names.

## Analysis

The refill is started in `NodeMounts::start` (`crates/runtime/daemon/src/mounts.rs`), after the inventory took back the stock of the process before and before the settling. `further.02-service-classes` waits for `cpu.idle` 1 on a best-effort leaf and for `cpu.weight` 100 for each vCPU on any other; it passed on both VMMs on a KVM host on 2027-01-01.

## Proposed next steps

- Build or fix what the summary names, in the crate it points to.
- Remove the fault string that names this issue from the scenario once it holds.

## Acceptance criteria

- [x] The behaviour the summary describes holds, with a unit or acceptance test that fails without the fix.
- [x] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the latency and density work on restores and pools.
