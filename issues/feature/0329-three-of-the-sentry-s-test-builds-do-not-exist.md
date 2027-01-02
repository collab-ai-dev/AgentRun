---
id: 329
title: "Three of the sentry's test builds do not exist: the watchdog probe, the trace of calls, the report of refusals"
type: feature
labels: [type/feature, area/sentry, priority/p3]
status: closed
opened: 2027-01-02
closed: 2027-01-02
milestone: none
resolution: "built: `watchdog-probe`, `trace-calls` and `report-refusals`, each checked in a guest"
---

## Summary

The design names five build features of the sentry for test guests. Only `lock-order` and `report-refused-calls` are there. `watchdog-probe`, `trace-calls` and `report-refusals` are in no `Cargo.toml`.

## Motivation

- The workload `obs-probe` of the census checks the watchdog's finding of a stuck thread, the last words after a fault and the record of a panic only on a build with `watchdog-probe`. No such build could be made, so none of the three was ever checked.
- A program that fails in the sentry alone is compared with its native run call by call. Without `trace-calls` the sentry's side of that comparison does not exist.

## Proposed solution

- `watchdog-probe`: the three calls `0x5e0001` to `0x5e0003`, served where a number without an arm is refused.
- `trace-calls`: a line as a call starts and one as it ends, also for a call that the switcher carried or that the filter of the guest's program decided. No call is answered inside the guest kernel in such a build, else `read` or `getpid` would be missing.
- `report-refusals`: a line for each call that answers `EPERM` or `EACCES`.
- A release build compiles none of it.

## State

Built. On 2027-01-02, in one guest of the switcher kernel on the x86_64 test host (nested KVM): `obs-probe` passes with its 30 verdicts on a build with `watchdog-probe`; in a build with `trace-calls` the 114 calls of a small program have one start and one end each and none is left open; a build with `report-refusals` names the two calls that were refused to a user without rights.

## Acceptance criteria

- [x] Unit tests cover the lines of a served, a refused, a carried and a frequent call, and the three calls of the probe.
- [x] `obs-probe` passes on a build with the probe, with its 30 verdicts.
- [x] A program in a build that traces has one start and one end for its calls.

## References

- `docs/sentry/architecture.md`, `docs/sentry/census-probes-outside.md`
