---
id: 250
title: "Behaviour main changed is pinned against Linux"
type: test-infra
labels: [type/test-infra, area/sentry, priority/p1]
status: closed
opened: 2026-12-19
milestone: S10
closed: 2026-12-19
resolution: "fixed in the commit that adds this file (16 tests; three answers brought to Linux, one change reverted)"
---

## Summary

Main `d64df7e6` changed fifteen behaviours of the sentry with no test saying which answer is right. Each is now
judged by native Linux (probes run on an x86_64 Linux 6.1 host, or the kernel's code where a probe needed a privilege
the host lacks) and pinned by a unit test.

## What is not validated

gVisor's tests and the census have not run on these changes (no KVM here).

## Current environment and why it falls short

Unit tests and native probes only.

## Evidence

Kept as main has them, each with a test: `/proc/<pid>/exe` holds the whole view path and strips it at readlink;
`..`, a trailing `/` and a chroot root resolve through the cwd or dirfd anchor (a renamed and a covered directory);
the run lookup before `..` under `RESOLVE_BENEATH`/`RESOLVE_NO_XDEV` and below a magic link falls back at a link, a
mount or a refusal; replacing a descriptor table ends the old table only with its last sharer; the scheduling clock
by pid reads the precise run time; a continue and a stop that land while the taker waits for the lock hold the
process; F_GETLK and F_GETOWN_EX answers land at the thread's return; a receive keeps the part that landed; a CPU clock
id reads its low 32 bits.

Brought to Linux:

- Magic links (`exe`, `ns/*`, `fd/N`) answer lstat with size 0; they answered their target's length.
- getdents64 with a count above `INT_MAX` acts as a count of 0, as Linux's `int` count does: `EINVAL` while an entry is
  left, 0 at the end (main answered `EINVAL` even at the end); the carried call is armed with 0.
- setxattr, removexattr and listxattr through `/proc/<pid>/fd/N` act on the descriptor's own file, as getxattr does,
  so that file's mount decides `EROFS`, not `/proc`'s.

Reverted to the validated form: the trailing-`/` fast path falls through to the walk on an error of the view; main
answered the view's `ENOTDIR` where a link had replaced a bind's parent and Linux follows the link.

A blocking flock asks again until it gets the lock or a signal ends it (Linux: `EINTR` without `SA_RESTART`).

Cost rows, not behaviour: `sentry_memcpy` tests 16, then 32, 64 and 512 again, as validated (main tested 64 first, so
a copy of 32 bytes or less took one more compare; `sentry_memmove` sends every short or forward copy there); main's
order comes back only with an instruction-count gain on null_call, null_call_4proc and the small-copy cases, measured
with issues 0204 and 0216. An mprotect across several mappings stays as main has it and is watched in the perf
comparison.

## Proposed next steps

Issues 0251 (recorded as a known difference) and 0252 (fixed) hold the two differences found on the way.

## Acceptance criteria

- [x] One test per row; `cargo test -p agentrun-sentry-kernel` 921 passed; clippy and fmt clean.
- [x] The design pages state the kept behaviour; differences from Linux are in their Known-differences tables.

## References

- `crates/sentry/sentry-kernel/src/fs/path.rs`, `fs/xattr.rs`, `fs/meta.rs`, `io/carry.rs`, `io/fcntl.rs`,
  `pseudo/trees.rs` and their tests
- `docs/sentry/files-and-paths.md`, `io-and-pseudo-files.md`, `platform.md`, `system-calls.md`,
  `network-and-ipc.md`, `signals-and-time.md`
