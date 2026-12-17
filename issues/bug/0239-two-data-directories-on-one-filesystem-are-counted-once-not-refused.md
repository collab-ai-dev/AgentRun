---
id: 239
title: "Two data directories on one filesystem are counted once, where the design has the node refuse to start"
type: bug
labels: [type/bug, area/node, priority/p2]
status: open
opened: 2026-12-17
milestone: M8
---

## Summary

The design has the node refuse to start with two data directories on one filesystem. The control
process now sums the guest volume over every data directory's filesystem. Where two data
directories share a filesystem, it counts that filesystem once and starts.

## Restored from feat/align

This record was issue 0204 on feat/align (`d520c429`). The rebuild of feat/align onto main (`3d02b73`) dropped
the file, and another branch has since taken its number, so it is restored here as 0239.

What main carries (`a8188cb6`, branch `feat/vmtest`): the fault. `guest_volumes` (`crates/runtime/daemon/src/control.rs`,
over `Filesystem` and `filesystem_of`) counts a shared filesystem once, and `NodeConfiguration::check` refuses data
directories only by path (nested ones). The main repair is adding the refusal on this branch, for `node.data_dirs` and
for the hydration directories, as sandbox-lab's start does.

## Environment

Any host; seen by reading the code against the design.

## Steps to reproduce

Start a node with `node.data_dirs = ["/srv/a", "/srv/b"]`, both on one filesystem.

## Expected behavior

The node refuses to start, naming the two directories and their one filesystem.

## Actual behavior

The node starts with two shards over one disk. Homing, flat placement and relief treat that disk as two, and the
operator believes a second disk is in use.

## Logs and evidence

None: the node starts without a line about it.

## Analysis

A related fault in the same code: a directory takes its volume's role by the longest `capacity.disk.volumes` mount that
is a prefix of its path, not by its device, so a volume named at `/data` gives its role to a data directory on a
separate `/data/nvme1` mount. sandbox-lab resolves every volume and directory to its device and refuses each mismatch.

## Proposed next steps

- Refuse a start with two data directories, or two hydration directories, on one filesystem, and match each directory
  to its volume by device. Keep the injectable `filesystem_of` and the 100 GiB default of a node that measured nothing.

## Acceptance criteria

- [ ] A node with two data directories on one filesystem refuses to start, with a unit test.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Design: `docs/node/admission-and-capacity.md` (the start's refusals), `docs/node/disks/roots.md` (start checks 5 and 6).
- Code: `crates/runtime/daemon/src/control.rs` (`guest_volumes`, `Filesystem`), `crates/runtime/node-config/src/config.rs`
  (`NodeConfiguration::check`).
