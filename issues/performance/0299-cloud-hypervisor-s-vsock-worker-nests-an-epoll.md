---
id: 299
title: "Cloud Hypervisor's vsock worker nests an epoll, so each dial of a guest takes a lock of the whole host"
type: performance
labels: [type/performance, area/vmm, priority/p3]
status: open
opened: 2027-01-01
milestone: none
---

## Summary

Linux takes one mutex of the host when a descriptor is added to an epoll instance that another epoll instance watches. The vsock device of Cloud Hypervisor adds one for each stream it accepts and one for each connection.

## Motivation

A burst of dials on a node with many Cloud Hypervisor guests queues on that mutex.

## Current behavior

- The muxer owns an epoll instance (`upstream/cloud-hypervisor/virtio-devices/src/vsock/unix/muxer.rs`, `epoll_file`), and the worker watches it.
- Firecracker's device had the same and owns none any more.
- What it costs on Cloud Hypervisor is not measured.

## Proposed solution

First count the adds and the waits for the mutex in a burst of dials on many guests. Where they matter: have the worker's own loop watch the descriptors, as Firecracker's does.

## Alternatives considered

Leave it: Cloud Hypervisor's device has a thread of its own for each guest, so a wait holds up that guest's streams only.

## Acceptance criteria

- [ ] The time that dials wait for the mutex is measured with at least one guest for each CPU.
- [ ] If changed: no `epoll_ctl` add into a watched instance is left on the path of a dial, and the device's tests pass.

## References

- `docs/vmm/firecracker.md`, section "Vsock descriptors in the VMM's event loop"
