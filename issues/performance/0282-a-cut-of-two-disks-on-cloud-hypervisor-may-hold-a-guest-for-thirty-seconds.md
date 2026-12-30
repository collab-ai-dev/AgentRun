---
id: 282
title: "A cut of two disks on Cloud Hypervisor may hold a guest still for 30 s where one of its disk requests hangs"
type: performance
labels: [type/performance, area/vmm, priority/p3, needs/x86-kvm]
status: open
opened: 2026-12-30
closed: null
milestone: none
resolution: null
---

## Summary

A disk version of a sandbox that keeps versions of its root and its data disk cuts two disks. On Cloud Hypervisor the driver makes the two cuts between one `vm.pause` and one `vm.resume`. The pause waits for the requests of every device, for at most 30 s. Where a request hangs in the host's disk, the guest stands still for that time and the take is refused then. The cut of one disk is bounded by 150 ms, and Firecracker's cut of two is too.

## Environment

Read from the code; not measured. No run has seen it: it needs a host whose disk holds a request for seconds.

## Workload and method

A sandbox created with `disk_versions.root` and a `data_disk` on the Cloud Hypervisor backend; a take with `root` while a request of one of its disks hangs.

## Measurements

| Case | Measured | Baseline or budget | Ratio |
|---|---|---|---|
| The stop of a guest around two cuts, all requests answered | not measured | 150 ms for the drain | — |
| The same with a request that hangs | at most 30 s, by the code | 150 ms for the drain | 200 |

## Target

The stop around two cuts is bounded by `local_cow.settle_wait_ms`, as the cut of one disk is.

## Analysis

The bound of a cut is the field `settle_ms` of `vm.local-cow-update`, which a patch of this repository added. `vm.pause` is upstream's request and has no body. It pauses the vCPUs first and then each device, and a block device waits for its active requests.

## Proposed next steps

1. Give `vm.pause` an optional bound for the block devices, in a patch of its own; a pause past it resumes what it paused and answers an error.
2. Send the bound from the driver around a cut of two disks only. A capture keeps the 30 s: its caller waits longer, and a refused capture costs more.

## Acceptance criteria

- [ ] A patch test holds a request of a block device, asks for a bounded pause, and finds the guest running again after the bound.
- [ ] The driver's test of a cut of two disks reads the bound in the request.

## References

- `crates/vmm/cloud-hypervisor/src/cut.rs`.
- `docs/node/disks/versions.md`, "The cut of a running disk"; `docs/vmm/cloud-hypervisor.md`.
