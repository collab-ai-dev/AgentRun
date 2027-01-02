---
id: 317
title: "No test ends the node in the middle of its network's work"
type: test-infra
labels: [type/test-infra, area/node, priority/p2]
status: closed
opened: 2027-01-01
closed: 2027-01-01
milestone: none
resolution: "fixed in 83e30c6e"
---

## Summary

The engine is stopped at each of its kill points and recovers in a model test. The network has no kill point: no test ends the control process within the build of a slot, a recycle, a sweep, or the writing of the slot record.

## Motivation

A node is killed by its supervisor, by an operator or by the kernel, and then takes its hub over with what a half-done step left. Each such state is one that a test wrote by hand, or none.

## Current behavior

- The kill points of `crates/runtime/node/src/kp.rs` are private to that crate. `crates/runtime/daemon` and `crates/runtime/net` name none.
- The engine's model test has a network that is a fake without slots.
- `crates/runtime/daemon/src/native/killed.test.rs` kills the control process after each change that its network's work makes over the fake kernel, one after the other: builds, recycles, destroys, gates, seals, the purge, sweeps, and the record of a stop. The next process has to hold each run on the slot its row names, give every TAP to one slot, and leave the elements a fresh start would write. A second kill follows over what the first left.
- `crates/runtime/daemon/src/native/killed_hub.test.rs` makes a few of the same kills over the real kernel: a hub, its TAPs and its tables in a network namespace of the test's own, as root. `crates/runtime/net/tests/hub_start.rs` makes some half-built hubs there by hand.

## Proposed solution

Nothing is left. No hook in the product was needed: a kernel that stops after a number of changes stands before the real one.

## Alternatives considered

- Killing a real node at random times: the drills do so, and meet a point that is some microseconds wide by chance only.

## Acceptance criteria

- [x] Every kill point of the network is met by a test, and the list of kill points says by which.
- [x] After each one, the takeover ends with a consistent book on the fake kernel.
- [x] A chosen few do so on the real kernel too.

## References

- `crates/runtime/daemon/src/native/testkit.test.rs`: the fake kernel.
- `docs/implementation/fault-injection.md`: the kill points.
