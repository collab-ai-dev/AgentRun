---
id: 306
title: "The control process learns that the remote process ended from its connection alone, and has no state for one of another version"
type: feature
labels: [type/feature, area/node, priority/p3]
status: closed
opened: 2027-01-01
closed: 2027-01-01
milestone: none
resolution: "fixed in 89346f91"
---

## Summary

The control process judges the remote process by one held watch: a beat each half second, and the end of the connection.

## Motivation

A descriptor that a child or a stopped thread still holds keeps the connection open past the end of the process. The end is then seen after the missed beats, 5 s later, while guests wait for their reads. A process of another version reads as "down" to an operator who sees it run.

## Current behavior

- `Health` (`crates/runtime/node/src/subsystems/health.rs`) has no value for a version that differs.
- Nothing watches the process itself.

## Proposed solution

Read the peer's process from the connection, watch its pidfd beside those of the VMMs, and set `Down` at its end. Give `Health` a value for a refused version, with both versions, and show it in the node's status.

## Alternatives considered

A shorter bound on the beats: a host under load would then lose healthy processes.

## Acceptance criteria

- [x] A remote process that is killed while a child holds its socket is `Down` within 100 ms.
- [x] A remote process of another version is told apart from one that is down.

## References

- `docs/node/remote-process.md`
