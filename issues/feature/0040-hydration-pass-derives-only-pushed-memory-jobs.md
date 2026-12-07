---
id: 40
title: "The hydration pass derives only the pushed startup checkpoints' memory jobs"
type: feature
labels: [type/feature, area/node, area/remote, priority/p3]
status: closed
opened: 2026-12-06
closed: 2026-12-06
resolution: fixed in c4e055e, 49ec699, 80d9247, 2dfd8ed, a11ebb2, 5f925a2
milestone: M7
---

## Summary

Issue 0039 built the lay-out of pushed startup checkpoints and a hydration pass that fills their memory chains. The pass of
`docs/node/remote-process.md` ("Fills and hydration", "The hydration pass", "Pushed templates", "Hot data") derives more jobs,
and the control process does more around them, none of which is built.

## Current behavior

- The pass derives, since 2026-12-06, each running guest's chains, read for the run's tenant unless
  `hydration.automatic = false`: the memory chain of each attached memory device (`memory-<chain>`) and the disk chain of each
  root device (`rootfs-<document>`, its layers in chain order). It also derives the held pushed checkpoints' jobs at their
  levels, memory first, then disk: each disk chain's head job (`rootfs-head-<document>`, the bootstrap extents the document
  does not carry, warmed and held for 15 minutes) and, at `disk` and `full`, the whole chain
  (`crates/runtime/node/src/entry/hydration.rs`). It derives no job of a startup build that waits, or of a held template target.
- No hot job: the remote process answers hot fills as unserved.
- Since 2026-12-06 the pass sets each stored object's standing (kept, redundant or ordinary) and admits jobs within the
  store's budget (`hydration.max_bytes`). The store is swept to that budget each minute, and the disk guard evicts its
  redundant objects first and its ordinary ones last (`crates/runtime/node/src/hydrated.rs`). The pass reports the fill
  metrics of `docs/operations/metrics.md` (`agentrun_hydration_*`, `agentrun_startup_fill_checkpoints`); the `ready`
  state stays at 0 until a held checkpoint can be ready.
- The queue keeps no places between passes: jobs are walked in derivation order every pass, with no stable sort for
  build jobs (no build waits on a fill yet).
- Since 2026-12-06 the distribution owner of pushed templates pulls each wanted target ahead of its creates, at most 8 at
  once, retrying a failed pull from 5 s doubling to 5 minutes (`crates/runtime/node-api/src/distribution.rs`). A held
  target makes no hydration job, since a pull here decodes all of its images.
- A laid-out checkpoint is not learned as a held manifest. That belongs to peer discovery, which states no inventory at all;
  it moved to issue 0042.
- A held checkpoint is never *ready*: nothing reports its flat forms settled.

## Proposed solution

Grow the pass to the design's derivation order and admission (the store budget, the pins and an eviction's standing), then
build the distribution owner of pushed templates and the jobs of held template targets. Held manifests are issue 0042's.

## Resolution

- `c4e055e`, `49ec699`: each running guest's memory and disk chains are filled for its tenant; `hydration.automatic` and
  `hydration.max_fills` govern the pass.
- `80d9247`: a held pushed checkpoint's disk jobs follow its memory jobs: a head job of the bootstrap extents its document
  does not carry inline, and at `disk` and `full` the whole chain.
- `2dfd8ed`: the hydration totals and the pushed checkpoints by state are metrics.
- `a11ebb2`: the store's budget, the standings a pass sets, the minute's sweep and the disk guard's steps.
- `5f925a2`: the distribution owner of pushed templates.
- What the record still lists moved out: hot data, a held checkpoint's readiness, the queue's kept places and the jobs
  startup builds wait on are issue 0043; held manifests are issue 0042.

## Acceptance criteria

- [x] A running guest's memory chain is filled into the hydration store, unless `hydration.automatic = false`
      (`hydration::tests`; real backend: `r2.hydration.running` on Firecracker, 2026-12-06, where the node that did not build
      the startup checkpoint filled its restored guest's chain whole, 4 objects of 14.2 MB, in 47 ms).
- [x] A running guest's disk chain is filled into the hydration store, unless `hydration.automatic = false`
      (`hydration::tests`; real backend: `r2.hydration.running`, 2026-12-06: the served root's chain, 2 layers of 16.9 KB, in
      1 ms).
- [x] A held template target is pulled and holds its images, and a held startup checkpoint fills its disk jobs at its level.
      A pull here decodes every image of the template, so a held target makes no hydration job, as the design has a template
      whose images are all decoded here (`distribution::tests`, `hydration::tests`; real backend: `r2.startup.distributed`,
      2026-12-06: the node that did not build the checkpoint pulled the pushed template, held in 116 ms, and filled the
      checkpoint's disk chain whole, 2 layers of 16.9 KB in 2 ms. That chain's document carries every bootstrap extent
      inline, so a head job's warm is proved by the unit tests only.)
- [x] The pass admits a job only within the store's budget, and pins what running guests read (`hydration::tests`,
      `hydrated::tests`; real backend: `r2.hydration.running`, 2026-12-06, at `hydration.max_bytes = 1`: the running
      guest's chains filled whole beyond the budget, and once it ended the sweep gave up all 6 objects, 14,177,210 bytes).
- [x] The control process reports the hydration totals and the pushed checkpoints by state (`hydration::tests`,
      `startups::tests`; real backend: `r2.startup.distributed`, 2026-12-06, where the node that did not build the checkpoint
      served `agentrun_hydration_filled_bytes_total` 14,174,550 and `agentrun_startup_fill_checkpoints{state="held"}` 1).

## References

- `docs/node/remote-process.md` ("Fills and hydration", "Pushed templates", "Pushed startup checkpoints", "Held manifests")
- Issue 0039 (the lay-out of pushed startup checkpoints and their memory jobs)
