---
id: 43
title: "Hydration's hot data, a held checkpoint's readiness and the queue's kept places are not built"
type: feature
labels: [type/feature, area/node, area/remote, priority/p3]
status: open
opened: 2026-12-06
milestone: M7
---

## Summary

Issue 0040 built the hydration pass's memory and disk jobs, its budget and sweep, its metrics and the distribution owner of
pushed templates. `docs/node/remote-process.md` ("The hydration pass", "Pushed startup checkpoints", "Hot data") describes
more around the pass, and none of it is built.

## Current behavior

- No hot job. A template distributed `hot` gets only its head jobs: the remote process answers hot fills as unserved, and the
  control process keeps no ledger of hot entries (`hydration.hot_budget_bytes`, `hydration.hot_cap_bytes`,
  `hydration.hot_idle_days`, the hour a lost entry waits, the ten minutes an underived one stays).
- A held startup checkpoint is never *ready*. Nothing reports its flat forms settled, so
  `agentrun_startup_fill_checkpoints{state="ready"}` stays at 0 and no ask learns that a checkpoint is ready on this node.
- The queue keeps no places between passes. Jobs are walked in derivation order every pass: no waiting job keeps its place,
  no sandbox that just started goes first, and a hot start does not batch its passes.
- The pass derives no job a startup build waits on. Builds on this node read a template's images decoded by its pull, so none
  waits yet, but a build that asks for a fill is neither answered held nor failed for missing more than the budget.

## Proposed solution

Build the remote process's hot fill (the prefix of a disk chain's read record and a memory chain's playback plan, cut at
`hydration.hot_cap_bytes`, warmed into the sparse cache) and the control process's hot ledger first. Then report a held
checkpoint's readiness and keep the queue's places.

## Acceptance criteria

- [ ] A checkpoint distributed `hot` warms its disk record's blocks and its memory playback plan into the sparse cache,
      within `hydration.hot_budget_bytes`, and a restore of it reads them from the cache.
- [ ] A held checkpoint whose flat forms are settled is reported *ready*.
- [ ] A waiting job keeps its place across passes, and the jobs of a sandbox that just started go first.

## References

- `docs/node/remote-process.md` ("The hydration pass", "Pushed startup checkpoints", "Hot data")
- Issue 0040 (the hydration pass's jobs, budget, metrics and the distribution owner)
