---
id: 285
title: "Only a publication encodes the memory of a held handoff capture; no worker does, and nothing counts what is owed"
type: feature
labels: [type/feature, area/node, priority/p3]
status: closed
opened: 2026-12-31
closed: 2027-01-01
milestone: none
resolution: "fixed in a3516596"
---

## Summary

The design gives the encode of a held capture's memory to the first of four callers, one of them a worker of the node that starts after the capture commits, tries again after a failure and takes up every pending row at the node's start. The code has no such worker: the publication of the checkpoint encodes, and nobody else.

## Motivation

A capture whose publication does not come, or is refused for another reason, keeps its pending row and the parent chain's objects until the sandbox ends or goes on. An operator cannot see how many rows wait, how long the oldest has waited, or that one is tried no more.

## Current behavior

`owe_stop` (`crates/runtime/node/src/entry/rounds.rs`) writes the row when a running handoff's stop ends over its rounds. `over_rounds_plan` (`crates/runtime/node/src/entry/publish.rs`) encodes when the publication's order is built; a failure refuses the publication, whose own schedule tries again. `Engine::settle_memory_encode` (`crates/runtime/node/src/entry/encode.rs`) selects and installs a result as the design says, and only tests call it. The design's page named three gauges of the rows that no code had (`agentrun_memory_encode_pending`, `agentrun_memory_encode_given_up`, `agentrun_memory_encode_oldest_pending_seconds`).

## Proposed solution

One keeper of the node reads the pending rows at its start and after each commit of one, settles each through `settle_memory_encode` with the publisher's encoder, and waits between tries as the design states. It sets the three gauges from the rows it holds, so that no scrape reads the store.

## Alternatives considered

Take the worker out of the design: a held capture is published in the same operation, so the publication's schedule may be enough. Then the row has one reader, and the singleflight and the selected result guard nothing.

## Acceptance criteria

- [x] It is decided whether the worker or the page goes: the worker is built.
- [x] With the worker: a pending row left by a stopped node is settled after its start with no publication asked for, and the three gauges state the rows.

## References

- `docs/artifacts/encode.md`, sections "Who runs the encode" and "Failures"
- `crates/runtime/node/src/entry/encode.rs`
