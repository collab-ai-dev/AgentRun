---
id: 317
title: "No test ends the node in the middle of its network's work"
type: test-infra
labels: [type/test-infra, area/node, priority/p2]
status: open
opened: 2027-01-01
milestone: none
---

## Summary

The engine is stopped at each of its kill points and recovers in a model test. The network has no kill point: no test ends the control process within the build of a slot, a recycle, a sweep, or the writing of the slot record.

## Motivation

A node is killed by its supervisor, by an operator or by the kernel, and then takes its hub over with what a half-done step left. Each such state is one that a test wrote by hand, or none.

## Current behavior

- The kill points of `crates/runtime/node/src/kp.rs` are private to that crate. `crates/runtime/daemon` and `crates/runtime/net` name none.
- The model test's network is a fake without slots.
- The takeovers of `crates/runtime/daemon/src/native/slots.test.rs` begin with records that the test wrote, and `crates/runtime/net/tests/hub_start.rs` makes some half-built hubs with the real kernel.

## Proposed solution

Kill points in a crate that both can use, placed in the slot book between each kernel call and the change of the book, and in the writer of the record. A model test over the daemon's fake kernel ends the process at each point, starts it again and compares: no slot belongs to two runs, no TAP without an owner, no mark is given out twice, and the stock fills.

## Alternatives considered

- Killing a real node at random times: the drills do so, and meet a point that is some microseconds wide by chance only.

## Acceptance criteria

- [ ] Every kill point of the network is met by a test, and the list of kill points says by which.
- [ ] After each one, the takeover ends with a consistent book on the fake kernel, and a chosen few also on the real one.

## References

- `crates/runtime/daemon/src/native/testkit.test.rs`: the fake kernel.
- `docs/implementation/fault-injection.md`: the kill points.
