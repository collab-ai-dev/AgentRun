---
id: 231
title: "Firecracker advises a memory that devices serve to read a page at a time in any burst: a cold guest reads its memory back 5 times slower than on Cloud Hypervisor"
type: performance
labels: [type/performance, area/vmm, area/remote, priority/p2, needs/x86-kvm]
status: closed
opened: 2026-12-17
milestone: M8
closed: 2026-12-17
resolution: fixed on feat/align; on main since 3d02b73 (random advice only in a crowded burst, normal reads after it)
---

## Summary

The `r2.cold-restores` scenario on the lab host, tree D (`50f1417e` with issues 0221 to 0228), 200
restores at once over 20 fresh checkpoints, two bursts: on Firecracker a cold guest read its memory back about 5 times
slower than on Cloud Hypervisor. The driver advised every restore's memory, which devices serve, to read a page at a
time (`random`) in any burst, so the kernel read no window around a fault.

## Restored from feat/align

This record was issue 0196 on feat/align (`d520c429`), done there. The rebuild of feat/align onto main (`3d02b73`)
dropped the file, and another branch has since taken its number, so it is restored here as 0231. Only the record's
opening line survived; the description of the fault is rebuilt from the title and main's code.

What main carries (`a8188cb6`, branch `feat/vmtest`): the fix. `crates/vmm/firecracker/src/driver.rs` advises `random`
only where `features.read_advice` is on, the restores in flight reach `burst_restores_at` and the slot of the devices
its memory maps is crowded; its background pass later tells each such VMM to read normally (`ReadAdvice::Normal`).

## Environment

The x86_64 KVM acceptance host, tree D (`50f1417e` with issues 0221 to 0228).

## Workload and method

`r2.cold-restores`: 200 restores at once over 20 fresh checkpoints, two bursts.

## Measurements

A cold guest's memory read back about 5 times slower on Firecracker than on Cloud Hypervisor. The record's table did not
survive the rebuild.

## Target

A cold guest reads its memory back as fast on Firecracker as on Cloud Hypervisor.

## Analysis

As the summary says.

## Proposed next steps

None.

## Acceptance criteria

- [x] Firecracker advises `random` only in a crowded burst and reads normally after it.
- [x] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Code: `crates/vmm/firecracker/src/driver.rs`, `crates/vmm/firecracker/src/plan.rs` (`restore_calls`),
  `crates/vmm/firecracker/src/burst.rs`.
- Related: issue 0230.
