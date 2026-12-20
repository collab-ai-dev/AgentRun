---
id: 249
title: "Weakened sentry unit tests assert what they asserted again"
type: test-infra
labels: [type/test-infra, area/sentry, priority/p1]
status: closed
opened: 2026-12-19
milestone: S10
closed: 2026-12-19
resolution: "fixed in the commit that adds this file (58 same-named tests restored; every restored assertion passes)"
---

## Summary

On main `d64df7e6`, 58 same-named unit tests of the sentry asserted less than the validated ones: exhaustive
enumerations cut short, errnos compared instead of named, exact counts loosened to lower bounds, the default futex look
replaced by a forced 1 s one, carried calls checked without their pass and least, refusals checked on an easier path.
The assertions are back, beside main's own extra checks.

## What is not validated

Nothing of this record needs KVM: the tests are unit tests.

## Current environment and why it falls short

None; they run on the development host.

## Evidence

- `agentrun-sentry-kernel`: 905 tests pass (888 before this work; the 17 new ones are the K1–K4 and test-host tests
  of issues 0242 to 0245), in the default build and with `--features futex-histogram`. Clippy `-D warnings` is clean
  in both.
- `agentrun-sentry`: 141 of 142 pass; the one failure is the network-namespace loopback test, which needs a privilege
  this host lacks (pre-existing). `agentrun-linux-agent`: 213 pass, 6 ignored drills compile, 2 mount-namespace tests
  fail with `EPERM` here (pre-existing).
- No restored assertion failed against main's code, so no production change was needed for them, except:
  - the futex histogram's record is each thread's own in a test build (production keeps the process-wide record), so
    the exact deltas hold when the futex tests run in parallel under the feature build;
  - the vectored carry test needed the K3 fix (issue 0244).
- `a_wake_during_the_look_makes_no_call` runs with the default 5 µs look; a round whose look ended before the wake
  (a descheduled waiter on a loaded host) is retried, and a round that caught the wake must make no host call.
- The exhaustive path tests run 3,280 and 5,592,404 strings in about 2.3 s together in a debug build.

## Proposed next steps

None.

## Acceptance criteria

- [x] Every row of the fix guide's restored-test tables, sentry-kernel and other crates.
- [x] `cargo test`, `cargo clippy --all-targets -D warnings`, `cargo fmt --check` of the touched crates.

## References

- `crates/sentry/sentry-kernel/src/**/*.test.rs`, `crates/sentry/sentry-kernel/src/futex/histogram.rs`
- `crates/sentry/sentry/src/linux/{copies,mem,results,sys,cpu,pool}.test.rs`
- `crates/guest/linux-agent/src/sentry/mod.test.rs`
