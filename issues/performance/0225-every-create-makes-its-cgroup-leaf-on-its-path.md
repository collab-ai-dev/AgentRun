---
id: 225
title: "Every create made its cgroup leaf on its own path: no leaf was kept ready, and Cloud Hypervisor removed its leaves inline"
type: performance
labels: [type/performance, area/vmm, priority/p2]
status: in-progress
opened: 2026-12-17
milestone: M8
---

## Summary

`docs/vmm/jail.md` ("Cgroups", items 2 and 3) has a leaf pool keep `pool.process.ready_leaves` (1,024) empty leaves for
inline spawns, while a pooled spawn makes its own. In each pass the pool thread removes at most one retired leaf and then
makes at most one leaf, so a burst of teardowns never holds back the leaves a create waits for. The code did not do that:
no leaf was kept ready, so every create made its cgroup leaf on its own path, and Cloud Hypervisor removed its leaves
inline, on its teardown's path.

## Restored from feat/align

This record was issue 0190 on feat/align (`d520c429`). The rebuild of feat/align onto main (`3d02b73`) dropped
the file, and another branch has since taken its number, so it is restored here as 0225. Only the record's opening
summary survived (cut after its first paragraph, completed here from the title); the rest is rebuilt from the main
repair's findings and main's code.

What main carries (`a8188cb6`, branch `feat/vmtest`): the leaf pool is built. `LeafPool` and `LeafKeeper`
(`crates/vmm/driver/src/jail/cgroup.rs`) keep `pool.process.ready_leaves` (1,024 by default) leaves, and both drivers
run a keeper (`crates/vmm/firecracker/src/host.rs`, `crates/vmm/cloud-hypervisor/src/driver.rs`). The main repair is
fixing the keeper on this branch: a leaf half made (its directory made, its `cpu.weight` refused) stays behind and is
never removed; a leaf already gone is retried 50 times and then kept in a list that only grows; a failed make warns on
every pass. On a host that refuses the weight under `vms/`, the stock stays empty and every create makes its own leaf
on its path again (428 to 446 µs).

## Environment

The x86_64 KVM acceptance host, feat/align.

## Workload and method

Bursts of creates and teardowns on both backends, with the jail's spawn timing.

## Measurements

A leaf made on a create's path costs 428 to 446 µs. The record's other numbers did not survive the rebuild.

## Target

A create takes a ready leaf; teardown removes leaves off every create's path.

## Analysis

As the summary says.

## Proposed next steps

- Remove a half-made leaf, count a missing leaf as removed, count (not keep) a removal that gives up, and warn only
  when the failures double, with the tests `a_stock_of_none_never_makes_a_leaf` and
  `a_keeper_whose_makes_fail_leaves_the_creates_to_make_their_own`.

## Acceptance criteria

- [ ] Under a burst, no create makes its leaf on its path while the stock holds leaves.
- [ ] A host that refuses the leaf's weight leaks no leaf.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Design: `docs/vmm/jail.md` ("Cgroups", items 2 and 3).
- Code: `crates/vmm/driver/src/jail/cgroup.rs`, `crates/vmm/firecracker/src/host.rs`,
  `crates/vmm/cloud-hypervisor/src/driver.rs`.
- Related: issue 0224.
