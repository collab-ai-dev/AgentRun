---
id: 195
title: "`bubblewrap`'s pivot into a tmpfs on `/tmp` lost the old root's `/proc` and refused its read-only remounts"
type: bug
labels: [type/bug, area/sentry, priority/p2, needs/x86-kvm]
status: closed
opened: 2026-12-17
milestone: S10
closed: 2026-12-17
resolution: "fixed in the commit that adds this file (pivot_root moves mounts by parentage; a /proc descriptor keeps its tree; the cgroup2 line remounts)"
---

## Summary

`bubblewrap --unshare-user --ro-bind / / true`, which is how Codex sandboxes the commands an agent runs, ran
nothing under the sentry. Three defects followed one another: the pivot moved mounts by path, so the old root's
`/proc` became a plain directory; a descriptor of `/proc` opened before the pivot named a path in the new, empty
root; and `bubblewrap`'s read-only remount of the synthetic cgroup2 line of `mountinfo` answered `EINVAL`.

## Environment

- Branch `feat/sentry` on base `50f1417e`; the regression's builds.
- The x86_64 KVM lab host, a QEMU guest with the switcher kernel (revision 30); native Linux and the reference
  sentry (sandbox-lab's at `68803deb47`) in the same guest.

## Steps to reproduce

1. Run the census's `bwrap-probe`, `userns-probe`, `pidns-probe` and `netns-probe` under the sentry.
2. Or `bubblewrap --unshare-user --ro-bind / / true` inside the sentry, with `strace -f`, native against sentry.

## Expected behavior

- `pivot_root` moves mount objects. The new root's mount and its descendants (by parent) become the root's tree;
  the old root mount, with every other mount, including one the new root covers, goes below `put_old`. A
  working directory moves with the mount it is on.
- A descriptor holds its vfsmount, so lookups below an open `/proc` keep reaching proc after any pivot or move.
- A bind remount must target a mount root (`EINVAL`) and must not clear a locked flag (`EPERM`). For the
  synthetic cgroup2 line, which has no mount of its own, the sentry follows the reference's rule: a bind remount
  whose flags equal what the line shows (the sysfs mount's flags plus `noexec`) succeeds and changes nothing; one
  that would change a flag answers `EPERM`; any other non-root place still answers `EINVAL`.

## Actual behavior

```text
bwrap: Can't bind mount /oldroot/ on /newroot/: readlink(/proc/self/fd/N) for "/newroot": No such file or directory
```

| After the pivot | Native | The sentry, before |
|---|---|---|
| `stat /oldroot/proc` | `0o40555` | `0o40755` (a plain directory) |
| `ls /oldroot/proc/self/fd` | the descriptors | `ENOENT` |
| `readlink /oldroot/proc/self/fd/N` | `/newroot` | `ENOENT` |

Once that was fixed, the next two defects (causes 2 and 3 below) showed in turn.

## Logs and evidence

As above; the rest came from `strace -f` of `bubblewrap`, native against sentry.

## Analysis

1. **The pivot moved mounts by path.** `bubblewrap` mounts a tmpfs on `/tmp` (itself a mount in a sandbox) and
   calls `pivot_root("/tmp", "oldroot")`. `pivoted(r, n, o, p)` re-pathed every mount by its path: anything at or
   below `n` went below the new root. The covered mount, also at path `/tmp`, therefore moved to `/` instead of to
   `/oldroot/tmp`, and `/oldroot/proc` became a plain directory.
2. **A descriptor of `/proc` named a path.** `bubblewrap` opens `/proc` before the pivot and reads
   `self/mountinfo` below that descriptor after it. `base()` used the path the open saw (`/proc`), which after the
   pivot names a path in the new, empty root. A real directory is anchored by its descriptor; a tree directory has
   none.
3. **The guest's cgroup2 line could not be remounted.** `bubblewrap` remounts every mount that `mountinfo` lists
   below its read-only bind, keeping each one's flags and adding `ro`. The sentry shows the guest's cgroup2 at
   `<sysfs>/fs/cgroup` as a `mountinfo` line with no view mount behind it, so `MS_REMOUNT | MS_BIND` on
   `/newroot/sys/fs/cgroup` hit "no mount root" and answered `EINVAL`.

## Fix

Paths are below `crates/sentry/sentry-kernel/src/`.

1. `fs/mount.rs`: `pivoted(r, n, o, p)` is split into `in_new_root(r, n, p)` (below `n` becomes below `r`) and
   `in_old_root(r, n, o, p)` (below `r` goes below `r` joined with `put_old`'s path below `n`; anything else
   unchanged); `pivoted` still exists and dispatches by path.
2. `fs/mount.rs`, new `new_root_tree(mounts, new_id) -> Vec<u64>`: a fixed point that starts at `new_id` and adds
   every non-detached mount whose `parent` is already in the set.
3. `fs/mount.rs`, `pivot`: inside `view.change` the tree is computed first; each mount's new path is
   `in_new_root` when its id is in the tree, else `in_old_root`. The parent and lock changes of the new and old
   roots are unchanged. Each filesystem context's `cwd`: at the old root it takes the new root's descriptor (as
   before); with `cwd_mount == 0`, by path (`pivoted`); with `cwd_mount` in the tree, `in_new_root`; otherwise
   `in_old_root`. `root` is still re-pathed by `pivoted`.
4. `fs/path.rs`, `base()` for a `FileKind::PseudoDir` descriptor: the path is `place_below(view.mount(file.mount),
   path)` where that mount still exists (issue 0198), otherwise the new `tree_place(view, path)`: for a path below
   `/proc` or `/sys`, unchanged if `view.holder(path)` is a mount of that tree (the common case, one lookup), else
   joined to the path of a non-detached mount of the whole tree, else unchanged.
5. `fs/mount.rs`, `remount` step 4: a non-root place that is the synthetic cgroup2 line of the sysfs mount `m`
   that holds it (`MS_BIND` set, and `pseudo::proc::cgroup_point(&m, &m.path)` equal to the place) answers
   `Ok(())` when `want & SHOWN == (m.flags | MNT_NOEXEC) & SHOWN`
   (`SHOWN = MNT_RDONLY | MNT_NOSUID | MNT_NODEV | MNT_NOEXEC | TIME`), else `EPERM`; any other non-root place is
   still `EINVAL`. `want` is the kept flags, with the mount's current time flags when the call names none.
6. `pseudo/proc.rs`: `cgroup_point` becomes `pub(crate)`; it answers `<sysfs point>/fs/cgroup` for a sourceless
   sysfs tree mount of root `/`, or `<point>/cgroup` for root `/fs`.

Tests (each fails without its fix):

- `fs::mount::tests::pivot_root_into_a_mount_on_top_of_another` (new): binds `/newroot` onto itself, mounts a tmpfs
  on it, makes `/newroot/old`, opens `/proc` with `O_PATH | O_DIRECTORY` and pivots. `/inside` is `ENOENT`;
  `/old/newroot/inside` reads `new` (the covered bind went below `put_old`); `/old/src/f` reads `data`;
  `stat /old/proc/self/fd` succeeds; `openat(proc_fd, "self/status")` succeeds.
- `fs::mount::tests::a_bind_remount_of_the_cgroup2_line_that_keeps_it` (new): with `/sys` remounted
  `ro, nosuid, nodev, relatime`, `/sys/fs/cgroup` with the same flags plus `noexec` answers 0, without
  `MS_RDONLY` `EPERM`, and `/sys/fs` (not the line) `EINVAL`.

Pitfalls:

- A descriptor opened before a pivot still **shows** the path its open saw in `readlink` (`/tmp/newroot` where
  native shows `/newroot`): the kernel computes the text from the mount at call time. The reference shows the
  same, and nothing depends on it.
- Open files' `path` fields are not re-pathed by the pivot; only mounts and filesystem contexts are.
- `new_root_tree` is quadratic in the number of mounts; mount counts are small, but keep it off hot paths.

## Proposed next steps

None: fixed. The `readlink` text of a descriptor opened before a pivot stays as the reference shows it.

## Acceptance criteria

- [x] `bubblewrap --unshare-user --ro-bind / / true` exits 0 under the sentry, as natively.
- [x] The four census workloads (`bwrap-probe`, `userns-probe`, `pidns-probe`, `netns-probe`) go on to their own
  comparisons.

## References

- Code: `crates/sentry/sentry-kernel/src/fs/mount.rs` (`pivot`, `pivoted`, `in_new_root`, `in_old_root`,
  `new_root_tree`, `remount`), `crates/sentry/sentry-kernel/src/fs/path.rs` (`base`, `tree_place`),
  `crates/sentry/sentry-kernel/src/pseudo/proc.rs` (`cgroup_point`).
- Design: `docs/sentry/files-and-paths.md` ("Unmount, pivot and chroot", "mount"),
  `docs/sentry/io-and-pseudo-files.md` ("/proc", the guest's cgroup2 line of `mountinfo`).
- Related: issue 0198 (the next `bubblewrap` failures, and `place_below`), issue 0199 (`pidns-probe`), issue 0189
  (the umbrella).
