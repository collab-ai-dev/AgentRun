---
id: 201
title: "A descriptor held in a lazily unmounted tree showed, and walked, its old path"
type: bug
labels: [type/bug, area/sentry, priority/p2, needs/x86-kvm]
status: closed
opened: 2026-12-17
milestone: S10
closed: 2026-12-17
resolution: "fixed in the commit that adds this file (a descriptor in a detached tree shows and walks its detached place; mount calls answer EINVAL)"
---

## Summary

After `umount -l` of a tree that a shell held as its working directory and as a descriptor, the sentry's
`/proc/self/fd/N` still showed the path the open saw, could not be walked below, and mount calls on it answered
`ENOENT` where native answers `EINVAL`. The reference matches native on the census's `lazy-probe` and
`dotdot-probe`.

## Environment

- Branch `feat/sentry` on base `50f1417e`; the regression's builds.
- The x86_64 KVM lab host, a QEMU guest with the switcher kernel (revision 30); native Linux and the reference
  sentry (sandbox-lab's at `68803deb47`) in the same guest.

## Steps to reproduce

1. A shell holds a tmpfs as its working directory and as descriptor 8 (`$d/sub`), then runs `umount -l "$d"`.
2. Read, list and mount through `/proc/self/fd/8` (the census's `lazy-probe` and `dotdot-probe`).

## Expected behavior

- `d_path` of an object in a mount that no namespace holds is its path from that tree's root (`/sub`, or `/` for
  the root).
- A trailing `/` follows the last name.
- Mount operations on a mount with no namespace fail `check_mnt` and answer `EINVAL` (`do_umount`,
  `do_loopback`); a call that takes a detached place (`open_tree`, `move_mount`) gets that place.
- `docs/sentry/files-and-paths.md` "Unmount, pivot and chroot" defines detached places and pins.

## Actual behavior

| Through `/proc/self/fd/8` | Native | Before |
|---|---|---|
| `readlink` | `/sub` | `/tmp/tmp.XXXX/sub` |
| `ls /proc/self/fd/8/` | the directory | "Not a directory" |
| `ls /proc/self/fd/8/..` | the tree's root | `ENOENT` |
| `mount --bind /proc/self/fd/8 /mnt` | `EINVAL` | `ENOENT` |
| `umount /proc/self/fd/8` | `EINVAL` | `ENOENT` |

## Logs and evidence

As the table.

## Analysis

A detaching unmount moves the tree to a detached place (`"/\0<id>"`) and records each open file's path there
(`OpenFile.detached`, read by `view_path()`); the working directory already followed it. Four readers used the
path the open saw:

- the link text: `fd_link` used `file.path`;
- the walk on below a descriptor's link;
- a trailing `/` after the link, which judged the link's own node (`lstat`) instead of what it leads to;
- the mount calls' place lookup, which walked the link's text again and found nothing.

## Fix

Paths are below `crates/sentry/sentry-kernel/src/`.

1. `pseudo/trees.rs`, `below_reader_root`: first, if `view::place_of(&text)` is a detached place, answer the rest
   after the place, or `/` if empty. This covers every `/proc` link that shows a place: `fd/N`, `cwd`, `root`, and
   `maps` paths.
2. `pseudo/proc.rs`, `fd_link`'s fallback for a real file: `file.view_path()` instead of `file.path`.
3. `fs/path.rs`, the walk on below a descriptor (issue 0193's code) uses `file.view_path()`. A directory
   descriptor whose text (`/sub`) no longer equals its view path has `by_path == false` and is an `Object`, so the
   walk goes on from the descriptor in the detached tree, and `..` stops at that tree's root (the walk's floor
   rule).
4. `fs/path.rs`, `resolve_plain`, the trailing-slash check after the walk: `stat_target(ctx, &t, t.tree().is_some())`
   (follow on a tree target) instead of `lstat_target`, so a descriptor's link the walk ended on is judged by the
   object it leads to.
5. `fs/mount.rs`, `walk_at`, the `Node::Object { text, stat, in_tree: false }` arm with an absolute text that is
   not `(deleted)`: if `file_of_link(...)`'s view path is detached and the call does not take detached places,
   answer `EINVAL`; if it takes them, the place is `target_of(view, at, None)` with its lstat; otherwise the old
   re-walk of the text runs, with its `(dev, ino)` check.

Tests:

- `fs::mount::tests::a_detaching_unmount_moves_its_holders_to_a_detached_place` is extended: it also opens
  `/mnt/sub` before the `umount -l`, then asserts `readlink /proc/self/fd/<dir>` is `/` and
  `readlink /proc/self/cwd` is `/sub`; reading `/proc/self/fd/<dir>/sub/g` gives `deep` and
  `/proc/self/fd/<dir>/../f` gives `data`; `stat("/proc/self/fd/<dir>/")` is a directory;
  `readlink /proc/self/fd/<sub>` is `/sub`; `umount` of it and `mount --bind` from it to `/mnt/b` answer `EINVAL`.
  Each part fails without its fix.

Pitfalls: None recorded.

## Proposed next steps

None: fixed.

## Acceptance criteria

- [x] `lazy-probe` and `dotdot-probe` match native, as under the reference.

## References

- Code: `crates/sentry/sentry-kernel/src/pseudo/trees.rs` (`below_reader_root`),
  `crates/sentry/sentry-kernel/src/pseudo/proc.rs` (`fd_link`), `crates/sentry/sentry-kernel/src/fs/path.rs`
  (`walk_scoped_at`, `resolve_plain`), `crates/sentry/sentry-kernel/src/fs/mount.rs` (`walk_at`),
  `crates/sentry/sentry-kernel/src/fs/view.rs` (`place_of`, `is_detached`).
- Design: `docs/sentry/files-and-paths.md` ("Unmount, pivot and chroot", "The descriptor mount API").
- Related: issue 0193 (the walk on from a descriptor), issue 0187 (`file_of_link`).
