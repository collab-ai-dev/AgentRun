---
id: 222
title: "A carried fstat never counted toward the switcher's file slot"
type: performance
labels: [type/performance, area/sentry, priority/p0, needs/x86-kvm]
status: in-progress
opened: 2026-12-19
milestone: S9
---

## Summary

`sys_fstat` tried the carry first and returned before `at_file_call`, so an fstat counted only when it was not
carried, which is almost never outside a child user namespace. A file without a slot from its open (inherited, or
opened before the table took its pages) that is only fstat'ed never got a switcher answer, and every call took the
round trip. Fixed in this tree.

## Environment

- Branch `feat/sentryreview` on main `d64df7e6`; unit tests on the development host (no KVM, no perf run).

## Workload and method

`fs::slots::tests::a_carried_fstat_counts_toward_the_slot_of_a_file_that_had_none_at_its_open`,
`an_o_path_fstat_never_counts`, `reads_and_fstats_count_toward_the_same_8th_call`.

## Measurements

None on KVM yet.

## Target

`call_fstat_file` not above 1.03 against the reference, with no exits per call in steady state.

## Analysis

Located cause: the order in `sys_fstat` (`crates/sentry/sentry-kernel/src/fs/meta.rs`). The slot rule counts a
served `read`, `pread64`, `lseek` or `fstat`; the 8th call asks for the slot.

## Fix

`at_file_call` runs before the carry decision, so fstat counts whether or not it is carried. The fast path adds no
lock or atomic write.

## Proposed next steps

Measure `call_fstat_file` and `fstat` on the KVM host.

## Acceptance criteria

- [x] The three unit tests above.
- [ ] `call_fstat_file` at or below 1.03 with no exits per call in steady state (perf trace).

## References

- `crates/sentry/sentry-kernel/src/fs/meta.rs` (`sys_fstat`), `fs/slots.rs` (`at_file_call`, `direct_turn`)
