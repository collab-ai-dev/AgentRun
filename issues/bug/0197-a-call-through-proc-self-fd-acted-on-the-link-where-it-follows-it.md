---
id: 197
title: "A call through `/proc/self/fd/N` acted on the link where it follows it, and on the file where it does not"
type: bug
labels: [type/bug, area/sentry, priority/p2, needs/x86-kvm]
status: closed
opened: 2026-12-17
milestone: S10
closed: 2026-12-17
resolution: "fixed in the commit that adds this file (a call that follows a descriptor's link acts on its file; one that does not acts on the link)"
---

## Summary

Calls through `/proc/self/fd/N` decided the tree node by themselves, without asking whether the node is a
descriptor's link and whether the call follows it. A call that follows such a link must act on the descriptor's
file, on that file's own mount (`nd_jump_link`); a call that does not follow it (`lchown`, `lsetxattr`, `lgetxattr`
and the like) acts on the proc link inode itself, which has its own owner and times and keeps no xattrs. Nine calls
answered otherwise. Two of them are why `sh /dev/fd/3` (how `fexecve` runs a memfd script) found no script, and
why a JVM could not attach to another through `/proc/<pid>/root`, as HotSpot's attach mechanism does.

## Environment

- Branch `feat/sentry` on base `50f1417e`; the regression's builds.
- The x86_64 KVM lab host, a QEMU guest with the switcher kernel (revision 30); native Linux and the reference
  sentry (sandbox-lab's at `68803deb47`) in the same guest.

## Steps to reproduce

1. Run the census's `view-matrix-probe` (the `procfd` rows), `xattr-probe` ("the link of ..."), `exec-probe` and
   `attach-probe`, each compared with native and with the reference sentry.

## Expected behavior

The Linux rule per call, in the table below.

## Actual behavior

| Call through `/proc/self/fd/N` | Native | Before | Linux rule |
|---|---|---|---|
| `truncate` of a file on a writable mount | ok, cut | `EACCES` | follows; `vfs_truncate` gives `EROFS` for a read-only mount, then the write permission |
| `statfs` | the file's mount's flags | the `/proc` mount's | `user_statfs` follows; the flags come from `path->mnt` |
| `lchown` | ok; the file keeps its owner | ok; the file **changed** owner | no follow: `proc_setattr` on the link inode |
| `lsetxattr` on a read-only bind's file | `EPERM` | `EROFS` | `xattr_permission`: `user.*` on a link answers `EPERM` for a write |
| `getxattr` of the file's names | the value, or `ENODATA` | `EOPNOTSUPP` | follows to the file's xattrs |
| `listxattr` of a socket | `system.sockprotoname` | no name | follows; sockfs lists that name |
| `linkat` of the link into a read-only bind | `EROFS` | `EXDEV` | `do_linkat`: `filename_create(new)` (`EEXIST`, then the mount's `EROFS`) before `old.mnt != new.mnt` (`EXDEV`) |
| `open("/dev/fd/3")` of a memfd | the file | `ENOENT` | `/dev/fd` is a symlink to `/proc/self/fd` |
| `connect` to `/proc/<pid>/root/tmp/sock` | connected | `ECONNREFUSED` | the lookup follows the `root` link |

## Logs and evidence

As the table; `xattr-probe` differed in 18 lines before the fix.

## Analysis

- `truncate` refused every tree node (`EACCES`), and `statfs` described every tree node by the tree's mount.
- Issue 0187's version of `change_path` sent every change through the link to the file, followed or not.
- The xattr set and remove asked the file's mount even when not following; the get and list answered as for the
  tree node.
- `link` answered `EXDEV` before preparing the new name.
- `/dev`'s links answered `ENOENT` below themselves.
- `unix_socket_path` refused every tree node before the walk could follow a link.

## Fix

Paths are below `crates/sentry/sentry-kernel/src/`.

1. `fs/meta.rs`: new `linked(ctx, t: &Target) -> Option<ByFd>` (`ByFd::of_file` of `file_of_link` of the target)
   and `mount_in(view, mount, path)` (the body of `mount_of` with the view in hand, used inside lookups that hold
   it).
2. `fs/meta.rs`, `sys_truncate`: after the type checks and the `/proc` mount's own `EROFS`, `linked` gives the
   file; its mount read-only answers `EROFS`; no real descriptor answers `EACCES`; then `len > RLIMIT_FSIZE`
   takes `access_at(real, W_OK)`, raises `SIGXFSZ` and answers `EFBIG`; else `truncate_fd(real, len)`.
3. `fs/meta.rs`, `sys_statfs`, tree arm: `stat_target`, then `linked` with
   `statfs_with(ctx, &by, view.mount_with(by.mount, by.path, mount_statfs))`, then the tree's own statfs with the
   view flags of the tree mount. `statfs_with` keeps the view's flags plus the guest's `ST_RDONLY` on a real
   descriptor, takes the tree's magic and flags for a file with no real descriptor, and gives the anonymous-inode
   filesystem's statfs (magic `0x09041934`) when neither is known; it is shared with `sys_fstatfs` (issue 0212).
4. `fs/meta.rs`, `change_path`: `if !follow && s.is_link() { Changed::Done }` before `Linked`.
5. `fs/xattr.rs`: `get_path`'s closure returns `Result<usize, Arc<OpenFile>>`; a followed link gives `Err(file)`
   and the code after `resolve` calls the new `get_file(ctx, file, name, value, room, by_path)` (the former body of
   `sys_fgetxattr`). `change_path` takes the linked file only under follow, otherwise `sentry_change(&st, class)`
   on the link's stat; the change runs in `change_file` (the former body of `change_fd`). `list_path`: under
   follow, a linked file with a real descriptor lists `host.xattr_list(real, true, buf)`. `by_path = true` makes
   the host go through `/proc/self/fd/<real>`, so an `O_PATH` real descriptor works; the descriptor forms pass
   `false`.
6. `fs/names.rs`: `link` calls `new_name(ctx, &np, false)?` before the tree-source `EXDEV`;
   `unix_socket_path` calls `path::stat_target(ctx, t, true)?` first on a tree target, so the tree's `ELOOP`
   (issue 0193) sends the lookup to the walk; a tree node itself is still `ECONNREFUSED`.
7. `pseudo/trees.rs`, `resolve_dev`: `[b"fd" | b"stdin" | b"stdout" | b"stderr", _, ..] => Err(ELOOP)`, so the
   walk follows the link.

Tests (all fail without the fix):

- `fs::meta::tests::a_call_through_a_descriptors_link_follows_it_or_acts_on_the_link` (new): `truncate` of
  `/etc/passwd` through its link to 2 succeeds and the size becomes 2; of `/ro/f` answers `EROFS`; `lchown`
  through the link answers 0 and the owner is unchanged; `chown` through it changes the owner to (5, 6); `linkat`
  of the link to `/ro/new` with no follow answers `EROFS`.
- `fs::xattr::tests::a_followed_descriptors_link_reads_the_names_of_its_file` (new): `getxattr(link, "user.a")` is
  `"1"`, and `listxattr(link)` equals `listxattr("/etc/f")` and is not empty.
- `fs::open::tests::a_descriptor_opens_below_the_dev_fd_link` (new): `/dev/fd/<fd>` opens with size 4;
  `/dev/fd/99` answers `ENOENT`; `/dev/stdin/x` fails.
- `net::tests::unix_paths_resolve_in_the_view_and_go_to_the_guest_by_descriptor` gains a connect through
  `/proc/<pid>/root/tmp/sock`, which reaches the guest, and to `/proc/self/status`, which answers
  `ECONNREFUSED`.

Pitfalls: None recorded beyond issue 0187's.

## Proposed next steps

None: fixed.

## Acceptance criteria

- [x] `exec-probe` and `attach-probe` match native.
- [x] The view matrix has no `procfd` row left; it differs from native only in the reference's 94 lines.
- [x] `xattr-probe` went from 18 lines to 2, and those 2 were issue 0200's.

## References

- Code: `crates/sentry/sentry-kernel/src/fs/meta.rs` (`linked`, `mount_in`, `sys_truncate`, `sys_statfs`,
  `statfs_with`, `change_path`), `crates/sentry/sentry-kernel/src/fs/xattr.rs` (`get_path`, `get_file`,
  `change_path`, `change_file`, `list_path`), `crates/sentry/sentry-kernel/src/fs/names.rs` (`link`,
  `unix_socket_path`), `crates/sentry/sentry-kernel/src/pseudo/trees.rs` (`resolve_dev`).
- Design: `docs/sentry/files-and-paths.md` ("Path resolution", step 6; "Path calls"),
  `docs/sentry/census-probes-mount-rules.md` ("view-matrix-probe", "The known differences").
- Related: issue 0187 (the first form of the change through a link), issue 0193 (the tree-side `ELOOP`), issue
  0200 (the last two `xattr-probe` lines), issue 0212 (`statfs_with`).
