---
id: 189
title: "The remaining census and runtime differences (umbrella record)"
type: bug
labels: [type/bug, area/sentry, priority/p2, needs/x86-kvm]
status: in-progress
opened: 2026-12-11
milestone: S10
---

## Status on this tree

This record was closed with "fixed in the commit that adds this file: each cluster closed by issues 0191 to 0203 or by the change below; the rest are documented known differences". The builds and runs it cites are KVM runs of an earlier tree, not of
this one, so they do not validate it. The change it describes is in this tree; the record stays in progress
until runs of this tree meet its acceptance, the full regression (gVisor's 14,753 cases, the census of 97 workloads with the fuzz, the one-user census of 71, the five runtimes, lock order, the drills), and it is closed again only with those
run IDs.

## Summary

After issues 0184 to 0188 were fixed, the sentry's own regression still differed from native in six clusters:
`mount-probe` (19 lines), Go's `os` package (13 lines), `io-probe` (12 lines), census-one-user (21 lines), gVisor
(568 failing cases against a baseline of 530), plus smaller items. This record is the umbrella: it lists each
difference, the native rule, and where it closed, so that none is lost. Every cluster is closed at the commit,
either by a sibling issue or as a documented known difference; one change (the mode of `/proc/<pid>/ns`) was made
under this record itself. The final regression `w116` passes gVisor's 14,753 cases, the census (97 workloads) with
its fuzz, census-one-user (71) and all five runtimes (commit message).

The original record's front matter still said `status: open`; its work is in the commit.

## Environment

- Branch `feat/sentry` on base `50f1417e`, builds after the fixes of issues 0184 to 0188.
- The x86_64 KVM lab host, a QEMU guest on the switcher kernel; the census image, gVisor's syscall tests and the five
  runtime images. Reference: sandbox-lab's sentry at `68803deb47`.

## Steps to reproduce

1. Run the sentry's regression (`scripts/sentry-regression.sh`, issue 0210): census, census-one-user, gVisor syscall
   tests and the five runtime suites, each diffed against its native baseline.
2. For the `/proc` rights cluster, run the `bwrap` probes as uid 1000, as the census runs them, not only as root.

## Expected behavior

Every compared census line matches native or a known difference of `docs/sentry/census/known-differences.tsv`; the
gVisor and runtime failures are only those the reference shares.

## Actual behavior

The six clusters above. Each difference is listed with its rule under Analysis.

## Logs and evidence

```text
bwrap: open /proc/18/ns/ns failed: Permission denied        (mount-probe, as uid 1000)
/mnt rw,nodev,relatime /                                    (mount-probe; native: /mnt rw,relatime /dev/vda)
ReadDir "." failed: readdirent .: no such file or directory (Go os, and 11 other tests)
```

gVisor: 568 failing cases against a baseline of 530.

## Analysis

| Cluster / probe | Native rule | Sentry before | Closed by (at the commit) |
|---|---|---|---|
| `mount-probe`: `open /proc/18/ns/ns failed: Permission denied` (uid 1000) | `ptrace_may_access(READ_FSCREDS)` compares capability sets only inside one user namespace; otherwise `CAP_SYS_PTRACE` over the target's namespace, which its creator holds | `EACCES` for a child that entered its own user namespace | issue 0191 (`may_read`) |
| mode of `/proc/<pid>/ns` | `dr-x--x--x` (0511), from `proc_ns_dir` | 0555 | this record (Fix below) |
| owner of `/proc/<pid>` and its subdirectories | the task's effective uid/gid (`task_dump_owner`) | root | issue 0191 (`dir_owner`) |
| `ns/time`, `ns/time_for_children` | present | absent | by design: the sentry has no time namespace |
| `/proc/1` | the guest's init | `ENOENT` | by design: process 1 is the sentry's own, outside every view |
| `mount-probe` `/mnt` line: source `/` and an added `nodev` | `/mnt rw,relatime /dev/vda` | `/mnt rw,nodev,relatime /` | source: issue 0202 (a launcher mount shows its type, `ext4`); `nodev` remains and matches the known difference `^/mnt rw,((nosuid,)?nodev,)?relatime (/dev/vda\|ext4)$` |
| Go `os`: `readdirent .` and 11 other tests | a working directory may be deeper than `PATH_MAX`; `chdir` of a relative name resolves against the current directory | the sentry built an absolute path and hit `ENAMETOOLONG`; `TestRemoveAllLongPath` then left the process in a removed directory and poisoned every parallel test | issue 0192 |
| `io-probe` `preadv2 RWF_NOWAIT` | reads 1,000 bytes | `EOPNOTSUPP` | known difference (`io-probe ^preadv2 RWF_NOWAIT: (1000\|EOPNOTSUPP)$`) |
| `io-probe` `fallocate` `COLLAPSE_RANGE` / `INSERT_RANGE` | ok | `EOPNOTSUPP` | known difference |
| `io-probe` `O_TMPFILE`, then `linkat` through `/proc/self/fd/N` | links, size 7 | `EXDEV` | issue 0193 |
| `io-probe` `statx STATX_BTIME` | given | not given | known difference |
| census-one-user (21 lines) | | | not read line by line in the record; passes in the final gate (71 workloads, 43 runs without capability) |
| gVisor (568 failing cases) | | | passes in the final gate (14,753 cases) |
| `path-args`: `open(O_CREAT)` of an existing file on a read-only mount | open without create, or `EROFS` | `EINVAL` (the host's `openat2` refuses a mode without `O_CREAT`) | issue 0196 |
| `dotdot`: `..` out of a lazily mounted tmpfs | | `ENOTDIR` | issues 0193 and 0201 |
| `chroot`: `readlink` inside a chroot | `cwd`, `exe`, `root` shown below the reader's root | the sentry's path | issue 0193 (`below_reader_root`) |
| `callargs`: `capget` with an unknown version | version first, V3 written back, `EINVAL` | `EFAULT` | issue 0202 (probe 1) |
| `bytes`: `FIONREAD` of `/proc/self/status` | `i_size - f_pos` = 0 | 1,329 (the text's length) | issue 0202 (probe 3) |
| `exec-probe`: `fexecve` of a memfd script | `sh /dev/fd/3` opens the descriptor's file | fails | issue 0197 |
| java21 `DirectIOTest` | `mincore` after `O_DIRECT` shows no cached page | every page resident | issue 0203 (`mincore` carried) |
| java21 `SecureDS` (a link in a directory stream not found) | | | no issue names it; java21 passes whole in the final gate. Probably closed by the magic-link and walk fixes of issues 0193 and 0197 (unverified) |
| Go `runtime::TestCgoPprofThread*` | `SIGPROF` to the thread that spends the time | to the process | issue 0203 |
| Go `syscall::TestAmbientCaps` | skips | skips | same in the reference: `capset` refuses `CAP_SYS_TIME` outside the tenant's root set |

Two readings from the record: the first `bwrap` probe ran as root and matched native, and only the uid 1000 run showed
the cross-namespace failure. For the Go `os` cluster, eight `getdents64` shapes and every chdir and exec shape matched
native byte for byte; the cause was a removed working directory left by another test (issue 0192).

## Fix

Under this record, the mode of a process's namespace directory:

- `crates/sentry/sentry-kernel/src/pseudo/trees.rs`, `enum Dir`: `Ns` becomes `Ns(Arc<Process>)`, so that `stat_of`
  can compute the directory's owner (issue 0191). `resolve_task` builds `Dir::Ns(Arc::clone(&p))`; `list` matches
  `Dir::Ns(_)`.
- `pseudo/trees.rs`, `stat_of`, the `Node::Dir` arm: mode 0511 for `Dir::Ns(_)`, 0755 for devpts, 0555 for every other
  directory; owner from `dir_owner` (issue 0191).

Tests:

- `pseudo/trees.test.rs`: `the_namespace_directory_is_its_owners_to_read` (`/<pid>/ns` has mode 0511, `/<pid>` and
  `/<pid>/net` 0555, and `resolve(Tree::Proc, b"/self/ns/net")` still answers `Node::Ns(_)`).

Pitfalls:

- Reproduce a `/proc` rights difference as a non-root user as well; root hides it.
- A failing `readdirent .` with `ENOENT` means the working directory was removed, not that `getdents64` is wrong.

## Proposed next steps

None for this record. The java21 `SecureDS` difference was not traced to a fix (it passes in the final gate), and the
21 census-one-user lines were not read one by one.

## Acceptance criteria

- [x] Every cluster is closed by a sibling issue, the change above, or a known difference.
- [x] The final regression `w116` passes gVisor's 14,753 cases, the census (97 workloads) with fuzz, census-one-user
  (71) and all five runtimes (commit message).

## References

- Issues 0184 to 0188 (fixed before this record), 0191, 0192, 0193, 0196, 0197, 0201, 0202, 0203; issue 0210 (the
  regression's runner).
- Design: `docs/sentry/census/known-differences.tsv`, `docs/sentry/io-and-pseudo-files.md` ("/proc"),
  `docs/sentry/gates.md`.
- Code: `crates/sentry/sentry-kernel/src/pseudo/trees.rs` (`Dir::Ns`, `stat_of`, `resolve_task`, `list`).
