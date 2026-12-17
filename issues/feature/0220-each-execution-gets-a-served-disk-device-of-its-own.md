---
id: 220
title: "Each execution got a served disk device of its own: the disk base is now one shared device per chain and shape"
type: feature
labels: [type/feature, area/remote, priority/p2]
status: in-progress
opened: 2026-12-17
milestone: M8
---

## Summary

`docs/node/disks/roots.md` ("Served bases") has the remote process join "the shared immutable device of that chain". The device
opens and checks the chain before it presents itself, and each VMM places a local writer above it. `docs/node/ublk-devices.md`
("Failure of a shared device") counts a served disk base among the devices that "each serve many executions". The driver
did not do that. Each root backing went `open_rootfs` → `serve` → `bring` and got a device of its own
(`crates/runtime/remote/src/driver/mod.rs`). A burst of N restores of one checkpoint added and started N disk devices, decoded the
chain N times and filled N page caches with the same blocks.

The fix made the disk base one shared device per chain and device shape: the first start founds it, and later starts of
the same key join it.

## Restored from feat/align

This record was issue 0185 on feat/align (`d520c429`). The rebuild of feat/align onto main (`3d02b73`) dropped
the file, and another branch has since taken its number, so it is restored here as 0220. Only the record's opening
summary survived (cut in a sentence on memory and image devices, which is left out; the paragraph on the fix is
rebuilt from the title); the rest is rebuilt from the main repair's findings and main's code.

What main carries (`a8188cb6`, branch `feat/vmtest`): the shared base is built. `DeviceDriver::join_disk` and the
founder/joiner table of `crates/runtime/remote/src/driver/shared.rs` share one device per key, and disk and image keys
stay apart (`a_disk_base_and_an_image_of_one_chain_are_two_keys`). The key, `disk_key` in
`crates/runtime/remote/src/driver/disks.rs`, hashes the manifest, the read admission and the shape, but not the source.

## Motivation

One device per execution costs a ublk device, a chain decode and a page cache copy per guest; one device per chain lets a
burst of restores of one checkpoint share all three.

## Current behavior

feat/align left the source out of the key on purpose, for density: two sources that publish the same base share one
device. Only the founder opens the chain under its grants, records the base's first reads and flushes them, so a joiner
of another source runs on the founder's grants and never records first reads of its own; its next restore has no
playback of its own. sandbox-lab's `lower_key` hashes `(source, manifest, read_admission)`.

## Proposed solution

In progress in the main repair: key the shared base by its source too, as sandbox-lab does, and say so in
`docs/node/disks/roots.md` first. Starts of one source keep sharing one device.

## Alternatives considered

Keying without the source (feat/align's choice) shares more devices across sources, but gives a joiner another source's
grants and no first-read record.

## Acceptance criteria

- [ ] A burst of restores of one checkpoint adds and starts one disk base device.
- [ ] A start of another source over the same chain founds its own base and records its own first reads.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Design: `docs/node/disks/roots.md` ("Served bases"), `docs/node/ublk-devices.md` ("Failure of a shared device").
- Code: `crates/runtime/remote/src/driver/disks.rs` (`disk_key`), `crates/runtime/remote/src/driver/mod.rs`
  (`DeviceDriver::join_disk`, `DeviceDriver::open_rootfs`), `crates/runtime/remote/src/driver/shared.rs`.
