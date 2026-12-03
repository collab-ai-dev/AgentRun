---
id: 5
title: "Three sentry unit tests fail when the x86_64 tests run under Rosetta"
type: bug
labels: [type/bug, area/sentry, platform/x86_64, priority/p3, needs/x86-kvm]
status: open
opened: 2026-12-04
milestone: M10
---

## Summary

The sentry is x86_64 Linux code. On this Mac its unit tests run as x86_64 Linux binaries inside the
aarch64 Lima VM, translated by Rosetta. Three tests fail there:

- `linux::sysfs::tests::the_guests_cpu_tree_lists_and_reads` (`crates/sentry/sentry/src/linux/sysfs.test.rs`)
- the two exec-file tests of `crates/sentry/sentry/src/linux/host.test.rs`,
  `an_execute_only_program_is_checked_through_its_path_descriptor_and_reopened` and
  `a_program_with_no_execute_right_answers_the_guests_error`, failing with `EACCES` and `ENOSYS`.

They are likely effects of the translator, not sentry bugs. That needs a native x86_64 host to
confirm.

## Environment

- Commit: `3d29940` and later.
- Host: Apple M3, macOS 26.5.2; Lima VM `agentrun` (aarch64) running x86_64 test binaries through
  Rosetta's binfmt handler.
- The sentry's macOS logic tests pass (758 tests in the reported runs).

## Steps to reproduce

1. In the Lima VM, build the sentry's tests for `x86_64-unknown-linux-gnu` or `-musl`.
2. Run them; the three tests above fail.

## Expected behavior

All sentry unit tests pass on Linux x86_64.

## Actual behavior

The three tests fail; the reported errors are `EACCES` and `ENOSYS`.

## Logs and evidence

Reported by the agent that ran the x86_64 tests; the exact outputs were not kept. Rerun with
`--nocapture` and paste the assertion messages here.

## Analysis

Hypotheses, not confirmed:

- The CPU tree test opens `/sys/devices/system/cpu` with a raw `openat2` call; a translator that
  does not implement `openat2` answers `ENOSYS`.
- The exec tests make an execute-only (`0o111`) program and check it through an `O_PATH`
  descriptor, then reopen it; a translator that must read a binary to run it can answer `EACCES`
  where the kernel would not.

## Proposed next steps

Run the sentry's unit tests on a native x86_64 Linux host. If they pass, mark the three tests as
not meaningful under translation (detect Rosetta and skip, saying why). If they fail, fix them.

## Acceptance criteria

- [ ] The three tests pass on native x86_64 Linux, or their failure there is fixed.
- [ ] The test run under Rosetta is either green or skips them with a stated reason.

## References

- `crates/sentry/sentry/src/linux/sysfs.test.rs`, `crates/sentry/sentry/src/linux/host.test.rs`
- `docs/sentry/gates.md`, `docs/sentry/platform.md`
- Issue 0017 (real x86_64 validation)
