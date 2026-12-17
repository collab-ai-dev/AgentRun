---
id: 192
title: "A working directory deeper than one path could hold refused its next name"
type: bug
labels: [type/bug, area/sentry, priority/p2, needs/x86-kvm]
status: closed
opened: 2026-12-17
milestone: S10
closed: 2026-12-17
resolution: "fixed in the commit that adds this file (every step of the walk and chdir looks up below the base's descriptor)"
---

## Summary

Once a working directory's absolute path passed 4,096 bytes, the sentry's `chdir` to the next relative name
answered `ENAMETOOLONG`. Go 1.22's `TestRemoveAllLongPath` makes 41 nested directories of 100-byte names and
`chdir`s into each by its relative name; its `t.Fatalf` left the process 40 levels down, its deferred `RemoveAll`
removed the tree under it, and every parallel test that names a relative path (Go's `Getwd` stats `.` first) then
failed with `ENOENT`: 15 failures of the `os` package from one refusal.

## Environment

- Branch `feat/sentry` on base `50f1417e`; the regression's builds.
- The x86_64 KVM lab host, a QEMU guest with the switcher kernel (revision 30); native Linux and the reference
  sentry (sandbox-lab's at `68803deb47`) in the same guest.

## Steps to reproduce

1. Run the Go 1.22 runtime suite's `os` package under the sentry (`go tool dist test -run ^os$`).

## Expected behavior

Linux resolves a relative name from the task's `fs->pwd`, a dentry and vfsmount pair, and never builds the
absolute path. `PATH_MAX` bounds only the argument string, so a working directory may be arbitrarily deep.
`getcwd` answers `ENAMETOOLONG` when the path does not fit a page, and `ERANGE` when it does not fit the caller's
buffer. The sentry must hand the host only the names below the base's own descriptor, at every step of the walk,
at the final target and in `chdir`.

## Actual behavior

`chdir` of the next name answered `ENAMETOOLONG`; 15 failures in Go's `os` package (native: 0).

## Logs and evidence

None kept beyond the failure count above.

## Analysis

`target_of` already took an anchor, but only the fast attempt of `resolve` passed one. Each step of the walk went
through `probe(ctx, view, path)`, which called `target_of(view, path, None)` and so resolved the whole absolute
path from the mount's root. `chdir`'s `open_dir_at`, and `resolve`'s slow path after the walk, also called
`target_of(.., None)`. The host's `openat2` then refused a relative path longer than `PATH_MAX`.

The first readings pointed at `getdents` and at a forked child's working directory; eight shapes of `getdents64`
and every chdir-and-exec shape matched native byte for byte. The bug was this refusal.

## Fix

Paths are below `crates/sentry/sentry-kernel/src/`.

1. `fs/path.rs`: `probe(ctx, view, path, anchor: Option<(&HostFd, u64, &[u8])>)` passes the anchor to
   `target_of`; new `walk_at(ctx, view, floor, start, path, follow, anchor)` (the walk with an anchor and no scope)
   and `walk_scoped_at(..., scope, anchor)`, with `walk_scoped` delegating to it with `None`; every `probe` in the
   loop takes the current anchor.
2. `fs/path.rs`, `resolve` (now `resolve_plain`): the slow path is `walk_at(..., anchor)` and
   `target_of(&state.view, &walked.path, anchor)`, the anchor built once from `base`.
3. `fs/cwd.rs`, `open_dir_at`: builds the same anchor from its base and calls `path::walk_at(..., true, anchor)`
   and `target_of(&state.view, &walked, anchor)`.
4. `fs/open.rs`, `scoped_open` (`openat2` with resolve bits): the same anchor goes to `path::walk_scoped_at` and
   `target_of`.

The anchor never changes what the walk decides, only which descriptor the host is asked from. `target_of`'s rule
still applies: the anchor stands in for the mount root only for a path at or below the anchor, on the anchor's own
mount (or its seen set), on a directory mount; anything else falls back to the mount's root.

Tests:

- `fs::cwd::tests::a_working_directory_deeper_than_a_path_is_reached_one_name_at_a_time` (new): for each of 100
  steps it `MKDIR`s and `CHDIR`s a 50-byte name and asserts that no `Open`, `Stat`, `Readlink` or `Access` the
  test host logged carries a relative path longer than the name plus 2; while the path is at most 4,096 bytes,
  `getcwd` equals the expected path. At the end `getcwd` answers `ENAMETOOLONG`, and `mkdir below`, `stat below`,
  `chdir below` and `chdir ..` all work. Without the anchor it fails at step 1, where the host is asked for 101
  bytes.

Pitfalls:

- The view path of the working directory (`FsState.cwd`) is still the full absolute path: unbounded in memory;
  only host lookups are kept short.

## Proposed next steps

None: fixed.

## Acceptance criteria

- [x] Go 1.22 `os` under the sentry: 15 failures to 0, the native count; `go tool dist test -run ^os$` matches
  native.

## References

- Code: `crates/sentry/sentry-kernel/src/fs/path.rs` (`probe`, `walk_at`, `walk_scoped_at`, `resolve_plain`,
  `target_of`), `crates/sentry/sentry-kernel/src/fs/cwd.rs` (`open_dir_at`),
  `crates/sentry/sentry-kernel/src/fs/open.rs` (`scoped_open`).
- Design: `docs/sentry/files-and-paths.md` ("Lookups in a view", the anchor and the seen set; "Path resolution").
- Related: issue 0189 (the umbrella of runtime differences), issue 0193 (the walk on from a descriptor).
