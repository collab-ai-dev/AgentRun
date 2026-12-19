---
id: 220
title: "Each execution got a served disk device of its own: the disk base is now one shared device per chain and shape"
type: feature
labels: [type/feature, area/remote, priority/p2]
status: closed
opened: 2026-12-11
milestone: M6
closed: 2026-12-17
resolution: fixed in 3d02b73 (one shared disk base per chain and device shape) and in 394d781 (the shared base is keyed by its source too) and 0b2b5df (the design says so) and 5a16978 (the test follows the source in the key)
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

## Motivation

Each device costs a ublk add and start on the host's serialized control path, a chain open and check, and a page cache of
its own. The design's evidence (sandbox-lab): in a burst of 1,000 restores a device's start took 350 to 380 ms at the median
on the kernel's one `kernfs` lock, and a kept device costs 3.5 to 6.6 MB of kernel memory on Linux 6.8 (M-102); the add step
of a burst of 1,000 took 1,078 / 2,268 ms (p50 / p90) on the driver's one control mutex (M-77). One device per chain makes a
burst of restores of one checkpoint pay that once.

## Current behavior

- `DeviceDriver::join_disk` and the founder and joiner table of `crates/runtime/remote/src/driver/shared.rs` share one device
  per key; disk and image keys stay apart (`a_disk_base_and_an_image_of_one_chain_are_two_keys`).
- On main the key, `disk_key` in `crates/runtime/remote/src/driver/disks.rs`, hashed the manifest, the read admission and the
  shape, but not the source. Two sources whose chains have one canonical text then shared one base. Only the founder opens
  the chain under its grants, records the base's first reads and flushes them, so a joiner of another source ran on the
  founder's grants and tenant, and never recorded first reads of its own: each of its next restores booted with no playback.
  sandbox-lab's `lower_key` hashes `(source, manifest, read_admission)`.
- Since 394d781 `disk_key(source, manifest, read_admission, shape)` hashes the source first, and both call sites
  (`join_disk`, and the founding check in `open_rootfs`) pass the backing's source. `docs/node/disks/roots.md` ("Served
  bases", item 2) now says the device is that "of that chain and source", with its cost: two sources of one chain hold two
  devices and two page caches, while one source's restores of every checkpoint over the chain still share one.

## Proposed solution

Built as described. The design's ambiguity ("the shared immutable device of that chain") was settled for the source in the
key: a joiner of another source would otherwise run under grants that are not its own, which no density gain justifies.

## Alternatives considered

Keying without the source (feat/align's choice, for density): more sharing across sources of one chain, at the price of
another source's grants and no first-read record for the joiner.

## Acceptance criteria

- [x] A burst of restores of one checkpoint founds one disk base device and joins it.
- [x] Two sources over the same chain get two keys (`crates/runtime/remote/src/driver/disks.test.rs`), so each founds its own
      base and records its own first reads.
- [x] `cargo test -p agentrun-remote` and `python3 scripts/verify.py` pass on the repair's build.
      Verified on main at e05e29a: the workspace's tests on macOS and in an aarch64 Linux VM (root-only tests included), and
      every `verify.py` gate but cargo-deny, e2b-conformance, doc-commands and store-postgres.

## References

- Design: `docs/node/disks/roots.md` ("Served bases"), `docs/node/ublk-devices.md` ("Failure of a shared device",
  "Disk devices kept started").
- Code: `crates/runtime/remote/src/driver/disks.rs` (`disk_key`), `crates/runtime/remote/src/driver/mod.rs`
  (`DeviceDriver::join_disk`, `DeviceDriver::open_rootfs`), `crates/runtime/remote/src/driver/shared.rs`.
- Found during the ublk read-path work on feat/align, where it was issue 0185; restored on 2026-12-17 under its new number.
