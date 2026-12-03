---
id: 16
title: "R3 handoffs move a 1 GiB sparse disk densely (~17 s import against a 20 s stop budget)"
type: performance
labels: [type/performance, area/remote, area/node, priority/p1]
status: in-progress
opened: 2026-12-04
milestone: M8
---

## Summary

In the R3 mobility scenarios, a handoff's closure import moves the sandbox's 1 GiB sparse disk as
if it were dense: every byte crosses the peer transport and is written on the target. The import
takes about 17 s, against a 20 s budget for the stop, so the running and paused migrations miss
their bounds. Being worked on now (agent `regress`).

## Environment

- Commit: `a07e6b0` / `1a7bf44` (`implementation`).
- Host: Apple M3, macOS 26.5.2; acceptance harness with the simulated backend on macOS (two
  nodes on one host). The scoreboards below are all from that backend.

## Workload and method

Acceptance scenarios `r3.migration.running`, `r3.migration.paused` and `r3.evacuation`
(`crates/tools/bench/tests/acceptance/rest.rs`); the sandbox's writable disk is 1 GiB and mostly
holes (reported).

## Measurements

| Case | Measured | Budget | Note |
|---|---|---|---|
| Closure import of the disk on the target | ~17 s | 20 s stop budget | reported |
| `r3.migration.running` | fails at its 40 s bound | "the source empties and the target runs" within 40 s | 8 of 8 runs |
| `r3.migration.paused` | fails at its 40 s bound | "the source lets the paused sandbox go" within 40 s | 2 of 2 runs |
| `r3.evacuation` | 1 pass (19 s), 1 fail at its 35 s bound | "the drained node empties" within 35 s | |

These scoreboards do not separate the disk's share of the time; the ~17 s is the reported import
time. One logged closure import (4 objects) moved about 3 GiB:

```text
agentrun_remote::service: a closure was imported from a peer ... objects=4 bytes=3221226883 fetched_bytes=3221230030
```

## Target

A sparse disk moves only its allocated extents (bytes on the wire and written on the target
proportional to data, not to the disk's size); the R3 migration and evacuation scenarios pass
within their bounds.

## Analysis

Under investigation; not restated here to avoid duplicating the work in progress. Relevant code:
the peer export and closure import of the remote process (`crates/runtime/remote/`) and the node's
handoff (`crates/runtime/node/src/entry/handoff.rs`).

## Proposed next steps

Tracked by the agent working on it; update this issue with the cause and the fix commit.

## Acceptance criteria

- [ ] The import of a 1 GiB disk with little data moves bytes proportional to its data.
- [ ] `r3.migration.running`, `r3.migration.paused` and `r3.evacuation` pass on the simulated
      backend and on Firecracker.

## References

- `crates/tools/bench/tests/acceptance/rest.rs`, `crates/runtime/remote/`,
  `crates/runtime/node/src/entry/handoff.rs`
- `docs/lifecycle/migration.md`, `docs/artifacts/remote-reads.md`, `docs/implementation/acceptance.md` (R3)
