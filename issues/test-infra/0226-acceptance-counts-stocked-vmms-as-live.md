---
id: 226
title: "Acceptance counts a stocked VMM as a live one: with a VMM stock, 30 scenarios wait for a VMM count that never reaches zero"
type: test-infra
labels: [type/test-infra, area/harness, area/vmm, priority/p1, needs/x86-kvm]
status: closed
opened: 2026-12-11
milestone: none
closed: 2026-12-17
resolution: fixed in 3d02b73 (`RealHost::live` counts only the VMMs that host a VM: not one whose run directory keeps the stock's pool marker, nor one without an owner manifest changed within the last 2 s); the lab check, the functional acceptance on both backends with a stock of 16 against a run without one, is carried by issue 0235
---

## Summary

The functional acceptance on Firecracker with a VMM stock of 16 (`AGENTRUN_ACCEPTANCE_POOL=16`, queue `1211h`, tag `-pool16`)
failed 42 scenarios against the 12 the same tree fails with no stock. The 30 more failed on the harness, not the node:
`RealHost::live` counted every cgroup leaf under `vms/` that holds a process, and a stocked VMM holds one, so `live_vmms()`
never fell below the stock's depth. "The VMM ends: not within 10000 ms" (r1.lifecycle.kill), "the killed VMM ends"
(r1.restart.k1-kill), "the drained node empties" (r3.evacuation), "(e) a late create started a VM"
(v01.managed-late-requests), and the scenarios that take "the" VMM of a sandbox from `live()` each saw the stock.

## What is not validated

The functional acceptance with a VMM stock: every scenario that counts a node's live VMMs, waits for them to end, or takes a
sandbox's VMM from them. The harness's default stock is 0 (`AGENTRUN_ACCEPTANCE_POOL`), so a run without the variable never
exercises the node's process pool beside those scenarios, though the node's own default keeps one.

## Current environment and why it falls short

The development Mac runs only the simulated backend, which keeps no VMM stock. The lab host's queues run with the harness's
default stock of 0 unless a run sets `AGENTRUN_ACCEPTANCE_POOL`.

## Required environment

The x86_64 KVM acceptance host with the kit environment and `AGENTRUN_ACCEPTANCE_POOL=16`, on both backends.

## Evidence

Queue `1211h`, Firecracker, the same tree with and without a stock:

| Run | Scenarios failed |
|---|---:|
| No stock | 12 |
| `-pool16` (a stock of 16) | 42 |

```text
r1.lifecycle.kill            the VMM ends: not within 10000 ms
r1.restart.k1-kill           the killed VMM ends
r3.evacuation                the drained node empties
v01.managed-late-requests    (e) a late create started a VM
```

The located cause: a stocked VMM's leaf holds a process, so `RealHost::live` counted it. Main's `RealHost::live`
(`crates/tools/bench/tests/acceptance/real.rs`) keeps only the VMMs for which `hosts_a_vm` holds. A stocked VMM's run
directory keeps its pool marker until a start claims it. A VMM the stock is still building has neither the marker nor an
owner manifest, and is counted only once its run directory has not changed for `BUILDING_AGE` (2 s), so a VMM a failed start
left behind is still counted. `hosts_a_vm_self_check`, which `r1.harness.self-check` runs on any backend, holds those four
cases over a run directory of its own: a fresh one without marker or manifest is not counted, the same one past
`BUILDING_AGE` is, one with the pool marker is not, and one with an owner manifest is. On main's lab run of 2026-12-17,
without a stock, the four scenarios above passed on both backends.

## Proposed next steps

- Run the functional acceptance on both backends with `AGENTRUN_ACCEPTANCE_POOL=16` and compare its failures with the run
  without a stock.

## Acceptance criteria

- [x] `RealHost::live` leaves out stocked VMMs and VMMs still being built (`hosts_a_vm_self_check`).
- [ ] With a stock of 16, the functional acceptance fails no scenario it passes without one.

## References

- Code: `crates/tools/bench/tests/acceptance/real.rs` (`RealHost::live`, `hosts_a_vm`, `BUILDING_AGE`,
  `hosts_a_vm_self_check`), `crates/tools/bench/tests/acceptance/node.rs` and `cell.rs` (`live_vmms`).
- Scenarios: `r1.lifecycle.kill`, `r1.restart.k1-kill`, `r3.evacuation`, `v01.managed-late-requests`,
  `r1.harness.self-check`.
- Found during the acceptance harness work on feat/align, where it was issue 0191; restored on 2026-12-17 under its new
  number.
