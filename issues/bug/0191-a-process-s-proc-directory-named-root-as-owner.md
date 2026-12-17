---
id: 191
title: "A process's `/proc` directory named root as owner and refused a reader that shared no user namespace"
type: bug
labels: [type/bug, area/sentry, priority/p2, needs/x86-kvm]
status: closed
opened: 2026-12-17
milestone: S10
closed: 2026-12-17
resolution: "fixed in the commit that adds this file (the read right asks the capability over the target's user namespace; process directories show their effective owner)"
---

## Summary

`bubblewrap --unshare-user` forks a child, the child enters a new user namespace, and the parent then reads the
child's `ns` directory. Run as uid 1000, every read of `/proc/<pid>/ns` answered `EACCES`, and `/proc/<pid>` and its
`ns` showed root as owner. This is how the Codex agent sandboxes itself as an ordinary user, and it failed three census
`bwrap` workloads (issue 0189, cluster 1).

## Environment

Branch `feat/sentry` on base `50f1417e`. The x86_64 KVM lab host, a QEMU guest on the switcher kernel, the census image.

## Steps to reproduce

1. As uid 1000, run a probe of `bubblewrap`'s shape: fork a child that enters a new user namespace.
2. From the parent, open and stat the child's `/proc/<pid>/ns` (the four reads in the table below) and stat
   `/proc/<pid>` for its owner.

## Expected behavior

The kernel's `__ptrace_may_access(task, PTRACE_MODE_READ_FSCREDS)` followed by `cap_ptrace_access_check`, in order:

1. The same thread group: allowed.
2. The caller's fsuid equals the target's uid, euid and suid and its fsgid the three gids, or the caller holds
   `CAP_SYS_PTRACE` over the target's user namespace (`ns_capable`, which the namespace's creator holds). Else deny.
3. If the target's mm is not dumpable, the caller needs `CAP_SYS_PTRACE` over `mm->user_ns`.
4. `cap_ptrace_access_check`: allowed when both share one user namespace and the target's permitted set is within the
   caller's effective set; else allowed with `CAP_SYS_PTRACE` over the target's namespace; else deny (`EACCES` at
   lookup).

Owners follow `task_dump_owner`: the task's euid and egid; a per-process directory of mode exactly 0555 keeps that owner
always, and any other file of a non-dumpable task shows root.

## Actual behavior

| | Native | Before | After |
|---|---|---|---|
| `openat(/proc, "<pid>/ns", O_PATH)` | ok | `EACCES` | ok |
| `openat(/proc, "<pid>/ns", O_RDONLY)` | ok | `EACCES` | ok |
| `open("/proc/<pid>/ns", O_PATH)` | ok | `EACCES` | ok |
| `stat("/proc/<pid>/ns")` | ok | `EACCES` | ok |
| owner of `/proc/<pid>` | 1000 | 0 | 1000 |
| owner of `/proc/<pid>/ns` | 1000 | 0 | 1000 |

## Logs and evidence

```text
bwrap: open /proc/18/ns/ns failed: Permission denied
```

(`bwrap` prints `18/ns` into `open /proc/%s/ns failed`, hence the doubled `ns`.)

## Analysis

- `crates/sentry/sentry-kernel/src/pseudo/proc.rs`, `may_read`, ended with
  `cap || theirs.caps.permitted & !mine.caps.effective == 0`, where `cap = mine.has(CAP_SYS_PTRACE)` asked the
  capability in the initial namespace only. A process that entered its own user namespace has every capability
  permitted and the reader has none effective, so the subset test failed although the reader created that namespace.
  The undumpable test had the same gap: it never asked for the capability over `state.mm_userns`.
- `pseudo/trees.rs`, `stat_of`: the `Node::Dir` arm left uid and gid at zero; the `Node::File` arm gave a process's
  effective IDs even when the process was not dumpable.

The design already stated the namespace-aware rule (`docs/sentry/signals-and-time.md`, "ptrace", row "The read right");
the base tree did not implement it.

## Fix

- `pseudo/proc.rs`, `may_read`: the capability is `mine.capable_over(&theirs.userns, CAP_SYS_PTRACE)`; an undumpable
  target asks `capable_over(&state.mm_userns, ..)`; the permitted-subset test runs only when
  `task::userns::same(&mine.userns, &theirs.userns)`. `Credentials::capable_over` (`task/cred.rs`, already in the base)
  is the kernel's `ns_capable`.
- `pseudo/trees.rs`: new `fn dir_owner(d: &Dir) -> (u32, u32)`, the process's `credentials()` `(euid, egid)` for
  `Dir::Pid`, `Task`, `Fd`, `Fdinfo`, `Ns` and `Net`, and `(0, 0)` for every other directory. `stat_of`'s `Node::Dir`
  arm takes its uid and gid from it (with `Dir::Ns(Arc<Process>)` of issue 0189).
- `pseudo/trees.rs`, `stat_of`, `Node::File` arm: `FileNode::Pid(p, ..) | FileNode::Mem(p)` show `(euid, egid)` when
  `p.state.lock().dumpable`, else `(0, 0)`.
- Companion change: `pseudo/mem.rs`, `ProcMem::with_stat(Option<Stat>)`; `pseudo/trees.rs`, `open` passes
  `stat_of(.., FileNode::Mem(p))`, so an `fstat` of an open `/proc/<pid>/mem` answers the node's stat, owner included,
  not a fixed root 0600.

Tests:

- `pseudo/trees.test.rs`: `a_process_directory_shows_its_owner` (in `io_world`: `/<pid>`, `/<pid>/ns`, `/<pid>/fd` are
  (0,0); after `Credentials::for_spawn(1000, 1000, ..)` they and `/<pid>/status` are (1000,1000); with
  `dumpable = false` the directories stay (1000,1000) and the file becomes (0,0)).
- `the_namespace_directory_is_its_owners_to_read` (issue 0189).

Pitfalls:

- Ask the capability over the target's namespace, never in the first namespace (`Credentials::has`): an ordinary user
  never holds it there, while a namespace's creator holds it over the namespace it owns.

**Departures from Linux, kept deliberately.** `task_dump_owner` gives a non-dumpable task's files to the root of
`mm->user_ns` (`make_kuid(mm->user_ns, 0)`), not global root, and exempts only directories of mode exactly 0555, so in
Linux the `ns` directory (0511) of a non-dumpable task is root-owned too. The commit gives (0,0) to the files and the
effective owner to every process directory, `ns` included. `docs/sentry/io-and-pseudo-files.md` records both as
a known difference ("Known differences"), and its "Modes and owners" now names the `ns` directory's `0511` and the
directories that keep the task's owner.

## Proposed next steps

None: fixed in the commit that adds this file. The two simplifications above stay unless a workload depends on them.

## Acceptance criteria

- [x] The probe's "after" column equals native for all six reads.
- [x] The three census `bwrap` workloads and the Codex agent's `bubblewrap --unshare-user` path pass.

## References

- Issue 0189 (cluster 1, and the `ns` mode change), issue 0198 (Codex's `bubblewrap`).
- Design: `docs/sentry/signals-and-time.md` ("ptrace", row "The read right"), `docs/sentry/io-and-pseudo-files.md`
  ("/proc", "Modes and owners").
- Code: `crates/sentry/sentry-kernel/src/pseudo/proc.rs` (`may_read`), `crates/sentry/sentry-kernel/src/pseudo/trees.rs`
  (`dir_owner`, `stat_of`, `open`), `crates/sentry/sentry-kernel/src/pseudo/mem.rs` (`ProcMem::with_stat`),
  `crates/sentry/sentry-kernel/src/task/cred.rs` (`Credentials::capable_over`).
