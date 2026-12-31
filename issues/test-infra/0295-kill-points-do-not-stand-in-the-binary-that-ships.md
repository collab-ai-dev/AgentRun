---
id: 295
title: "The scenarios that stop a node at a chosen step do not run on the binary that ships"
type: test-infra
labels: [type/test-infra, area/harness, priority/p3]
status: open
opened: 2026-12-31
milestone: none
---

## Summary

A kill point is a breakpoint on the symbol of its function. The release build has no symbols, so these scenarios are refused on it (issue 0137) and run on another build.

## Motivation

Whether the optimized code writes its records in the order that the other build does is not tested. A process can be killed at a point and not held there, so two processes that meet at one point have no scenario.

## Current behavior

`NEEDS_KILL_POINTS` (`crates/tools/bench/tests/acceptance/real.rs`) names the refusal.
- The optimizer keeps every kill point as a function of its own: each has its name in its body, so two of them are not folded into one (`crates/runtime/node/src/kp.rs`).

## Proposed solution

Keep the build with its symbols beside each release binary that is stripped of them, under the same build identity. The harness takes the addresses from the first, checks the identity of the running file and sets the breakpoint there. Then a second means: hold the process, let the other act, and let it go on.

## Alternatives considered

Ship the symbols: the binary grows several times, and a guest's host has no use for them.

## Acceptance criteria

- [ ] The scenarios that are refused today run on the release binary.
- [ ] One scenario holds the remote process between the start of a device and its record while the control process restarts.

## References

- `docs/implementation/fault-injection.md`
- Related: issue 0137, issue 0150
