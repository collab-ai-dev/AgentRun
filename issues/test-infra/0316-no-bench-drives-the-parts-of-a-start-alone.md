---
id: 316
title: "No bench drives the parts of a start alone: the slot stock, the process stock, the read engine, the memory path, the disk layouts"
type: test-infra
labels: [type/test-infra, area/node, area/vmm, priority/p2]
status: open
opened: 2027-01-01
milestone: none
---

## Summary

The benches start nodes and guests. None drives one part of a start by itself, so the constants of the stocks and caches rest on another host's numbers, and a part that became slower shows only as a slower start.

## Motivation

The refill's width, the stocks' marks, the bytes read at once and the frames kept were chosen, not measured here. A guest's start has a dozen parts of a few milliseconds each; ten small losses pass every gate.

## Current behavior

- `agentrun-bench-start-parts` (`crates/tools/bench/src/start_parts`) has the five parts: `slots`, `processes`, `reads`, `memory` and `disks`. On a host of 12 CPUs each ends in under ten seconds with its defaults, in a build without optimization too.
- The stocks' defaults are not judged with it: that takes a release build on a host that runs nothing else.
- The bench of whole guests has a level that turns a population over (`churn`), one that restores a checkpoint, and one with an open loop of arrivals. No level drains the process stock on purpose, writes to a disk during a burst, or says whether images were decoded or served.

## Proposed solution

One binary with a subcommand for each part, no guest in any of them: `slots` (build, take, recycle and sweep, with and without a second user of the link lock), `processes` (spawn, leaves, a drained stock), `reads` (the read engine over a local store with a set delay), `memory` (readers that touch a presented chain, checked against its bytes), `disks` (layout, import, attach, decode, with one thread and with helpers). Each writes the report that `scripts/bench-compare.py` reads, and has a short form of some seconds.

## Alternatives considered

- Timing whole starts more often: the spread of a start is larger than the losses in question.

## Acceptance criteria

- [x] Each subcommand runs in under a minute with its short form, on a host of 12 CPUs.
- [ ] The slot stock's and the process stock's defaults are judged with it, and the result stands beside the constants.
- [x] The memory path's subcommand compares every byte it reads.

## References

- `scripts/bench-compare.py`: turns of two builds and their verdict.
- `docs/implementation/benchmarks.md`: the list of benches.
