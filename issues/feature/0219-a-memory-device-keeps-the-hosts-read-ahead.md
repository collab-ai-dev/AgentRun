---
id: 219
title: "A memory device keeps the host's read-ahead: the remote process never gives it its own"
type: feature
labels: [type/feature, area/remote, priority/p2]
status: in-progress
opened: 2026-12-17
milestone: M8
---

## Summary

`docs/node/ublk-devices.md` ("A memory device's read-ahead") and `docs/decisions/ublk.md` (UB-7) have the remote process give
each memory device the read-ahead `remote.memory_read_ahead_kib` (128 KiB; 0 means 128) with `BLKRASET`. The set happens as the
device is presented, before any VMM is told of it, on an open kept until the device stops. A device started for its restore is
set again 25, 100, 400 and 1,600 ms after it was presented. The open closes before the delete. The parts existed with no caller:
`agentrun_ublk::set_read_ahead`, `READ_AHEAD_AGAIN`, `DeviceSettings::memory_read_ahead_sectors`, and the node file's
`remote.memory_read_ahead_kib`. `found_memory` (`crates/runtime/remote/src/driver/mod.rs`) presented each memory device
without a set, so a guest's faults were read around with whatever read-ahead the host gave the device.

## Restored from feat/align

This record was issue 0184 on feat/align (`d520c429`). The rebuild of feat/align onto main (`3d02b73`) dropped
the file, and another branch has since taken its number, so it is restored here as 0219. Only the record's opening
summary survived (it was cut in its last sentence, completed here from the title); the rest is rebuilt from the main
repair's findings and main's code.

What main carries (`a8188cb6`, branch `feat/vmtest`): the set is built. `crates/runtime/remote/src/driver/read_ahead.rs`
(`give`, `Given`) sets the read-ahead through `agentrun_ublk::HeldReadAhead` on an open the device keeps, and
`DeviceDriver::found_memory` calls `give_read_ahead` with `READ_AHEAD_AGAIN` for a device started for its restore. Its
repeats run as a task of the device-reads runtime, which the design keeps for guest reads alone; the main repair moves
them to the serving runtime (issue 0236). It has not been measured on the lab host since the rebuild.

## Motivation

A guest's memory faults are read through its memory device. With the host's read-ahead (often larger, sometimes raised by
a host tuning rule after the device appears), each fault reads more than the design's window, and a burst of cold
restores fetches bytes no guest asked for.

## Current behavior

On main the read-ahead is set as the design says. Its repeat task shares the device-reads runtime with guest reads.

## Proposed solution

Keep the set on the device's kept open, and run its repeats on the serving runtime, so the device-reads runtime runs
guest reads alone.

## Alternatives considered

None.

## Acceptance criteria

- [ ] Every memory device a start presents reads back `remote.memory_read_ahead_kib` before its VMM is told of it, and a
      restore's device reads it back after each repeat.
- [ ] No task of the device-reads runtime is a read-ahead repeat.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Design: `docs/node/ublk-devices.md` ("A memory device's read-ahead"), `docs/decisions/ublk.md` (UB-7).
- Code: `crates/runtime/remote/src/driver/read_ahead.rs`, `crates/runtime/remote/src/driver/ublk.rs`
  (`give_read_ahead`), `crates/runtime/ublk/src/memory.rs` (`READ_AHEAD_AGAIN`).
- Related: issue 0236.
