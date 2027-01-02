---
id: 89
title: "A node uses only its first data directory: one delta root, no shard placement, no root_full or split_roots, no template home, no paused relief"
type: feature
labels: [type/feature, area/harness, area/control-plane, area/publication, priority/p2]
status: closed
opened: 2026-12-11
closed: 2027-01-02
milestone: M8
resolution: "Each data directory is a shard, templates have a home and relief works across filesystems (v08.relief-across-filesystems passed on both VMMs on 2027-01-01). The whole workspace's tests and the gates of verify.py pass at a7bfbd20 on 2027-01-02. No node with two real disks has run it: the tests use two directories of one filesystem."
---

## Summary

The design makes each data directory of `node.data_dirs` a shard: one per disk, each with its own delta root and stores (`docs/node/disks/roots.md`, Data directories). The design says: - A VM goes to the shard of its ties. - An untied VM goes to the shard that FNV-1a ranks first among those with room. - A tie past `refuse_above` is refused `root_full`; ties in two shards are refused `split_roots`. - A template gets a home shard. - The data filesystems are accounted together. - Paused relief frees what pauses hold on a short filesystem. The node builds none of this. It lays every VM, checkpoint and store out in the first data directory and sells only that directory's filesystem. Today `v08.relief-across-filesystems` (`docs/implementation/acceptance.md`, V08) has nothing to run against.

## Motivation

The design describes the capability and a scenario or a release depends on it; without it the node or cell behaves as the title says.

## Current behavior

A node uses only its first data directory: one delta root, no shard placement, no root_full or split_roots, no template home, no paused relief.

## Proposed solution

Built:

- Each data directory is a shard with its own delta root and stores. `LocalAssembly::place` lays a
  launch out in the shard of its ties (`Shards::for_launch`), refuses `root_full` when that shard
  has no room and `split_roots` when the ties lie in two shards; an untied launch goes to the shard
  FNV-1a ranks first among those with room (`Shards::for_new`).
- A template gets a home shard when it registers (`entry/home.rs`): its images are decoded there, and
  a boot is tied to its disk base (`boot_tie`), so it runs in the home.
- A boot over a base of holes ties nothing: its holes are made in the shard it is placed in.
- Each shard holds a flat memory image store, and a restore maps an image of its checkpoint's
  shard.
- The data filesystems are accounted together (`agentrun_disk_used_ppm` is their sum).
- `v08.relief-across-filesystems` exercises the placement: a boot runs in its template's home; with
  the home full, a boot and a paused guest's resume are refused `root_full` and lay nothing out; a
  template homed in the other shard boots there; once the home empties, boots return to it.

- A pulled template is decoded in its home, and its boots run there. A closure fetched for a restore, and what the
  rounds of a handoff bring ahead of it, stands in the shard of its template.

Still open:

- A start tied to nothing is not run in V08: every boot and resume of a standalone node is tied.
  Its ranking is covered by the unit tests of `Shards::for_launch`.
- No node with two disks has run any of this: the tests use two directories of one filesystem.
- The warm-up of a node that does not run yet, and the images that a publication builds, go to the first data
  directory.

## Alternatives considered

None.

## Acceptance criteria

- [x] `v08.relief-across-filesystems` runs on a real backend without a fault naming issue 0089. It passed on both VMMs on 2027-01-01.
- [x] Workspace tests and `python3 scripts/verify.py` stay green. Run on 2027-01-02 at a7bfbd20; the tests of Firecracker's carried patches, unchanged since the last merge, were not run again.

## References

- Found during the node disk, capture and memory work.
- Scenarios: `v08.relief-across-filesystems` (`crates/tools/bench/tests/acceptance/`).
