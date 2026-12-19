---
id: 225
title: "Every create made its cgroup leaf on its own path: no leaf was kept ready, and Cloud Hypervisor removed its leaves inline"
type: performance
labels: [type/performance, area/vmm, priority/p1, needs/x86-kvm]
status: closed
opened: 2026-12-11
milestone: M5
closed: 2026-12-17
resolution: fixed in 3d02b73 (both backends run a leaf keeper that keeps `pool.process.ready_leaves` and removes retired leaves off the teardown's path) and in 8902700 (the keeper removes a half-made leaf, counts a missing leaf as removed, counts a removal that gives up, and warns of failed makes only as they double)
---

## Summary

`docs/vmm/jail.md` ("Cgroups", items 2 and 3) has a leaf pool keep `pool.process.ready_leaves` (1,024) empty leaves for
inline spawns, while a pooled spawn makes its own. In each pass the pool thread removes at most one retired leaf and then
makes at most one leaf, so a burst of teardowns never holds back the leaves a create waits for. The code did not do that.
Firecracker's host built its `LeafPool` with a target of 0, so no leaf was kept ready and every create made its cgroup leaf
on its own path. Cloud Hypervisor's driver called `leaf.remove()` inline, on its teardown's path.

## Environment

The x86_64 KVM acceptance host (240 CPUs), feat/align on `50f1417e`; Firecracker and Cloud Hypervisor, jailed processes.

## Workload and method

Bursts of creates and teardowns on both backends, read off the jail's spawn timing and the leaf keeper's counts (ready,
retired, abandoned).

## Measurements

The design's evidence (sandbox-lab, `docs/provenance.md`):

| Case | Measured |
|---|---|
| Making a leaf on a create's path (M-51) | 428 to 446 µs at the median; a ready leaf costs the create none |
| Writing `cpu.weight` (M-51) | 43 to 45 µs at the median, 171 µs at p99 on 240 CPUs; written off the create's path |

| Ready leaves (M-45: 4,096 restores 32 at a time, Firecracker) | Restores a second | Create p99 | Restores that waited more than 20 ms |
|---:|---:|---:|---:|
| 4 | 756 | 84.7 ms | 1,464 |
| 1,024 (the design's) | 840 | 84.9 ms | 654 |
| 2,048 | 860 | 63.2 ms | 191 |

With a target of 0 every create paid M-51's make, and the burst ran below M-45's four-leaf row.

## Target

A create takes a ready leaf; teardown removes leaves off every create's path, at most one removal before each make.

## Analysis

The located causes were the target of 0 (`LeafPool::new(0)` in `crates/vmm/firecracker/src/host.rs`) and the inline removal in
Cloud Hypervisor's driver. Main runs a `LeafKeeper` (`crates/vmm/driver/src/jail/cgroup.rs`) on a thread of its own on each
backend (`fc-leaves`, `ch-leaves`), kept at `pool.process.ready_leaves`, and both drivers retire leaves to it.

The keeper had faults that emptied the stock on a host that refuses a leaf's weight, each fixed in 8902700:

- `CgroupLeaf::make` makes the directory, writes `cpu.weight`, then adds a resizable leaf's vCPU child. A later step's failure
  left the directory behind, and nothing removed it while the process lived. On a host where `cpu.weight` cannot be written
  under `vms/` that leaked about 720 leaves an hour (0.2 to 0.9 MiB of per-CPU kernel memory each, about 0.6 GiB an hour on
  240 CPUs), and the stock stayed empty. A half-made leaf is now removed.
- A leaf already gone was retried 50 times at 200 ms and then kept in a list that only grew. A missing leaf now counts as
  removed, and a removal that gives up is counted (`abandoned`) and warned once, not kept.
- A failed make warned on every pass, every 5 s at most for as long as the host refused (a failed make holds the next back
  10 ms, doubling to 5 s). It now warns at 1, 2, 4, 8 ... failures in a row, and says when makes succeed again; creates make
  their own leaves meanwhile.

## Proposed next steps

None in the code.

## Acceptance criteria

- [x] Both backends keep ready leaves and remove retired ones on the keeper's thread.
- [x] A host that refuses the leaf's weight leaks no leaf (`a_half_made_leaf_is_removed`).
- [x] A missing leaf counts as removed, and a removal that gives up is counted
      (`a_removal_of_a_leaf_already_gone_counts_it_removed`, `a_removal_that_gives_up_is_counted`).
- [x] Creates make their own leaves while the keeper's makes fail (`a_keeper_whose_makes_fail_leaves_the_creates_to_make_their_own`).

## References

- Design: `docs/vmm/jail.md` ("Cgroups", items 2 and 3), `docs/provenance.md` (M-45, M-51).
- Code: `crates/vmm/driver/src/jail/cgroup.rs` (`LeafPool`, `LeafKeeper`, `CgroupLeaf::make`), `crates/vmm/firecracker/src/host.rs`,
  `crates/vmm/cloud-hypervisor/src/driver.rs`.
- Related: issue 0224.
- Found during the burst work on feat/align, where it was issue 0190; restored on 2026-12-17 under its new number.
