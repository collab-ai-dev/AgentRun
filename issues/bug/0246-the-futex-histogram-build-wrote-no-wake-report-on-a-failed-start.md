---
id: 246
title: "The futex-histogram build wrote no wake report when the start failed"
type: bug
labels: [type/bug, area/sentry, priority/p2]
status: closed
opened: 2026-12-19
milestone: S9
closed: 2026-12-19
resolution: "fixed in the commit that adds this file (the report is written whatever start_sentry answers)"
---

## Summary

In the `futex-histogram` measurement build, `run` in `crates/sentry/sentry/src/linux/start.rs` wrote the
wake-arrival report only when `start_sentry` succeeded, so a failed start left no data. Only that feature build was
affected.

## Environment

- Branch `feat/sentryreview` on main `d64df7e6`.

## Steps to reproduce

1. Build with `--features futex-histogram`; make the start fail.

## Expected behavior

The wake-arrival report is written on success and on failure.

## Actual behavior

No report on failure.

## Logs and evidence

Code reading: `report_wake_arrivals` was called only in the `Ok` arm.

## Analysis

The call sat in the wrong arm.

## Fix

`run` keeps `start_sentry`'s result, calls `report_wake_arrivals`, then matches. Clippy passes with and without the
feature.

## Proposed next steps

None.

## Acceptance criteria

- [x] Builds and lints with and without `futex-histogram`.

## References

- `crates/sentry/sentry/src/linux/start.rs` (`run`, `report_wake_arrivals`)
