---
id: 89
title: "A node uses only its first data directory: one delta root, no shard placement, no root_full or split_roots, no template home, no paused relief"
type: feature
labels: [type/feature, area/harness, area/control-plane, area/publication, priority/p2]
status: in-progress
opened: 2026-12-11
milestone: M8
---

## Summary

The design makes each data directory of `node.data_dirs` a shard: one per disk, each with its own delta root and stores (`docs/node/disks/roots.md`, Data directories). The design says: - A VM goes to the shard of its ties. - An untied VM goes to the shard that FNV-1a ranks first among those with room. - A tie past `refuse_above` is refused `root_full`; ties in two shards are refused `split_roots`. - A template gets a home shard. - The data filesystems are accounted together. - Paused relief frees what pauses hold on a short filesystem. The node builds none of this. It lays every VM, checkpoint and store out in the first data directory and sells only that directory's filesystem. Today `v08.relief-across-filesystems` (`docs/implementation/acceptance.md`, V08) has nothing to run against.

## Motivation

The design describes the capability and a scenario or a release depends on it; without it the node or cell behaves as the title says.

## Current behavior

A node uses only its first data directory: one delta root, no shard placement, no root_full or split_roots, no template home, no paused relief.

## Proposed solution

Build the missing parts the summary lists, each with unit tests, and run the scenario that names this issue on a real backend.

## Alternatives considered

None.

## Acceptance criteria

- [ ] `v08.relief-across-filesystems` runs on a real backend without a fault naming issue 0089.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the node disk, capture and memory work.
- Scenarios: `v08.relief-across-filesystems` (`crates/tools/bench/tests/acceptance/`).
