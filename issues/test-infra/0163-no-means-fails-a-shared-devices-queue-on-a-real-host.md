---
id: 163
title: "named.shared-device-failure has no means on a real host to fail a shared memory device's queue under its members"
type: test-infra
labels: [type/test-infra, area/harness, area/remote, area/publication, priority/p3, needs/x86-kvm]
status: open
opened: 2026-12-11
milestone: none
---

## Summary

`named.shared-device-failure` (V20, fault RS4) needs a shared memory device whose queue ring fails while two members hold it, and a third restore of the same checkpoint. The design injects it with a test double of the queue ring (`docs/implementation/fault-injection.md`, RS4), which a crate test can stand in for but a running remote process on a real host cannot. The scenario stays unbuilt on real backends.

## What is not validated

named.shared-device-failure has no means on a real host to fail a shared memory device's queue under its members.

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

- [ ] `named.shared-device-failure` runs on a real backend without a fault naming issue 0163.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the cell, mounts and remote-process work.
- Scenarios: `named.shared-device-failure` (`crates/tools/bench/tests/acceptance/`).
