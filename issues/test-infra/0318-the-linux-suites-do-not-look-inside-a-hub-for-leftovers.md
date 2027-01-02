---
id: 318
title: "The Linux suites do not look inside a hub for leftovers, and no test guards the order of a restore's memory slots and events"
type: test-infra
labels: [type/test-infra, area/node, area/vmm, priority/p3]
status: closed
opened: 2027-01-01
closed: 2027-01-02
milestone: none
resolution: "the suites and the drills look for leftovers, and the order's check fails on a VMM without the kept events"
---

## Summary

Two things that would break silently have no gate: what the suites leave in the kernel beside whole namespaces, and the order in which Firecracker's restore registers memory slots and I/O events.

## Motivation

A leak of one conntrack entry or permanent neighbour for each guest shows after days. An event registered before a memory slot makes each later slot wait for the kernel. Evidence (sandbox-lab), kernel 7.0: a restore's load took 13.5 ms with that order and 8.3 ms without.

## Current behavior

- `scripts/linux-suites.sh` compares the names of namespaces, tables, block devices, links, cgroups and mounts before and after. It compares the host's routing rules, permanent neighbours and the flows that carry an admission's mark as well, and fails on a new one; new routes are noted. The flows need `conntrack(8)` on the host. It looks into no namespace. `scripts/privileged-tests.sh` compares nothing.
- Firecracker keeps its I/O events until the last memory slot is set (`upstream/firecracker/src/vmm/src/vstate/ioevents.rs`). `a_restore_sets_every_memory_slot_before_its_first_io_event` (`crates/vmm/firecracker/tests/binary.rs`) restores a guest with two pmem devices under `strace` and fails where a memory slot or a vCPU follows the first I/O event. It reads the order of the guest's boot too, which keeps no event back, and fails where it finds nothing there: so the check sees what it looks for on every run.

## Proposed solution

At the end of a drill compare a node's hub with its book: links, neighbours and entries that belong to no slot fail it.

## Alternatives considered

- A unit test of the VMM for the order: it would check the list of kept events and not what reaches the kernel.

## Acceptance criteria

- [x] A test that leaves a permanent neighbour or a conntrack entry on the host fails the suites.
- [x] A drill fails where a node's hub holds a link, a neighbour or an entry that belongs to no slot.
- [x] The order's check passes on the present VMM and fails with the patch taken out. Both ran on a KVM host (2027-01-02), the second against a Firecracker built with its list of kept events off.

## References

- `scripts/managed-cell-acceptance.sh`: the checks at the end of a drill.
