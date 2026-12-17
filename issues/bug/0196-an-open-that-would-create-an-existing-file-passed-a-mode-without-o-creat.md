---
id: 196
title: "An open that would create a file that was there passed a mode the kernel refuses without `O_CREAT`"
type: bug
labels: [type/bug, area/sentry, priority/p2, needs/x86-kvm]
status: closed
opened: 2026-12-17
milestone: S10
closed: 2026-12-17
resolution: "fixed in the commit that adds this file (the host's open passes a mode only with O_CREAT or O_TMPFILE)"
---

## Summary

An `O_RDONLY | O_CREAT` open of an existing file below a read-only bind answered `EINVAL` under the sentry; native
opens it. `flock(1)` and many lock helpers open their lock file this way. The census's `view-matrix-probe`
differed in 64 lines, group `openat-creat-old`.

## Environment

- Branch `feat/sentry` on base `50f1417e`; the regression's builds.
- The x86_64 KVM lab host, a QEMU guest with the switcher kernel (revision 30); native Linux and the reference
  sentry (sandbox-lab's at `68803deb47`) in the same guest.

## Steps to reproduce

1. Run the census's `view-matrix-probe` (group `openat-creat-old`).
2. Or a probe of `O_RDONLY | O_CREAT` below a read-only bind, of an existing name and of a new one.

## Expected behavior

- In Linux `do_open`, an existing name with `O_CREAT` and no `O_EXCL` asks no write access of the mount (only a
  create needs `mnt_want_write`), so a read-only mount opens it; a new name answers `EROFS`.
- The mode goes to `openat2` only when the flags create a file (`O_CREAT`, or the `O_TMPFILE` bit
  `__O_TMPFILE = 0o20000000`), and 0 otherwise: what `openat` does with an unused mode.

## Actual behavior

| `O_RDONLY` with `O_CREAT` on a read-only bind | Native | The sentry, before |
|---|---|---|
| an existing file | opens | `EINVAL` |
| a new name | `EROFS` | `EROFS` |

## Logs and evidence

64 lines of `view-matrix-probe`, group `openat-creat-old`.

## Analysis

On an existing name the sentry's `read_only_checks` drops `O_CREAT | O_EXCL` (a create that only reads), and
`open_target` strips them from the guest flags, but `open_path_as` had already computed a non-zero `mode` (masked
by umask) for the create and passed it on. The Linux host's `open_at` uses `openat2`, whose `build_open_flags`
refuses a non-zero `how.mode` without `O_CREAT` or `__O_TMPFILE` (`EINVAL`); `openat` would ignore it.

## Fix

1. `crates/sentry/sentry/src/linux/host.rs`: new `open_mode(flags, mode) -> u32`, which keeps the mode only when
   `flags & (O_CREAT | 0o20_000_000) != 0`. `HostFs::open_at` applies it before both the by-page `open_statx`
   (`OpenHow.mode`) and the `openat2` fallback.

Tests:

- `linux::host::tests::an_open_passes_a_mode_only_when_it_creates` (new, `linux/host.test.rs`): `O_RDONLY` and
  `O_WRONLY` give 0; `O_CREAT` and `O_TMPFILE | O_RDWR` keep the mode.
- `fs::mount::tests::an_open_that_would_create_a_file_that_is_there_below_a_read_only_bind` (new, in
  `agentrun-sentry-kernel`): on a read-only bind remount of `/src` at `/mnt`, `O_RDONLY | O_CREAT` of `/mnt/f`
  opens and of `/mnt/none` answers `EROFS`. The test host does not mimic `openat2`'s `EINVAL`, so this test holds
  the open's answers and the host unit test holds the rule.

Pitfalls: None recorded.

## Proposed next steps

None: fixed.

## Acceptance criteria

- [x] The 64 lines of `openat-creat-old` match native.
- [x] With them, the view matrix differs from native in exactly the 94 lines in which the reference sentry
  differs.

## References

- Code: `crates/sentry/sentry/src/linux/host.rs` (`open_mode`, `HostFs::open_at`),
  `crates/sentry/sentry-kernel/src/fs/open.rs` (`open_path_as`, `read_only_checks`, `open_target`).
- Design: `docs/sentry/files-and-paths.md` ("Opens", "openat2"), `docs/sentry/census-probes-mount-rules.md`
  ("view-matrix-probe").
- Related: issue 0197 (the `procfd` rows of the same matrix).
