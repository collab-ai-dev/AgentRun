---
id: 226
title: "Acceptance counts a stocked VMM as a live one: with a VMM stock, 30 scenarios wait for a VMM count that never reaches zero"
type: test-infra
labels: [type/test-infra, area/harness, area/vmm, priority/p2, needs/x86-kvm]
status: in-progress
opened: 2026-12-17
milestone: none
---

## Summary

The functional acceptance on Firecracker with a VMM stock of 16 (`AGENTRUN_ACCEPTANCE_POOL=16`,
queue `1211h`, tag `-pool16`) failed 42 scenarios against the 12 the same tree fails with no
stock. The 30 more fail on the harness, not the node: `RealHost::live` counted every cgroup leaf
under `vms/` that holds a process, and a stocked VMM holds one, so `live_vmms()` never fell below
the stock's depth. "The VMM ends: not within 10000 ms" (r1.lifecycle.kill), "the killed VMM ends"
(r1.restart.k1-kill), "the drained node empties" (r3.evacuation), "(e) a late create started a
VM" (v01.managed-late-requests), and the scenarios that take "the" VMM of a sandbox from `live()`
each saw the stock.

## Restored from feat/align

This record was issue 0191 on feat/align (`d520c429`). The rebuild of feat/align onto main (`3d02b73`) dropped
the file, and another branch has since taken its number, so it is restored here as 0226.

What main carries (`a8188cb6`, branch `feat/vmtest`): the fix. `RealHost::live`
(`crates/tools/bench/tests/acceptance/real.rs`) counts the leaves that hold a process less the stock's: a stocked
VMM's run directory keeps its pool marker until a start claims it, and a VMM the stock is still building has neither
the marker nor an owner manifest and is not counted until it ages past `BUILDING_AGE`. The functional acceptance with
a VMM stock has not been run on main since the rebuild.

## What is not validated

The functional acceptance with a VMM stock: every scenario that counts or takes a node's live VMMs.

## Current environment and why it falls short

The development Mac runs only the simulated backend, which keeps no VMM stock.

## Required environment

The x86_64 KVM acceptance host with the kit environment and `AGENTRUN_ACCEPTANCE_POOL=16`.

## Evidence

```text
r1.lifecycle.kill            the VMM ends: not within 10000 ms
r1.restart.k1-kill           the killed VMM ends
r3.evacuation                the drained node empties
v01.managed-late-requests    (e) a late create started a VM
```

42 failures with a stock of 16 against 12 with none, same tree (queue `1211h`).

## Proposed next steps

- Run the functional acceptance on Firecracker and Cloud Hypervisor with `AGENTRUN_ACCEPTANCE_POOL=16` and compare the
  failures with a run without a stock.

## Acceptance criteria

- [ ] With a VMM stock, the functional acceptance fails no scenario it passes without one.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Code: `crates/tools/bench/tests/acceptance/real.rs` (`RealHost::live`), `crates/tools/bench/tests/acceptance/node.rs`
  and `cell.rs` (`live_vmms`).
- Scenarios: `r1.lifecycle.kill`, `r1.restart.k1-kill`, `r3.evacuation`, `v01.managed-late-requests`.
