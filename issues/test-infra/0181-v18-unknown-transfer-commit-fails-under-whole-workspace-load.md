---
id: 181
title: "v18.unknown-transfer-commit fails once under a whole-workspace test run: the migration never held the source's VM"
type: test-infra
labels: [type/test-infra, area/harness, priority/p3]
status: closed
opened: 2026-12-11
closed: 2027-01-02
milestone: none
resolution: "each move waits until the cell knows every node's peer endpoint; 20 of 20 pass on two processors that up to six other programs want"
---

## Summary

On the simulated backend, `v18.unknown-transfer-commit` failed once in `cargo test --workspace --no-fail-fast` on macOS with "the migration never held the source's VM". The same tree passed it in the whole-workspace run before, five times alone and in three runs of the acceptance binary on its own. It looks bound to machine load, like issue 0004.

## What is not validated

Whether a move of the simulated cell still fails to begin where the host is slow.

## Current environment and why it falls short

The scenario runs on the simulated backend alone: its late target execution is a spawn failure that the simulated host injects. A real backend has nothing to add to it.

## Evidence

A node registers before its peer endpoint is open and states it up to a second later. Until then no sandbox moves from the node or to it, so a move that was asked for at once had no candidate and its source was never held. A slow host makes that second likely. Since `be92aa18` (2026-12-23) each move of the harness waits first until the cell knows every node's peer endpoint.

## Proposed next steps

Run the scenario again and again on two processors beside programs that want the same two, which is as slow as a loaded host and loads nobody else's. (A node of one processor has nothing to sell and does not start.)

## Acceptance criteria

- [x] `v18.unknown-transfer-commit` passes ten times in a row on two processors, beside one program for each that wants it too, and ten times beside three for each (2027-01-02).

## References

- Found during the acceptance harness work (scenario runner, kill points, levels, isolation).
- Scenarios: `v18.unknown-transfer-commit` (`crates/tools/bench/tests/acceptance/`).
