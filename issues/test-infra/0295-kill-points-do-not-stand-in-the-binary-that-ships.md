---
id: 295
title: "The scenarios that stop a node at a chosen step do not run on the binary that ships"
type: test-infra
labels: [type/test-infra, area/harness, priority/p3]
status: closed
opened: 2026-12-31
closed: 2027-01-02
milestone: none
resolution: "the kill points run on the program built with the release profile, whose symbols stand in a file beside it, and a scenario holds the remote process between a device's start and its record"
---

## Summary

A kill point is a breakpoint on the symbol of its function. The release build has no symbols, so these scenarios were refused on it (issue 0137) and ran on another build.

## Motivation

Whether the optimized code writes its records in the order that the other build does is not tested. A process can be killed at a point and not held there, so two processes that meet at one point have no scenario.

## Current behavior

- `scripts/keep-symbols.sh` moves the symbols of a release program into a file beside it. Both have the build ID of one link.
- The harness takes the kill points' functions from that file, or from the program where it carries them (`symbols_of`, `crates/tools/bench/tests/acceptance/real.rs`). With neither, the scenarios are reported as `needs-symbols`.
- `Hold` in the same file stops a process at a function and lets it go on. The scenario `further.35-held-at-a-device-start` holds the remote process with it.
- On Firecracker the twelve scenarios `r1.restart.*` that stop the control process passed over a release program that was split (built without link-time optimisation), on 2027-01-01.
- The optimizer keeps every kill point as a function of its own: each has its name in its body, so two of them are not folded into one (`crates/runtime/node/src/kp.rs`, `crates/runtime/remote/src/kp.rs`).

## Proposed solution

Run them on a host with KVM, over a release program that was split.

## Alternatives considered

Ship the symbols: the binary grows several times, and a guest's host has no use for them.

## Acceptance criteria

- [x] The scenarios that are refused today run on the release binary.
- [x] One scenario holds the remote process between the start of a device and its record while the control process restarts.

## References

- `docs/implementation/fault-injection.md`
- Related: issue 0137, issue 0150
