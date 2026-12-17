---
id: 193
title: "A file named through `/proc/self/fd` was the tree's to answer for, not its own place's"
type: bug
labels: [type/bug, area/sentry, priority/p2, needs/x86-kvm]
status: closed
opened: 2026-12-17
milestone: S10
closed: 2026-12-17
resolution: "fixed in the commit that adds this file (a path past a magic link walks on from the descriptor's own file and mount)"
---

## Summary

A file named through `/proc/self/fd/N` (or `cwd`, `root`, `exe`) was answered for by the `/proc` tree instead of
by the file's own place: exec and `X_OK` took the `/proc` mount's `noexec`, a path that goes on past the link
never reached the walk, and `cwd`, `exe` and `root` showed the sentry's view path instead of the path below the
reader's root. Codex's sandbox execs its bundled `bubblewrap` through the descriptor it holds it open on, and
failed with "failed to exec bundled bubblewrap ... via /proc/self/fd/3: Permission denied". `O_TMPFILE` followed
by `linkat` through `/proc` gave `EXDEV`.

## Environment

- Branch `feat/sentry` on base `50f1417e`; the regression's builds.
- The x86_64 KVM lab host, a QEMU guest with the switcher kernel (revision 30); native Linux and the reference
  sentry (sandbox-lab's at `68803deb47`) in the same guest.

## Steps to reproduce

1. Run the census's `bwrap-probe`, `dotdot-probe` and `io-probe`, natively and under the sentry.
2. Then the probe of nineteen shapes written from them (exec, access, stat, open and link through
   `/proc/self/fd/N`, `cwd` and `root`).

## Expected behavior

- `proc_pid_get_link` calls `nd_jump_link(&file->f_path)` for `fd/N`, and `proc_cwd_link` / `proc_root_link` do the
  same for `cwd` and `root`: the walk continues from the object's own dentry and vfsmount; names below are looked
  up in that directory, and `..` goes to its parent.
- `do_open_execat` runs `may_open` with `MAY_EXEC` on the file's `f_path`, so `path_noexec` is the file's own
  mount's.
- `faccessat` checks, in order: `path_noexec` on a regular file with `X_OK` (`EACCES`); `inode_permission`; a
  read-only mount for `W_OK` on a file that is not special (`EROFS`).
- `linkat(AT_SYMLINK_FOLLOW)` through `/proc/self/fd/N` links the file, including an `O_TMPFILE` file opened without
  `O_EXCL`, with no `CAP_DAC_READ_SEARCH` (required only for the `AT_EMPTY_PATH` form).
- `readlink` of `cwd`, `root`, `exe` and `fd/N` is `d_path` relative to the **reader's** root.

## Actual behavior

| Call | Native | The sentry, before |
|---|---|---|
| `execve("/proc/self/fd/N")` | runs | `EACCES` |
| `access("/proc/self/fd/N", X_OK)` | yes | no |
| `stat("/proc/self/fd/N/<name>")` of a directory's descriptor | the name | `ENOTDIR` |
| `stat("/proc/self/fd/N/..")` | the parent | `ENOTDIR` |
| `linkat(..., "/proc/self/fd/N", ..., AT_SYMLINK_FOLLOW)` | links | `EXDEV` |
| `open("/proc/self/fd/N/f")`, `open("/proc/self/cwd/f")`, any flag but `O_CREAT` | opens | `ELOOP` once the tree answered `ELOOP` past a link: the open opened the tree node instead of walking (333 lines of `view-matrix-probe`) |
| `readlink("/proc/<pid>/cwd")`, `exe` under a `chroot` | `/tmp` | `/tmp/cr/tmp` (the sentry's path) |
| `readlink("/proc/<pid>/root")` | the process's root | always `/` |

## Logs and evidence

```text
failed to exec bundled bubblewrap ... via /proc/self/fd/3: Permission denied
```

## Analysis

- **The execute right came from `/proc`.** `access`'s check began with
  `if mode & X_OK != 0 && s.is_reg() && m.has(MNT_NOEXEC) { EACCES }`, where `s` is the followed stat (the
  program, mode 0755) but `m` is the `/proc` mount, which is `noexec`. `exec::open_in_view` refused any tree node
  outright.
- **A path past a magic link never reached the walk.** The tree answered `ENOTDIR` for `fd/<n>/...`,
  `ns/<name>/...`, `cwd/...`, `root/...` and `exe/...`; that is not one of `ELOOP`, `EXDEV` or `EAGAIN`, so
  `resolve` stopped there.
- **The walk had nowhere to go on from.** It followed only a magic link whose object has a path
  (`Magic(Some)`); for `Node::Object`, a file the sentry reopens through its descriptor, it answered `ENOTDIR`
  when names followed.
- **`open_target`** for a tree target treated only a followed `Link` or `Magic` as `ELOOP`; the tree's `ELOOP`
  for a path past a link fell through to opening the tree node itself.
- **`cwd`, `exe` and `root`** showed the raw view path, and `root` was the constant `/`.

## Fix

Paths are below `crates/sentry/sentry-kernel/src/`.

1. `pseudo/trees.rs`, `resolve_task`: a path that goes on past a link answers `ELOOP`, the existing "go to the
   walk" signal: `fd` and `ns` with more than one name below them (was `ENOTDIR`), and a new arm for `cwd`,
   `root` or `exe` with a non-empty rest.
2. `pseudo/trees.rs`: the places are shown below the reader's root (`below_reader_root`): `cwd` answers
   `Node::Link`, `root` (the process's own `state().root`, or `/`) answers `Node::Link`, `exe` answers
   `Node::Magic`. The thread whose places are shown comes from issue 0202's `places_of`.
3. `fs/path.rs`, `walk_scoped_at`: a local `held: Option<(HostFd, u64, Vec<u8>)>` overrides the caller's anchor
   once set. The `Kind::Magic` arm, where `magic_path` is `None` and names follow, takes the file from
   `file_of_link` (both `file.real` and `file.view_path()` must exist, else `ENOTDIR`), sets `cur` to the view
   path, `held` to `(real, file.mount, cur)`, and resets `searched`. The names below are then probed through
   `target_of(view, cand, Some((&real, mount, &cur)))`, below the descriptor.
4. `fs/path.rs`, `resolve_plain`'s fast attempt: a followed magic link to an object with a path
   (`magic_path` answers `Some`) answers `ELOOP`, so it goes to the walk and acts on the object's own mount; an
   object with no path stays the tree's to answer for.
5. `fs/open.rs`, `open_target`, tree branch: the lookup's `ELOOP` returns `ELOOP` whether or not the last name is
   followed; a `Link` or a `Magic(Some(abs))` returns `ELOOP` only when followed.
6. `fs/meta.rs`, `access`, the path branch, first: when following and `file_of_link` gives a file, the stat is
   `stat_file(ByFd::of_file(f))`, the mount `mount_in(&state.view, f.mount, f.path)` (`ENOENT` if none), and the
   check runs on `(f.real, "")`. So `noexec` and `EROFS` come from the file's mount, and the right from the guest
   kernel on the file's own descriptor.
7. `exec/mod.rs`: new `Found::Held(Arc<OpenFile>)`, returned by `open_in_view`'s tree arm when `file_of_link`
   gives a file (else `EACCES` as before); `open` short-circuits to the new `open_held(ctx, &file, full)`;
   `open_fd` (the `AT_EMPTY_PATH` and `execveat` path) computes the shown path and calls `open_held` too.
   `open_held` checks, in order: kind `Regular` or `MemFd` (else `EACCES`); a real descriptor (else `EACCES`);
   `exec_check(real)` with `noexec` and `nosuid` of the file's own mount (no mount means `nosuid`);
   `check_program`; it reopens as the sentry when the file is `O_PATH` or write-only.
8. `fs/names.rs`, `link` with a path: a tree target whose `file_of_link` gives a file with a real descriptor,
   under follow, becomes `Source::Fd(ByFd::of_file(file))`, with no opener or capability check (the name is the
   link's, not a descriptor's).

Tests:

- `fs::meta::tests::the_right_of_a_program_through_its_descriptor_is_the_programs` (new): with `/bin/sh` open,
  `stat("/proc/self/fd/N")` has mode 0755 and `access` with `X_OK` and `R_OK` answers 0; with `/bin` open as D,
  `stat("/proc/self/fd/D/sh")` has mode 0755 and `stat("/proc/self/fd/D/..")` succeeds; opens of
  `/proc/self/fd/D/sh` and, after `chdir("/bin")`, of `/proc/self/cwd/sh` succeed with `O_RDONLY` and `O_RDWR`.
- `pseudo::trees::tests::the_places_of_a_process_are_shown_below_the_readers_root` (new): with no root, `root` and
  `cwd` are `/`; with `root=/a` and `cwd=/a/b`, `root` shows `/` and `cwd` shows `/b`.
- `fs::names::tests::a_hard_link_and_a_rename_across_two_view_mounts_answer_exdev_before_erofs` gains two cases:
  `linkat(/proc/self/fd/f, /tmp/z3, AT_SYMLINK_FOLLOW)` answers 0 and the link count becomes 3; the same through
  a directory descriptor answers `EPERM` (that ordering is issue 0202's).

Pitfalls:

- **Departure from the design's text.** `docs/sentry/files-and-paths.md` "Path resolution" (fast attempt, step 1)
  says a path through a `/proc` magic link "walks at once", by pattern. The commit does not scan paths: the tree
  that holds the link answers `ELOOP` for any name past it, and `resolve_plain` sends a followed `Magic(Some)` to
  the walk. Issue 0204 measured this as cheaper, since no layout pattern is matched on every path. Keep the
  tree-side `ELOOP`. The rebuild follows the branch: step 1 of the fast attempt now states this form.
- A walk that went on from a descriptor keeps that descriptor as its anchor until it ends; a `..` above the
  anchor falls back to the view, by `target_of`'s "at or below" rule.
- An `execve` through `/proc/self/fd/N` records the given path (`full`) as the program path; the `exe` link is
  then the walked form of that path on first read (design "/proc" `exe` row). Not checked against native.

## Proposed next steps

None: fixed. Whether `/proc/<pid>/exe` of a process started through `/proc/self/fd/N` reads as native is not
checked.

## Acceptance criteria

- [x] Nineteen shapes of the probe: eighteen differed and now none do (the nineteenth, `fallocate`'s ranges, is
  another issue).
- [x] `bubblewrap --unshare-user` gets as far as it does natively.
- [x] The census `chroot-probe` matches native.
- [x] The 333 lines of `view-matrix-probe` match.

## References

- Code: `crates/sentry/sentry-kernel/src/pseudo/trees.rs` (`resolve_task`, `below_reader_root`, `file_of_link`),
  `crates/sentry/sentry-kernel/src/fs/path.rs` (`walk_scoped_at`, `resolve_plain`, `magic_path`),
  `crates/sentry/sentry-kernel/src/fs/open.rs` (`open_target`), `crates/sentry/sentry-kernel/src/fs/meta.rs`
  (`access`, `mount_in`), `crates/sentry/sentry-kernel/src/exec/mod.rs` (`Found::Held`, `open_in_view`,
  `open_held`, `open_fd`), `crates/sentry/sentry-kernel/src/fs/names.rs` (`link`).
- Design: `docs/sentry/files-and-paths.md` ("Path resolution", step 6 for magic links; "Opens", the
  `/proc/<pid>/fd/N` rows; "Path calls"), `docs/sentry/io-and-pseudo-files.md` ("/proc": `cwd`, `root`, `fd/N`).
- Related: issues 0187 (`file_of_link`), 0197 (follow or not per call), 0198 (Codex's `bubblewrap`), 0201
  (detached trees), 0202 (`places_of`), 0204 (the cost of the walk).
