---
id: 222
title: "Every ublk device was added on its start's path: the device stock was built but nothing used it"
type: performance
labels: [type/performance, area/remote, priority/p2, needs/x86-kvm]
status: in-progress
opened: 2026-12-17
milestone: M8
---

## Summary

`docs/node/ublk-devices.md` ("The device stock") has a start take a ublk device "the process added ahead of demand and never
started". The Linux 6.8 driver adds one device at a time for the whole host, and a stocked device keeps that wait off the
start's path. The remote process did not do that. `UblkPlane::bring_up` (`crates/runtime/remote/src/driver/ublk.rs`) called
`add_device` for every memory device, served disk base and image device. Nothing called `DeviceStock`
(`crates/runtime/ublk/src/stock.rs`), `DeviceCapabilities::starts_ahead()` or `keeps_disks()`, and `ReleaseStock` answered 0
because `compose` passed `stock: None`.

## Restored from feat/align

This record was issue 0187 on feat/align (`d520c429`). The rebuild of feat/align onto main (`3d02b73`) dropped
the file, and another branch has since taken its number, so it is restored here as 0222. Only the record's opening
summary survived; the rest is rebuilt from the main repair's findings and main's code.

What main carries (`a8188cb6`, branch `feat/vmtest`): the stock is used. `PlaneStock`
(`crates/runtime/remote/src/driver/stock.rs`) keeps devices added ahead per shape with refill and sweep threads, under
marks and records; `StartedAhead` (`crates/runtime/remote/src/driver/ahead.rs`) keeps devices started ahead. Gaps the main
repair is closing on this branch:

- `KernelHost::room` fails where `/sys/module/ublk_drv/parameters/ublks_max` is missing and the count reads it as a host
  with no room, so no refill ever adds and every start pays `ADD_DEV`. sandbox-lab and feat/align read a missing limit
  as no host limit.
- A restart adopts a predecessor's stocked device only where the shape already has a target, so the sweep deletes the
  rest and the refills add them again under the host-wide control turn while the first restores start.
- Deletions wait for no start running, not for the settle after the last start.
- A device a failed start left unstarted is deleted by its ID without checking its mark, so a device another process
  added at the freed ID can be deleted under it.
- A started-ahead kind whose count is 0 still counts a miss on every start, and a take does not prefer a device already
  of the start's size.

## Environment

The x86_64 KVM acceptance host (Linux 6.8), feat/align.

## Workload and method

Bursts of restores and the remote-process restart scenario, with the remote process's device stock families.

## Measurements

The record's own numbers did not survive the rebuild.

## Target

A start takes a stocked device and never waits for the host's one-at-a-time `ADD_DEV`.

## Analysis

As the summary and the gap list say.

## Proposed next steps

- Close the gaps listed above, each with the unit tests of `crates/runtime/remote/src/driver/stock.test.rs` and
  `ahead.test.rs`.
- Run `r1.restart.remote-process` with a stock of 128 disk devices on the lab host: no stocked device is deleted and
  added again after the restart.

## Acceptance criteria

- [ ] On a kernel without `ublks_max` the stock refills and starts take from it.
- [ ] A restart keeps every valid stocked device of its predecessor.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Design: `docs/node/ublk-devices.md` ("The device stock", "Device marks", "Devices started ahead").
- Code: `crates/runtime/remote/src/driver/stock.rs`, `crates/runtime/remote/src/driver/ahead.rs`,
  `crates/runtime/ublk/src/stock.rs`.
- Related: issue 0221.
