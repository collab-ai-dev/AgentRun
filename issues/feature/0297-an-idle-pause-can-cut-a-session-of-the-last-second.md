---
id: 297
title: "An idle pause can cut a session that opened within the last second"
type: feature
labels: [type/feature, area/node, priority/p3]
status: closed
opened: 2027-01-01
closed: 2027-01-01
milestone: none
resolution: "fixed in de03bac8"
---

## Summary

The node pauses a sandbox that was idle for its time. It learns of open sessions from the beats of the network process, which come once a second.

## Motivation

A client that comes back in the second before the pause gets its connection and loses it at once. It has to connect again, which wakes the sandbox.

## Current behavior

- The own pause asks once more under the sandbox's lock, so the time of the sweep itself is covered.
- The age of the last beat, up to a second, is not.

## Proposed solution

A message of the network channel asks the network process whether the sandbox is still idle, and has it hold new sessions of that sandbox until the answer is used, 5 s at most. Busy, or no answer within a second, means no pause; the next sweep asks again. A pause that a caller asked for never depends on it.

## Alternatives considered

Beat more often: every sandbox of the node pays for it, and the gap only becomes shorter.

## Acceptance criteria

- [x] A session that opens at any moment around an idle pause either prevents it or waits for the resume; a test interleaves both.
- [x] A network process that does not answer delays no other sandbox's pause.

## References

- `docs/lifecycle/pause-resume.md`, section "A node's own pause"
- `crates/runtime/node/src/entry/own_pauses.rs`
