---
id: 9
title: "Sentry: let a bind copy with its source's flags share the source's guest mount"
type: feature
labels: [type/feature, area/sentry, priority/p3]
status: closed
opened: 2026-12-04
milestone: S5
closed: 2026-12-05
resolution: fixed in 208e214 (a copy shares its source's guest mount until a remount changes its flags)
---

## Summary

Each copy of a real directory mount the sentry makes (a bind, and every mount below the source of
a recursive bind) takes a guest mount of its own through one broker call. A recursive bind
therefore costs one host mount and one broker round trip per mount below its source. gVisor's
`MountTest.MaxRecursiveBind` (65,536 copies) takes more than 200 s under the sentry against 0.35 s
on Linux, and is killed at the case's timeout. Open design question: should a copy whose flags
equal its source's share the source's guest mount, taking its own only when a remount changes its
flags (as an `ENODEV` copy already shares the root)?

## Motivation

- One `mount --rbind` of a deep tree in a container (common in OCI runtimes and build tools) costs
  a broker call per submount; the case shows a ~600x gap to native.
- Every guest mount is also a host kernel object held for the sandbox's life (density).

## Current behavior

`crates/sentry/sentry-kernel/src/fs/mount.rs`: `copy_mount` makes a copy of a real directory
mount by the broker (an `ENODEV` answer shares the root); `bind(.., rec)` walks the source's
submounts and copies each one.

Measured in the gVisor regression run on the switcher kernel under TCG:

```text
mount_test  MountTest.MaxRecursiveBind  status 137   (killed at the case's timeout; gVisor regression run, sample x1)
native Linux under TCG: 0.35 s; sentry: > 200 s (most of it in the copies)
```

## Proposed solution

Share the source's guest mount for a copy whose mount flags equal the source's; materialize a
guest mount of the copy's own on the first remount that changes its flags (copy on remount). The
question is recorded in `docs/decisions/open-questions.md`, "The cost of a recursive bind's copies";
it is answered there before the code changes.

## Alternatives considered

- Batch the copies of one recursive bind into one broker call: reduces round trips, keeps one host
  mount per copy.
- Keep the behavior and list the case as a known failure (cost only).

## Acceptance criteria

- [x] The open question is answered in the design.
- [ ] `MountTest.MaxRecursiveBind` passes within the case's timeout under TCG, and its time is
      within the sentry's cost budget against native on a real switcher host. Moved to issue 0017
      (a row of its Sentry validation).
- [x] Remount semantics of the copies (flags, propagation) stay as gVisor's mount tests expect.

## References

- `crates/sentry/sentry-kernel/src/fs/mount.rs` (`copy_mount`, `bind`), `crates/sentry/sentry-kernel/src/fs/mounts.rs`
- `docs/decisions/open-questions.md`: "The cost of a recursive bind's copies"
- `docs/sentry/files-and-paths.md`, `docs/sentry/costs.md`, `docs/sentry/known-failures/gvisor-syscalls.tsv`

## Resolution

**A copy shares its source's guest mount until a remount changes its flags** (the reading is
recorded in `docs/decisions/open-questions-sentry.md`, "The cost of a recursive bind's copies", and
the design in `docs/sentry/files-and-paths.md`, "The guest mount of a view mount", the remount's
step 6 and the known differences).

- `crates/sentry/sentry-kernel/src/fs/view.rs`: each view mount holds `guest: Arc<GuestFlags>`, the
  `ro` and `noexec` of the guest mount it reads through, shared by every view mount on that guest
  mount, and `live: Arc<MountLive>`, its own record across its remounts (its `noexec` now and its
  writers). `copy_guest` decides a copy's guest mount under the remount lock: the source's while
  the flags fit, else the broker's copy (a stale value that a remount overtook).
  `Mount::copied` gives a copy a record of its own.
- The three copy sites use it: `bind_of` (a bind and an `open_tree` clone's root), `copy_mount`
  (each mount of a recursive bind or clone) and `View::copy` (a new mount namespace).
- `remount` (`fs/mount.rs`): a remount to read-only answers `EBUSY` while the view counts a writer
  through the mount; `change_guest` changes a guest mount no other view mount reads through in
  place, and gives a shared one's mount a copy of its own (the broker's copy with the old flags,
  then the change on it; a refused change releases the copy).
- `OpenFile.through` (`fs/fd.rs`): the real-file open (`fs/open.rs`) and the `/proc` reopen
  (`pseudo/fdopen.rs`) hold the view mount they went through: a writer while open for writing, and
  the mount's `noexec` now, which `map_source` (`mm/calls.rs`) reads for `PROT_EXEC`.

Tests (`cargo test -p agentrun-sentry-kernel`: 790 passed): new
`a_recursive_bind_that_doubles_a_tree_makes_no_copy` (1,023 copies, no broker call),
`a_remount_of_a_shared_guest_mount_takes_a_copy_of_its_own_first`,
`a_mount_a_copy_reads_through_takes_a_copy_of_its_own_at_its_remount`,
`a_remount_to_read_only_waits_for_the_writers_through_its_mount_alone`,
`a_remount_to_noexec_reaches_a_file_opened_before_it`; the bind, recursive bind, remount,
detaching unmount, view copy and `open_tree` tests changed to the new rule. Propagation is the
view's and unchanged.

Left: one known difference, recorded in the design: a hard link by descriptor between two views'
mounts of one ID that still share a guest mount succeeds where Linux answers `EXDEV`. The timing of
`MountTest.MaxRecursiveBind` under TCG and on a real switcher host moves to issue 0017.
