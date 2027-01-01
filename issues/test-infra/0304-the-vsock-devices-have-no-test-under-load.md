---
id: 304
title: "The vsock devices of both VMMs have no test with the loads that guests put on them"
type: test-infra
labels: [type/test-infra, area/vmm, area/harness, needs/x86-kvm, priority/p2]
status: open
opened: 2027-01-01
milestone: none
---

## Summary

Every agent stream and every port stream goes through the VMM's vsock device. AgentRun carries changes to both devices.

## Motivation

Unit tests call the device's parts, and scenarios use it lightly. An interrupt too many for each connection, a stream that starves the others or a descriptor kept too long shows in neither.

## Current behavior

- The unit tests of both devices run in the patched trees.
- `further.24-streams-over-checkpoints` has two streams of one guest over two snapshots and a fork.
- Nothing opens a thousand connections, fills a guest's buffers, closes in every order, or counts interrupts.

## Proposed solution

A small static program as the first process of an initramfs that serves vsock ports, and a driver on the host that plays a list of loads against a VMM started by hand: no node and no template. It runs for each VMM after each change of its patches or of the guest kernel.

## Alternatives considered

Drive the loads through a node: its other parts hide what the device does.

## Acceptance criteria

- [ ] The list runs on both VMMs and states for each load the bytes, the time, the interrupts and the descriptors.
- [ ] The change that takes back the turn end of Firecracker's device fails it.

## References

- `docs/vmm/firecracker.md`, section "Vsock descriptors in the VMM's event loop"
- Related: issue 0299
