---
id: 219
title: "A memory device keeps the host's read-ahead: the remote process never gives it its own"
type: feature
labels: [type/feature, area/remote, priority/p1]
status: closed
opened: 2026-12-11
milestone: M6
closed: 2026-12-17
resolution: fixed in 3d02b73 (the remote process sets each memory device's read-ahead as it presents it) and in 194f2b8 (the read-ahead's repeats run on the serving runtime, off the device reads' runtime)
---

## Summary

`docs/node/ublk-devices.md` ("A memory device's read-ahead") and `docs/decisions/ublk.md` (UB-7) have the remote process give
each memory device the read-ahead `remote.memory_read_ahead_kib` (128 KiB; 0 means 128) with `BLKRASET`. The set happens as the
device is presented, before any VMM is told of it, on an open kept until the device stops. A device started for its restore is
set again 25, 100, 400 and 1,600 ms after it was presented. The open closes before the delete. The parts existed with no caller:
`agentrun_ublk::set_read_ahead`, `READ_AHEAD_AGAIN`, `DeviceSettings::memory_read_ahead_sectors`, and the node file's
`remote.memory_read_ahead_kib`. `found_memory` (`crates/runtime/remote/src/driver/mod.rs`) presented each memory device
without a set, so a guest's faults were read around with whatever read-ahead the host gave the device, and the remote
process never gave it its own.

## Motivation

A guest's fault in a mapping of a memory device reads around itself a window as large as the read-ahead the device had when
the VMM opened it. A host's tuning raises every new disk to megabytes some time after the disk is added, so a burst of cold
restores fetches and decodes bytes no guest asked for, and holds them in the page cache. The design's evidence (sandbox-lab,
M-299 in `docs/node/ublk-devices.md`):

| Read-ahead of each memory device | Last guest ready (50 guests a device) |
|---|---|
| 128 KiB (the design's) | 339 to 368 ms over 20 checkpoints; 802 ms over 128 |
| 16 KiB | 368 ms over 20 checkpoints |
| 512 KiB | 423 ms over 20 checkpoints |
| The host's 4 MiB | 403 to 455 ms over 20 checkpoints; 987 to 993 ms over 128 |

Writing the device's `queue/read_ahead_kb` instead freezes its queue on kernels from 6.14 (UB-7, "Alternatives").

## Current behavior

- `crates/runtime/remote/src/driver/read_ahead.rs` (`give`, `Given`) sets the read-ahead through
  `agentrun_ublk::HeldReadAhead` on an open the device keeps until it stops, before the VMM is told of the device.
- `DeviceDriver::found_memory` calls `give_read_ahead` with `READ_AHEAD_AGAIN` (25, 100, 400 and 1,600 ms) for a device
  started for its restore, and once for a device a replacement process takes back (`ctx.resume`). Disk bases and image
  devices get no set.
- On main the repeats were a task of the device reads' runtime, which the design keeps for guest reads that wait
  (`docs/node/remote-process.md`, the threads table: "no fill, fetch or publication shares" it). Since 194f2b8
  `found_memory` hands `give_read_ahead` the driver's serving runtime (`self.runtime`), as it does the playback fetch, and the
  doc of the `device_reads` field says that no read-ahead setting or other background work is spawned on it.

## Proposed solution

Built as described above. A refused set is logged and the device serves with the host's read-ahead; the set never fails a
restore (`docs/node/ublk-devices.md`, item 5).

## Alternatives considered

From UB-7: the host's window (4 MiB; bursts 50 to 220 ms slower with devices started ahead), a write of `read_ahead_kb`
(freezes the queue on kernels from 6.14), and 16, 32 and 512 KiB (slower in the measured bursts, M-299).

## Acceptance criteria

- [x] Every memory device a start presents is given `remote.memory_read_ahead_kib` before its VMM is told of it; disk
      bases and image devices are given none
      (`a_memory_device_is_given_its_read_ahead_as_it_is_presented_and_disks_and_images_are_not`).
- [x] A device started for its restore is set again at 25, 100, 400 and 1,600 ms; one taken back is set once.
- [x] No read-ahead repeat and no playback fetch runs on the device reads' runtime
      (`a_memory_device_s_playback_fetch_runs_on_the_serving_runtime`).
- [x] `cargo test -p agentrun-remote` and `python3 scripts/verify.py` pass on the repair's build.
      Verified on main at b73f6bd: the workspace's tests on macOS and in an aarch64 Linux VM (root-only tests included), and
      every `verify.py` gate but cargo-deny, e2b-conformance, doc-commands and store-postgres.

## References

- Design: `docs/node/ublk-devices.md` ("A memory device's read-ahead"), `docs/decisions/ublk.md` (UB-7),
  `docs/node/remote-process.md` (the threads table).
- Code: `crates/runtime/remote/src/driver/read_ahead.rs`, `crates/runtime/remote/src/driver/mod.rs`
  (`DeviceDriver::found_memory`, `give_read_ahead`), `crates/runtime/ublk/src/memory.rs` (`READ_AHEAD_AGAIN`).
- Related: issue 0236 (the device reads' runtime).
- Found during the ublk read-path work on feat/align, where it was issue 0184; restored on 2026-12-17 under its new number.
