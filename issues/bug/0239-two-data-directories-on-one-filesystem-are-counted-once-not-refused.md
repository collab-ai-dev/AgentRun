---
id: 239
title: "Two data directories on one filesystem are counted once, where the design has the node refuse to start"
type: bug
labels: [type/bug, area/node, priority/p2]
status: closed
opened: 2026-12-13
milestone: M2
closed: 2026-12-17
resolution: fixed in 22fe87e (the start resolves every data directory, hydration directory and named volume to its device, refuses two on one filesystem, and gives each directory the role of the volume on its device) with the tests of 2e15b4b
---

## Summary

The design has the node refuse to start with two data directories on one filesystem (`docs/node/admission-and-capacity.md`, the
guest volume; `docs/node/disks/roots.md`, start check 5). The control process summed the guest volume over every data directory's
filesystem; where two data directories shared a filesystem, it counted that filesystem once and started.

## Environment

Any host; found by reading the code against the design on feat/align, while the acceptance's burst was given its node's two data
directories on the host's two disks (issue 0238).

## Steps to reproduce

Start a node with `node.data_dirs = ["/srv/a", "/srv/b"]`, both on one filesystem (for example both on `/dev/nvme0n1p1`).

## Expected behavior

The node refuses to start, naming the two directories and their one filesystem. The same holds for two hydration directories on one
filesystem, and for two `capacity.disk.volumes` mounts on one filesystem.

## Actual behavior

The node started with two shards over one disk. Homing, flat placement and relief treated that disk as two (templates spread over
both shards, relief counting each shard's bytes against one filesystem), and the operator believed a second disk was in use.

## Logs and evidence

None from the node: it started without a line about it. The located code, at `a8188cb6`:

| Check | Where | What it compared |
|---|---|---|
| Data directories | `NodeConfiguration::check` (`crates/runtime/node-config/src/config.rs`) | paths only: a directory nested in another was refused, two on one filesystem were not |
| The guest volume | `guest_volumes` (`crates/runtime/daemon/src/control.rs`, over `Filesystem` and `filesystem_of`) | each data directory's filesystem, a shared one counted once |
| A directory's volume role | `guest_volumes` and the node file's check | the longest `capacity.disk.volumes` mount that is a prefix of the directory's path, not its device |

## Analysis

The located cause is the comparison by path: the start never resolved a directory to its device. The role check had the same
fault: a volume named at `/data` gave its role to a data directory on a separate `/data/nvme1` mount, so a directory on a sellable
disk could be refused as internal, or sold under the wrong role. sandbox-lab resolves every volume and directory to its device and
refuses each mismatch.

22fe87e adds `resolve_filesystems` (`crates/runtime/daemon/src/control.rs`), run as the node starts. It
resolves each data directory, each configured hydration directory (one not made yet by the directory it will be made in) and each
named volume to its device, and refuses: two data directories, two hydration directories or two named volumes on one filesystem
("`<setting>` names `<a>` and `<b>`, which are one filesystem"); a volume that holds guests on no data directory's filesystem; an
internal volume holding a data directory; and a directory or mount that cannot be measured. Each directory takes the role of the
volume on its own device. The injectable `filesystem_of` and the 100 GiB default of a node that measured nothing stay.

## Proposed next steps

None.

## Acceptance criteria

- [x] A node with two data directories on one filesystem refuses to start
      (`two_data_directories_on_one_filesystem_are_refused_at_start`).
- [x] So does one with two hydration directories on one filesystem
      (`two_hydration_directories_on_one_filesystem_are_refused_at_start`).
- [x] A guest volume takes the role of the volume on its device (`a_guest_volume_takes_the_role_of_the_volume_on_its_device`),
      and a node of two data disks sells the disk of both (`a_node_of_two_data_disks_sells_the_disk_of_both`).

## References

- Design: `docs/node/admission-and-capacity.md` (the guest volume and the start's refusals), `docs/node/disks/roots.md` (start
  checks 5 and 6).
- Code: `crates/runtime/daemon/src/control.rs` (`resolve_filesystems`, `guest_volumes`, `Filesystem`),
  `crates/runtime/daemon/src/control.test.rs`, `crates/runtime/node-config/src/config.rs` (`NodeConfiguration::check`).
- Related: issue 0238.
- Found during the alignment work on feat/align, where it was issue 0204; restored on 2026-12-17 under its new number.
