---
id: 222
title: "Every ublk device was added on its start's path: the device stock was built but nothing used it"
type: performance
labels: [type/performance, area/remote, priority/p1, needs/x86-kvm]
status: closed
opened: 2026-12-11
milestone: M6
closed: 2026-12-17
resolution: fixed in 3d02b73 (starts take stocked and started-ahead devices) and in 394d781 (the stock refills where the kernel states no device limit, a restart keeps every valid stocked device, deletions wait for the settle after the last start, a started-ahead kind of count 0 is not kept)
---

## Summary

`docs/node/ublk-devices.md` ("The device stock") has a start take a ublk device "the process added ahead of demand and never
started". The Linux 6.8 driver adds one device at a time for the whole host, and a stocked device keeps that wait off the
start's path. The remote process did not do that. `UblkPlane::bring_up` (`crates/runtime/remote/src/driver/ublk.rs`) called
`add_device` for every memory device, served disk base and image device. Nothing called `DeviceStock`
(`crates/runtime/ublk/src/stock.rs`), `DeviceCapabilities::starts_ahead()` or `keeps_disks()`, and `ReleaseStock` answered 0
because `compose` passed `stock: None`.

## Environment

The x86_64 KVM acceptance host (240 CPUs), feat/align on `50f1417e`; every start of a memory device, served disk base or
image device.

## Workload and method

Bursts of restores, and the remote process's restart under running guests (`r1.restart.remote-process`), read off the device
stock's families (`agentrun_remote_device_stock_*`) and each device start's logged steps.

## Measurements

The design's evidence for the stock (sandbox-lab, M-77 in `docs/node/ublk-devices.md`):

| Case | Measured |
|---|---|
| The add step in a burst of 1,000 restores, every device added on its start's path | 1,078 / 2,268 ms (p50 / p90); 4,482 of 4,514 s off-CPU on the driver's one control mutex. A stocked device adds nothing on the start's path |
| `START_DEV` in the same burst | 93 / 263 ms (p50 / p90) |
| A bench of 1,000 devices | 132 ms at the median to add alone; 848 / 1,342 ms to start fully |
| A stock of 2,048 in a burst of 1,000 restores | 305 restores found no stocked device, so the high watermark is 4,096 |

Starting disk devices ahead and keeping them (M-102): a second burst of 1,000 started no disk device and restored 35 %
faster at the median.

## Target

A start takes a stocked (or started-ahead) device and never waits for the host's one-at-a-time `ADD_DEV`; a restart keeps
its predecessor's stock.

## Analysis

The located cause on feat/align was that nothing called the stock: every start added its own device. Main carries the stock's
use: `PlaneStock` (`crates/runtime/remote/src/driver/stock.rs`) keeps devices added ahead per shape, with refill and sweep
threads, under device marks and records; `StartedAhead` (`crates/runtime/remote/src/driver/ahead.rs`) keeps devices started
ahead.

Main still missed the stock in four ways, each fixed in 394d781:

- `KernelHost::room` failed where `/sys/module/ublk_drv/parameters/ublks_max` is missing, and the count read the failure as a
  host with no room, so no refill ever added and every start paid `ADD_DEV`. A missing limit is now no host limit
  (`NO_LIMIT`), warned once; any other failure still reads as a full host. The stock logs the room's warnings at its opening.
- A restart adopted a predecessor's stocked device only where the shape already had a target, so the sweep deleted the rest
  and the refills added them again under the host-wide control turn while the first restores started. `take_over` now
  adopts every device that carries a free predecessor's mark, is unstarted, was added alike and has a valid shape (within the
  shapes the stock refills), and spawns a refill for each adopted shape; records of a mark whose file is gone are removed.
  The design's defect N1 (`docs/inventories/defects.md`) is this rule: kept devices are offered before any refill.
- Deletions of gone devices and the refill's decay waited only for no start running; they now wait for the settle after the
  last start (`paced`), and the sweep reads the host's devices once a pass, one `GET_DEV_INFO` a device.
- A started-ahead kind whose count is 0 counted a miss on every start; such a kind is not kept, no `StartedAhead` opens when
  both counts are 0, and a take prefers a kept device already of the start's size, so mixed sizes pay fewer
  `UPDATE_SIZE`s on the start's path.

The same repair made the deletion of a device a failed start left unstarted check this process's mark first
(`delete_marked`): the kernel gives a freed ID to the next add of any process on the host.

## Proposed next steps

None in the code. `r1.restart.remote-process` with a stock of 128 disk devices on the lab host shows no stocked device deleted
and added again after the restart.

## Acceptance criteria

- [x] On a kernel without `ublks_max` the stock refills and starts take from it.
- [x] A restart keeps every valid stocked device of its predecessor, whatever shapes the stock had declared.
- [x] A started-ahead kind of count 0 counts no miss.
- [x] `cargo test -p agentrun-remote -p agentrun-ublk` (`driver/stock.test.rs`, `driver/ahead.test.rs`) and
      `python3 scripts/verify.py` pass on the repair's build.
      Verified on main at e05e29a: the workspace's tests on macOS and in an aarch64 Linux VM (root-only tests included), and
      every `verify.py` gate but cargo-deny, e2b-conformance, doc-commands and store-postgres.

## References

- Design: `docs/node/ublk-devices.md` ("The device stock", "Device marks", "The host's room", "Devices started ahead"),
  `docs/decisions/ublk.md` (UB-D3), `docs/inventories/defects.md` (N1, issue 362).
- Code: `crates/runtime/remote/src/driver/stock.rs` (`PlaneStock`, `take_over`, `paced`, `delete_marked`),
  `crates/runtime/remote/src/driver/ahead.rs` (`StartedAhead`, `AheadSettings`), `crates/runtime/ublk/src/stock.rs`.
- Related: issues 0221, 0234.
- Found during the ublk read-path work on feat/align, where it was issue 0187; restored on 2026-12-17 under its new number.
