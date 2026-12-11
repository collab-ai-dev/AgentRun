---
id: 150
title: "v05's partial writes (a) to (c) and (f) are not run on a real backend, nor (d) on Cloud Hypervisor: no raw guest drive, no breakpoints between the engine's writes, a stripped VMM binary"
type: test-infra
labels: [type/test-infra, area/harness, area/vmm, area/guest, priority/p3, needs/x86-kvm]
status: open
opened: 2026-12-11
milestone: none
---

## Summary

`v05.partial-writes` runs on a real backend for two of its inputs: (e) a guest's write that meets a full filesystem under the delta root, on both backends, and (d) a VMM ended in the copy-on-write engine's seal at a pause, on Firecracker only. Inputs (a) to (c) and (f), and (d) on Cloud Hypervisor, are reported as not run, so the scenario fails until they are.

## What is not validated

v05's partial writes (a) to (c) and (f) are not run on a real backend, nor (d) on Cloud Hypervisor: no raw guest drive, no breakpoints between the engine's writes, a stripped VMM binary.

## Current environment and why it falls short

The development Mac runs only the simulated backend; the real-backend runs need the x86_64 KVM acceptance host, one scenario at a time under the acceptance lock.

## Required environment

The x86_64 KVM acceptance host with the kit environment (`kit-fc.sh` or `kit-ch.sh`), and the host tools the scenario names.

## Evidence

The scenario reports the gap as a fault naming this issue.

## Proposed next steps

- Build or fix what the summary names, in the crate it points to.
- Remove the fault string that names this issue from the scenario once it holds.

## Acceptance criteria

- [ ] `v05.partial-writes` runs on a real backend without a fault naming issue 0150.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the acceptance harness work (scenario runner, kill points, levels, isolation).
- Scenarios: `v05.partial-writes` (`crates/tools/bench/tests/acceptance/`).
