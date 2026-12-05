---
id: 5
title: "Three sentry unit tests fail when the x86_64 tests run under Rosetta"
type: bug
labels: [type/bug, area/sentry, platform/x86_64, priority/p3, needs/x86-kvm]
status: closed
opened: 2026-12-04
milestone: M10
closed: 2026-12-05
resolution: fixed in 9172e0d (the tests skip calls a translator lacks; the static PIE load bias the TCG run found)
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

Rerun at `a87116d` in the Lima VM (kernel 7.0.0-44-generic, aarch64), the sentry's lib tests built
for `x86_64-unknown-linux-gnu` and run through Rosetta's binfmt handler:

```
linux::sysfs::tests::the_guests_cpu_tree_lists_and_reads
  panicked at crates/sentry/sentry/src/linux/sysfs.test.rs:22:6: ... Err value: ENOSYS
linux::host::tests::an_execute_only_program_is_checked_through_its_path_descriptor_and_reopened
  panicked at crates/sentry/sentry/src/linux/host.test.rs:78:64: ... Err value: ENOSYS
linux::host::tests::a_program_with_no_execute_right_answers_the_guests_error
  assertion `left == right` failed  left: ENOSYS  right: EACCES
```

All three are `ENOSYS`, none `EACCES`. A small C probe calling `openat2` (437) and `faccessat2`
(439) on the same VM:

```
--- x86_64 (Rosetta)
openat2: -1 Function not implemented
faccessat2: -1 Function not implemented
--- aarch64 (native)
openat2: 3 ok
faccessat2: 0 ok
```

## Analysis

Confirmed: Rosetta's Linux translator implements neither `openat2` nor `faccessat2`, which the
kernel under it serves. The CPU tree test opens its tree with `openat2`; `exec_file` checks the
execute right with `faccessat2(fd, "", X_OK, AT_EACCESS | AT_EMPTY_PATH)` and `exec_reopen` opens
with `openat2`. The second hypothesis (`EACCES` from a translator reading an execute-only binary)
was wrong: no `EACCES` occurs. Nothing points at the sentry.

## Proposed next steps

Run the sentry's unit tests on a native x86_64 Linux host. If they pass, mark the three tests as
not meaningful under translation (detect Rosetta and skip, saying why). If they fail, fix them.

## Acceptance criteria

- [x] The three tests pass on native x86_64 Linux, or their failure there is fixed.
- [x] The test run under Rosetta is either green or skips them with a stated reason.

## References

- `crates/sentry/sentry/src/linux/sysfs.test.rs`, `crates/sentry/sentry/src/linux/host.test.rs`
- `docs/sentry/gates.md`, `docs/sentry/platform.md`
- Issue 0017 (real x86_64 validation)

## Progress

- `sys::unserved_call()` (test-only) names the first of `openat2` and `faccessat2` the host answers
  `ENOSYS`; the three tests skip on it and print why. Every kernel the sentry runs on serves both
  (they date from 5.6 and 5.8; the guest kernel is 6.18), and the sentry cannot start on a host
  without its switcher device anyway, so the skip hides no host the sentry supports. The skip keys
  on the missing call, not on a Rosetta fingerprint.
- Under Rosetta in the Lima VM: `cargo test -p agentrun-sentry --lib --target
  x86_64-unknown-linux-gnu` passes 116 of 116, the three printing `skipped: this host answers
  ENOSYS to `openat2`…`; `cargo clippy -p agentrun-sentry --all-targets --target
  x86_64-unknown-linux-gnu -- -D warnings` is clean.
- The `linux` module builds for x86_64 alone, so the aarch64 VM cannot run the tests natively;
  qemu-user was not installed, as its binfmt handler would displace Rosetta's in the shared VM.

## Resolution

The three tests are sound: on a real x86_64 kernel they pass. The sentry's lib tests, built as a
static position-independent `x86_64-unknown-linux-musl` binary, ran in the TCG x86_64 guest of the
Lima VM (`qemu-system-x86_64 -accel tcg`, the switcher kernel 6.18.48 the sentry's TCG runs use),
where every call goes to the guest's own kernel, not a translator: `the_guests_cpu_tree_lists_and_reads`
and both exec-file tests pass, with no skip (the kernel serves `openat2` and `faccessat2`).

That run found a real bug the Rosetta runs hid (their glibc binary is a dynamic PIE): the sentry's
own image (`linux::frames::read_image`, its base, code ranges and unwind tables for panic and fault
records) took its load bias from `PT_PHDR` and assumed 0 without one. A static
position-independent program has no `PT_PHDR` (a linker writes one only beside an interpreter), and
Rust's musl target links one by default, so the bias was 0 and the first segment a null pointer:
`a_fault_writes_its_frames_with_no_allocation_and_no_lock` and
`a_thread_gets_its_return_addresses_as_image_offsets` aborted the run on `slice::from_raw_parts`'s
precondition. Without `PT_PHDR` the bias now comes from `dl_iterate_phdr` (the entry whose
`dlpi_phdr` is `AT_PHDR`), which glibc and musl both give for a static PIE; it is read once at the
start (`keep_log`), never in a handler. `the_image_reads_its_own_headers` now also checks that the
base holds the ELF magic. One test assumed glibc's frames: under musl the walk goes one frame past
the standard library's `thread_start`, into musl's `start`; it now allows that one frame.

Runs at the fix:
- TCG x86_64 guest, kernel 6.18.48, static-PIE musl: `agentrun-sentry` lib, 116 of 116.
- Rosetta in the Lima VM, glibc: 116 of 116, the three skipping with their reason.
- `cargo clippy -p agentrun-sentry --all-targets -- -D warnings` for `x86_64-unknown-linux-gnu`
  and `x86_64-unknown-linux-musl`: clean.

