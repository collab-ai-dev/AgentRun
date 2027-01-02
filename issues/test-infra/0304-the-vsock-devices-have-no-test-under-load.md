---
id: 304
title: "The vsock devices of both VMMs have no test with the loads that guests put on them"
type: test-infra
labels: [type/test-infra, area/vmm, area/harness, needs/x86-kvm, priority/p2]
status: closed
opened: 2027-01-01
closed: 2027-01-02
milestone: none
resolution: "a program plays the loads on both VMMs' devices, and a device that keeps the descriptors of ended streams fails it"
---

## Summary

Every agent stream and every port stream goes through the VMM's vsock device. AgentRun carries changes to both devices.

## Motivation

Unit tests call the device's parts, and scenarios use it lightly. An interrupt too many for each connection, a stream that starves the others or a descriptor kept too long shows in neither.

## Current behavior

- The unit tests of both devices run in the patched trees.
- `further.24-streams-over-checkpoints` has two streams of one guest over two snapshots and a fork.
- `agentrun-bench-vsock-device` boots a guest of one program on a VMM and plays the loads on its device. It ran on both VMMs on a KVM host; the KVM drill and the drill of the Cloud Hypervisor driver run it.

What the loads can see was tried on Firecracker with a part of its change taken away (2027-01-02):

| Taken away | What the loads say |
|---|---|
| The descriptors of an ended stream are closed | They fail at the guest's start: the first stream that the guest refuses never ends for the host |
| The end of a turn, at which the device sends one interrupt for all that the turn did | Nothing. A burst of 256 streams counts 2 to 5 interrupts toward the guest without it and 3 with it: the guest's driver asks for none while it works |

## Proposed solution

A small static program as the first process of an initramfs that serves vsock ports, and a driver on the host that plays a list of loads against a VMM started by hand: no node and no template. It runs for each VMM after each change of its patches or of the guest kernel.

## Alternatives considered

Drive the loads through a node: its other parts hide what the device does.

## Acceptance criteria

- [x] The list runs on both VMMs and states for each load the bytes, the time, the interrupts and the descriptors.
- [x] A Firecracker whose device keeps the descriptors of ended streams fails it. The end of a turn shows in none of the loads.

## References

- `docs/vmm/firecracker.md`, section "Vsock descriptors in the VMM's event loop"
- Related: issue 0299
