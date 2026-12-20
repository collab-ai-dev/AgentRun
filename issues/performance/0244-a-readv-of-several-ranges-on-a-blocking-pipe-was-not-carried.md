---
id: 244
title: "A readv of several ranges on a blocking pipe or FIFO was served by the sentry instead of carried"
type: performance
labels: [type/performance, area/sentry, priority/p0, needs/x86-kvm]
status: in-progress
opened: 2026-12-19
milestone: S9
---

## Summary

A `readv` of two or more filled ranges on a blocking pipe or FIFO was carried to the guest kernel only when the
descriptor was non-blocking. A blocking one was served by the sentry: an extra exit when data was ready and a wait
in the sentry when it was not. Answers were the same; the call cost more. Fixed in this tree.

## Environment

- Branch `feat/sentryreview` on main `d64df7e6`; unit tests on the development host (no KVM, no perf run).

## Workload and method

`io::carry::tests::a_vectored_read_and_write_are_left_to_the_enter`, all six cases plus a FIFO: armed tuples
(number, arguments, pass, least) and the armed flag after every call. Each pipe holds 6 bytes first, so an
uncarried readv fails instead of hanging.

## Measurements

None on KVM yet.

## Target

A multi-range readv of a blocking pipe takes the same exits per call as a single-range read of it.

## Analysis

Located cause: `readv` in `crates/sentry/sentry-kernel/src/io/carry.rs` carried a pipe-like target with several
ranges only when non-blocking, while a single-range read of a blocking pipe is carried with wait pass 0. The carry
table of the design carries readv of two or more ranges as the call itself with the application's array where not
positioned.

## Fix

Pipe and FIFO targets are carried blocking or not; the pass is `wait_pass` (0 blocking, `EAGAIN` non-blocking).
Multi-range `writev` to a blocking pipe stays in the sentry (every byte must be written); positioned calls unchanged.

## Proposed next steps

Measure on the KVM host.

## Acceptance criteria

- [x] The vectored carry test, case 3 (blocking multi-range readv carried as `READV` with pass 0).
- [ ] Perf kit: exits per call of a multi-range readv of a blocking pipe equal a single-range read's.
- [ ] `pipe_latency_4proc` at or below 1.01 against the reference; gVisor's readv tests pass.

## References

- `crates/sentry/sentry-kernel/src/io/carry.rs` (`readv`, `vectored_as_given`, `wait_pass`)
