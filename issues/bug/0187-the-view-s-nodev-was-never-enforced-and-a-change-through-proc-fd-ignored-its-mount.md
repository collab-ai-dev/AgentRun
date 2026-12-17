---
id: 187
title: "The view's `nodev` was never enforced, and a change through `/proc/self/fd/N` ignored the mount its open went through"
type: bug
labels: [type/bug, area/sentry, area/harness, priority/p2, needs/x86-kvm]
status: closed
opened: 2026-12-17
milestone: S10
closed: 2026-12-17
resolution: "fixed in the commit that adds this file (nodev refuses tree devices; a change through a descriptor's link acts on its file)"
---

## Summary

Two differences from native on the census's `view-flags-probe`. `MNT_NODEV` was shown in `statfs` and the mount
tables but enforced nowhere, so the sentry's own `/dev` and devpts trees opened devices through a `nodev` bind.
And `chmod`, `chown`, `utimensat` and `setxattr` of `/proc/self/fd/N` answered the `/proc` tree's own refusal
instead of acting on the file the link leads to, on the mount its open went through.

## Environment

- Branch `feat/sentry` on base `50f1417e`; the regression's builds.
- The x86_64 KVM lab host, a QEMU guest with the switcher kernel (revision 30); native Linux and the reference
  sentry (sandbox-lab's at `68803deb47`) in the same guest.

## Steps to reproduce

1. Run the differential census's `view-flags-probe` (`docs/sentry/census-probes-mount-rules.md`) natively and
   under the sentry, and compare with `compare.py`.

## Expected behavior

- **`nodev`.** Linux `may_open` checks, in order: no inode `ENOENT`; a link `ELOOP`; a directory `EISDIR` for a
  write; a block or character device on a mount with `MNT_NODEV` (or a superblock with `SB_I_NODEV`) `EACCES`,
  through `may_open_dev`; then `inode_permission`. An `O_PATH` open never calls `may_open`, so it names a device
  on a `nodev` mount. The design's form (`docs/sentry/files-and-paths.md` "Opens"): a `/dev` name on a `nodev`
  view mount answers `EACCES`, except `pts`, `shm` and `fd`, and a device of a devpts instance on a `nodev`
  mount answers `EACCES`.
- **A change through a descriptor's link.** `proc_fd_link` hands the walk to the file's own `f_path` via
  `nd_jump_link`, so `chmod_common`, `chown_common`, `utimes` and `setxattr` call `mnt_want_write` on the file's
  own mount: a read-only mount answers `EROFS`. A sentry file with no real descriptor answers `EPERM` (the
  existing `change_fd` rule).

## Actual behavior

| Call | Native | The sentry, before |
|---|---|---|
| `open("<nodev bind of /dev>/null", O_RDONLY)` | `EACCES` | opened |
| `chmod`, `chown`, `utimensat` of `/proc/self/fd/N` of a file on a read-only mount | `EROFS` | `EPERM` |
| `setxattr` of the same | `EROFS` | `EOPNOTSUPP` |

## Logs and evidence

The table above is the probe's difference: five `/proc/self/fd` lines and one `nodev` line.

## Analysis

- `MNT_NODEV` was enforced nowhere. Devices of real mounts never open anyway (the sentry's type check refuses
  every device node of a real mount), but the sentry's own `/dev` and devpts trees opened through any mount.
- A `/proc/<pid>/fd/N` of a real regular file ends the walk at a tree node (`Node::Object`). `meta::change_path`
  and `xattr::change_path` saw a tree target and answered the tree's own refusal (`EPERM` from the tree arm,
  `EOPNOTSUPP` from `sentry_change`) without looking at the file the link leads to.

## Fix

Paths are below `crates/sentry/sentry-kernel/src/`.

1. `pseudo/trees.rs`, new `nodev_refuses(tree, inner) -> bool`: `Tree::Dev` true for every name except the root
   and `pts`, `shm`, `fd` and anything below them; `Tree::Devpts(_)` true for every name but the root; any other
   tree false.
2. `fs/open.rs`, `open_path_as`, the `Opened::Tree` arm, before `trees::open`: if
   `flags & O_PATH == 0 && t.mount.has(MNT_NODEV) && nodev_refuses(tree, &inner)`, answer `EACCES`.
3. `pseudo/trees.rs`, new `file_of_link(ctx, tree, inner) -> Option<Arc<OpenFile>>`: `Some(file)` exactly when
   `resolve` answers `Node::Fd { file, .. }`. Issues 0193, 0197, 0198 and 0201 reuse it.
4. `fs/meta.rs`: new `ByFd::of_file(file)`; `Change` derives `Clone, Copy`; new
   `enum Changed { Done, Linked(Arc<OpenFile>) }`. `change_path`'s tree arm keeps `change_terminal` first, then
   answers `Changed::Linked(file)` when `file_of_link` gives a file, else `EPERM` as before. After `resolve`
   returns, `Changed::Linked(file)` runs `change_fd(ctx, &ByFd::of_file(file), change, false)`, which answers
   `EROFS` for a read-only mount of the file's open and `EPERM` for no real descriptor. The change runs after the
   lookup because the lookup's closure holds the thread's view, while `change_fd` needs `&mut ThreadContext`.
   (Issue 0197 later adds the no-follow exception.)
5. `fs/xattr.rs`, `change_path`: the `resolve` closure returns `Option<Arc<OpenFile>>`, the file of a tree target
   that is a descriptor's link (issue 0197 restricts this to a followed link). New
   `change_file(ctx, file, name, change, by_path: true)` answers `EROFS` where `mount_of(file.mount, file.path)` is
   read-only, applies the name's rule, then sets or removes through the host by the descriptor's own
   `/proc/self/fd/<real>` path, which also works for an `O_PATH` descriptor.

The static check of the view matrix is described with this issue and ported under issue 0210:
`scripts/check-sentry-view-matrix.py` and `scripts/verify.py`'s gate `view-matrix` hold every call registered in
the sentry's call table (`.handle(` / `.refuse(` in `crates/sentry/sentry-kernel/src`, not `testhost/` nor
`*.test.rs`) to a row of `scripts/sentry-census/w/view-matrix-probe.c` (its `OP`, `XOP`, `BOP` rows and
`SCENARIO_CALLS`) or to an exemption of `scripts/sentry-census/view-matrix-exempt.tsv` (262 entries under ten
reasons, matching the design's table). The gate proves its parser on a planted violation first, and is registered
after `sentry-lists` and before `clippy`.

Tests:

- `pseudo::trees::tests::a_nodev_mount_refuses_the_devices_it_holds` (new). Refused: `Dev` `/null`, `/ptmx`,
  `/tty`; `Devpts(0)` `/0`; `Devpts(1)` `/ptmx`. Not refused: `Dev` `/`, empty, `/pts`, `/pts/0`, `/shm`,
  `/shm/a`, `/fd`, `/fd/1`; `Devpts(0)` `/`; `Proc` `/self/status`; `Sys` `/kernel`.
- The change through a link is covered by issue 0197's
  `fs::meta::tests::a_call_through_a_descriptors_link_follows_it_or_acts_on_the_link`, which refined it.

Pitfalls:

- **Departure from Linux, deliberate.** The `nodev` check runs before the tree's own lookup answer:
  `open_target` returns `Opened::Tree` even when the lookup failed. So on a `nodev` mount of `/dev`, a missing
  name, or a link opened with `O_NOFOLLOW` (`stdin`), answers `EACCES` where Linux answers `ENOENT` or `ELOOP`.
  This follows the design's wording ("a `/dev` name ... `EACCES`"). For the Linux order, test that the looked-up
  node is a `Node::Device` first.
- **Departure from the design's text.** `docs/sentry/census-probes-mount-rules.md` "The static check of coverage"
  says the check reads "the arms of the sentry's dispatch"; the implementation reads the `.handle` and `.refuse`
  registrations of `sys/table.rs`'s `CallTable`, which is the dispatch table in this tree. The design's "three
  probe arms of a watchdog build do not count" corresponds to `NOT_CALLS`, empty because those arms are not
  registered through `handle` or `refuse`.

## Proposed next steps

None: fixed. The rebuild follows the branch on both departures: `docs/sentry/files-and-paths.md` ("Known
differences") records the order of the `nodev` check, and `docs/sentry/census-probes-mount-rules.md` ("The static
check of coverage") now names the table's `handle` and `refuse` registrations as the check's input.

## Acceptance criteria

- [x] The census `view-flags-probe`: the five `/proc/self/fd` lines and the `nodev` line read as native.

## References

- Code: `crates/sentry/sentry-kernel/src/pseudo/trees.rs` (`nodev_refuses`, `file_of_link`),
  `crates/sentry/sentry-kernel/src/fs/open.rs` (`open_path_as`), `crates/sentry/sentry-kernel/src/fs/meta.rs`
  (`ByFd::of_file`, `Changed`, `change_path`, `change_fd`), `crates/sentry/sentry-kernel/src/fs/xattr.rs`
  (`change_path`, `change_file`), `scripts/check-sentry-view-matrix.py`, `scripts/verify.py`
  (`gate_view_matrix`), `scripts/sentry-census/view-matrix-exempt.tsv`.
- Design: `docs/sentry/files-and-paths.md` ("Opens", the `nodev` row), `docs/sentry/io-and-pseudo-files.md`
  ("/sys and /dev"), `docs/sentry/confinement.md` ("The view's flags"),
  `docs/sentry/census-probes-mount-rules.md` ("view-flags-probe", "The static check of coverage").
- Related: issues 0193, 0197, 0198, 0201 (reuse `file_of_link`), issue 0210 (the gate's port).
