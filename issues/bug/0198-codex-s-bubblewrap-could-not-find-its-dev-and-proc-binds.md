---
id: 198
title: "Codex's `bubblewrap` could not find its own device and `/proc` binds, nor open its mode-0 tmpfs"
type: bug
labels: [type/bug, area/sentry, priority/p2, needs/x86-kvm]
status: closed
opened: 2026-12-17
milestone: S10
closed: 2026-12-17
resolution: "fixed in the commit that adds this file (a tree file shows the bind it was opened through; an O_PATH open opens no device and asks no right)"
---

## Summary

After issue 0195, Codex's `bubblewrap` (`--dev /dev`, `--proc /proc`, `--perms 000 --tmpfs /tmp/codex-daemon-1000
--remount-ro ...`) still failed under the sentry. A tree file opened through a bind showed its canonical path
instead of the bind's place, so `bubblewrap` could not find its binds in `mountinfo`; an `O_PATH` open of
`/dev/tty` opened the device and answered `ENXIO`; and an `O_PATH` open of the root of a mode-0 tmpfs asked a
right it needs not.

## Environment

- Branch `feat/sentry` on base `50f1417e`; the regression's builds.
- The x86_64 KVM lab host, a QEMU guest with the switcher kernel (revision 30); native Linux and the reference
  sentry (sandbox-lab's at `68803deb47`) in the same guest.

## Steps to reproduce

1. Run the census's `bwrap-probe`, `netns-probe` and `pidns-probe` after issue 0195's fix.
2. `strace` of `codex sandbox` natively gives the arguments of its `bubblewrap`; run that `bubblewrap` under the
   sentry.

## Expected behavior

- `readlink("/proc/self/fd/N")` is `d_path(&file->f_path)`: the path through the vfsmount the open went through.
- An `O_PATH` open (`do_o_path`, `FMODE_PATH`) never calls the device's `open` and needs no right on the last
  component, only search on its parents.

## Actual behavior

```text
bwrap: Can't bind mount /oldroot/dev/null on /newroot/dev/null: Unable to find "/dev/null" in mount table
bwrap: Can't bind mount oldroot/proc on /newroot/proc: Unable to find "/proc" in mount table
bwrap: Can't bind mount /oldroot/dev/tty on /newroot/dev/tty: open("/newroot/dev/tty", O_PATH): No such device or address
bwrap: Can't remount readonly on /newroot/tmp/codex-daemon-1000: open("/newroot/tmp/codex-daemon-1000", O_PATH): Permission denied
```

## Logs and evidence

As above. Before the fix `bwrap-probe`, `netns-probe` and `pidns-probe` differed from native by 25, 45 and 33
lines.

## Analysis

- After a bind, `bubblewrap` opens the target `O_PATH`, reads the descriptor's link and looks the text up in
  `mountinfo`. A tree file's `path` is its canonical path (`/dev/null`, `/proc`), and tree files had
  `mount == 0`, so `fd_link` showed the canonical path instead of the bind's place (`/newroot/dev/null`).
- An `O_PATH` open of `/dev/tty` went through the device open; with no controlling terminal that answers `ENXIO`.
  `/dev/ptmx` under `O_PATH` would have made a terminal.
- An `O_PATH` open of a mount's root opened `"."` below the root's descriptor. A lookup of `.` needs search
  permission on the directory, and a tmpfs made with `mode=0` grants none.

## Fix

Paths are below `crates/sentry/sentry-kernel/src/`.

1. `fs/fd.rs`: new `OpenFile::through_mount(self: Arc<Self>, mount) -> Arc<OpenFile>`: if the `Arc` is unique it
   sets `mount` and keeps the node's path, otherwise it returns the file unchanged.
2. `fs/open.rs`, `open_path_as`, the `Opened::Tree` arm, after `trees::open`: the existing
   `at_view_path(t.path, t.mount.id)` for `Devpts`, `Mqueue` and (issue 0210) `Empty` directories; else, if
   `file.mount == 0`, `file.through_mount(t.mount.id)`.
3. `pseudo/trees.rs`, new `place_below(m: &Mount, path) -> Option<Vec<u8>>`: the node's place below the view mount
   `m` it was opened through, for a `Source::Tree` of `Proc`, `Sys` or `Dev` only (devpts and mqueue files record
   their view path at open): `path` below the tree's canonical root, less `m`'s inner path, joined to `m.path` (a
   mount at `/` contributes nothing).
4. `pseudo/proc.rs`, `fd_link`, first: if `file.mount != 0`, the file has a path, the reader's view holds the
   mount and `place_below` gives a place, answer that place.
5. `fs/path.rs`, `base()`: issue 0195's `PseudoDir` rule, with `place_below(view.mount(file.mount), path)` first,
   so a directory of `/proc` opened through a bind follows that bind through an `MS_MOVE`.
6. `pseudo/trees.rs`, `open`, the `Node::Device` arm: with `O_PATH` and a node that is not `DevNode::Plain`
   (`tty`, `ptmx` and devpts nodes), the open returns a path-only file (`FileKind::PathOnly`, `real: None`,
   `path: Some(path)`, `mount: 0` set by step 2, `id` from `stat_of`, and as object a new private `NodeName(Stat)`
   whose `stat()` answers the node's stat) and does not open the device. Plain devices keep their own `dev::open`.
7. `fs/path.rs`, new `open_below(ctx, dir, rel, flags, mode)`, which `open_target` now calls: an empty `rel` with
   `O_PATH` is `host.reopen(dir, flags & !O_NOFOLLOW)`, a reopen through the descriptor that asks no right;
   otherwise `open_at(dir, rel or ".", ...)` under `VIEW_SCOPE`.
8. `testhost/fs.rs`: `fs_reopen_as(fd, other, path_only)`; `reopen` with `O_PATH` skips the read-permission
   check, as the kernel's does.

Tests (all fail without the fix):

- `fs::mount::tests::a_tree_node_opened_through_its_bind_is_shown_at_that_bind` (new): `/dev/null` bound on
  `/file`, opened `O_PATH`, reads its link as `/file`; `/proc` bound on `/mnt/a`, `/mnt/a/self/status` reads as
  `/mnt/a/<pid>/status`; a directory opened at `/mnt/a` reads `/mnt/a`, then `/mnt/b` after `MS_MOVE`, and
  `openat(dir, "self/status")` works; `/dev/null` opened at its own place reads `/dev/null`.
- `fs::open::tests::a_path_open_of_a_terminal_node_opens_no_terminal` (new): `/dev/tty` with `O_RDONLY` answers
  `ENXIO`, with `O_PATH` it opens, stats as a character device and its link reads `/dev/tty`; `/dev/ptmx` with
  `O_PATH` opens and stats; `/dev/pts/0` does not exist afterwards.
- `fs::mount::tests::a_path_open_of_a_mount_root_with_no_rights_asks_none` (new): a bind of a mode-000 directory at
  `/locked`, as uid 1000: `O_PATH` and `O_PATH | O_DIRECTORY` opens succeed; `O_RDONLY` answers `EACCES`.

Pitfalls:

- The `O_PATH` reopen of a mount root happens only where `open_below` gets an empty `rel`: the plain fast path,
  where `open_plain` passes `p.rel`. `open_target` still passes `t.open_rel()`, which is `"."` for an empty `rel`,
  so a target reached by the walk (for example `/x/../locked`) still asks search permission. To make every path
  agree, pass `t.rel` to `open_below` and let it substitute `"."`.
- `through_mount` and `at_view_path` apply only when the open's `Arc` is unique, which is true right after the
  open.

## Proposed next steps

- The walk's form of an `O_PATH` open of a mount root (above) still asks search permission; not fixed in this
  commit.

## Acceptance criteria

- [x] `bwrap-probe`, `netns-probe` and `pidns-probe` match native (the last with issue 0199), as under the
  reference; before, they differed by 25, 45 and 33 lines.
- [x] Codex's sandbox runs its commands under the sentry.

## References

- Code: `crates/sentry/sentry-kernel/src/fs/fd.rs` (`OpenFile::through_mount`),
  `crates/sentry/sentry-kernel/src/fs/open.rs` (`open_path_as`, `open_target`),
  `crates/sentry/sentry-kernel/src/pseudo/trees.rs` (`place_below`, `open`, `NodeName`),
  `crates/sentry/sentry-kernel/src/pseudo/proc.rs` (`fd_link`), `crates/sentry/sentry-kernel/src/fs/path.rs`
  (`base`, `open_below`), `crates/sentry/sentry-kernel/src/testhost/fs.rs` (`reopen`).
- Design: `docs/sentry/io-and-pseudo-files.md` ("/sys and /dev", the `O_PATH` device rule; "/proc", `fd/N`),
  `docs/sentry/files-and-paths.md` ("Opens").
- Related: issues 0195 (the pivot), 0199 (`pidns-probe`), 0193 (exec of the bundled `bubblewrap` through its
  descriptor), 0210 (`Empty` directories at their view path).
