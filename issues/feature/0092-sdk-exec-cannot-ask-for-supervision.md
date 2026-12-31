---
id: 92
title: "The Rust SDK's exec cannot ask for a supervision: the wire request always sends supervision: None"
type: feature
labels: [type/feature, area/harness, area/guest, priority/p3]
status: in-progress
opened: 2026-12-11
milestone: M8
---

## Summary

The guest wire lets an execute carry a supervision (liveness and restart policy), and the agent implements it. The Rust SDK's exec has no way to ask for one: `ExecRequest` in `sdks/rust/src/data_plane/wire.rs` has no supervision field, and its conversion to the wire request always writes `supervision: None`. So no client of the SDK, the acceptance harness included, can start a supervised command. This blocks the supervision step of `further.03-guest-health`.

## Motivation

The design describes the capability and a scenario or a release depends on it; without it the node or cell behaves as the title says.

## Current behavior

The Rust SDK's `ExecRequest` carries a supervision, `agentrun sandbox exec` has `--name`, `--restart` and `--liveness`, and `further.03-guest-health` and both drills of guest health start supervised commands. None of the three ran on a real backend yet.

## Proposed solution

Build the missing parts the summary lists, each with unit tests, and run the scenario that names this issue on a real backend.

## Alternatives considered

None.

## Acceptance criteria

- [ ] `further.03-guest-health` runs on a real backend without a fault naming issue 0092.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the acceptance harness work (scenario runner, kill points, levels, isolation).
- Scenarios: `further.03-guest-health` (`crates/tools/bench/tests/acceptance/`).
