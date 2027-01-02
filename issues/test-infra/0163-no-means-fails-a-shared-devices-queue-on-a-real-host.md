---
id: 163
title: "named.shared-device-failure has no means on a real host to fail a shared memory device's queue under its members"
type: test-infra
labels: [type/test-infra, area/harness, area/remote, area/publication, priority/p3, needs/x86-kvm]
status: closed
opened: 2026-12-11
closed: 2027-01-02
milestone: none
resolution: "a scenario stops the shared device from outside, as any program that may open the driver's control device can, on both VMMs"
---

## Summary

`named.shared-device-failure` (V20, fault RS4) needs a shared memory device whose queue ring fails while two members hold it, and a third restore of the same checkpoint. The design injects it with a test double of the queue ring (`docs/implementation/fault-injection.md`, RS4), which a crate test can stand in for but a running remote process on a real host cannot. The scenario stays unbuilt on real backends.

The means was found since: whoever may open the driver's control device can stop any device of the host, and the driver then ends the queues of its server, which asked for nothing. The scenario does that to the memory device that its guests share, while they write and read.

## What is not validated

named.shared-device-failure had no means on a real host to fail a shared memory device's queue under its members.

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

- [x] `named.shared-device-failure` runs on a real backend without a fault naming issue 0163: it passes on Firecracker and on Cloud Hypervisor (2027-01-02).
- [x] The lints and the checks of `python3 scripts/verify.py` that build nothing are green; the scenario changes no crate that ships.

## References

- Found during the cell, mounts and remote-process work.
- Scenarios: `named.shared-device-failure` (`crates/tools/bench/tests/acceptance/`).
