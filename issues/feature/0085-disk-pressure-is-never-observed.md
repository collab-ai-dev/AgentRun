---
id: 85
title: "Disk pressure is never observed: the guard's readings set no pressure level, nothing refuses `disk_full` at a watermark, no paused relief runs, and no `agentrun_disk_*` metric exists"
type: feature
labels: [type/feature, area/harness, area/guest, area/node, priority/p2]
status: closed
opened: 2026-12-11
milestone: M8
closed: 2026-12-11
resolution: "fixed in 3d071f0; paused relief on a managed node continues in 0154"
---

## Summary

The design gives a node four disk pressure levels set by its filesystems' readings after eviction (`capacity.disk.evict_above` 0.85, `high_above` 0.90, `refuse_above` 0.95, left 0.02 below). Each level refuses what it names: at high, best-effort starts are refused; at critical, every admission that adds bytes is refused as `disk_full` (`root_full` for one delta root). A managed node also runs paused relief, and the node exports `agentrun_disk_*` metrics. The code builds the level model and the eviction of refetchable bytes, but never connects them. No disk reading reaches the pressure level, so a node whose data filesystem fills keeps admitting until an operation fails on `ENOSPC`. This blocks the acceptance scenario `further.01-disk-pressure-bands`.

## Motivation

The design describes the capability and a scenario or a release depends on it; without it the node or cell behaves as the title says.

## Current behavior

Disk pressure is never observed: the guard's readings set no pressure level, nothing refuses `disk_full` at a watermark, no paused relief runs, and no `agentrun_disk_*` metric exists.

## Proposed solution

Built: fixed in 3d071f0; paused relief on a managed node continues in 0154.

## Alternatives considered

None.

## Acceptance criteria

- [x] Fixed in 3d071f0; paused relief on a managed node continues in 0154.

## References

- Found during the node disk, capture and memory work.
- Scenarios: `further.01-disk-pressure-bands` (`crates/tools/bench/tests/acceptance/`).
- Fix: `3d071f0`.
