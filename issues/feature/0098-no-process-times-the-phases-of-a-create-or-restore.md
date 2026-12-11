---
id: 98
title: "No process times the phases of a create or a restore: no phase or operation histograms and no perf lines, so a slow restore cannot be split"
type: feature
labels: [type/feature, area/guest, area/node, priority/p1]
status: closed
opened: 2026-12-11
milestone: M8
closed: 2026-12-11
resolution: "fixed in d2ad904, d359861, 1d80f89 and 6f96e92"
---

## Summary

The design has every lifecycle phase timed: `agentrun_phase_duration_seconds{phase}` and `agentrun_operation_duration_seconds{operation}`, plus one `perf=debug` line per create and restore with its timed parts. `crates/common/telemetry/src/phase.rs` builds both, but no process creates a `PhaseMetrics`, so neither exists on a node. The latency levels of 2026-12-10 show restores 32 to 57 % slower than sandbox-lab's on the same host. Without the phases, nothing tells which part of a restore costs the difference.

## Motivation

The design describes the capability and a scenario or a release depends on it; without it the node or cell behaves as the title says.

## Current behavior

No process times the phases of a create or a restore: no phase or operation histograms and no perf lines, so a slow restore cannot be split.

## Proposed solution

Built: fixed in d2ad904, d359861, 1d80f89 and 6f96e92.

## Alternatives considered

None.

## Acceptance criteria

- [x] Fixed in d2ad904, d359861, 1d80f89 and 6f96e92.

## References

- Found during the latency and density work on restores and pools.
- Fix: `d2ad904`, `d359861`, `1d80f89`, `6f96e92`.
