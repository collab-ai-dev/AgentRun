---
id: 86
title: "Captures never trim the guest: a pause, snapshot or fork source sends no `fstrim`, so blocks the guest freed stay in its checkpoints, and no capture-trim metric or phase exists"
type: feature
labels: [type/feature, area/harness, area/guest, area/publication, priority/p2]
status: closed
opened: 2026-12-11
milestone: M8
closed: 2026-12-11
resolution: "fixed in 6f7bbe7; own pauses and a served disk's delta growth continue in 0155"
---

## Summary

The design has the guest trim its disks before every capture. The trim runs while the guest runs, with no sandbox lock held, within `reclaim.trim_budget_ms` (1,000), and it comes before the page cache drop and the stop. It applies to a pause, a fork source and a publication with memory. The node counts what each trim gave back and times the trim as a phase. Only the startup build trims. A pause sends `sync` and, where asked, `drop_caches`. A snapshot, and so a fork's source, sends no reclaim request at all. No node path sets `trim_round`, and no capture-trim metric or phase exists. This blocks the acceptance scenario `further.04-capture-trims`.

## Motivation

The design describes the capability and a scenario or a release depends on it; without it the node or cell behaves as the title says.

## Current behavior

Captures never trim the guest: a pause, snapshot or fork source sends no `fstrim`, so blocks the guest freed stay in its checkpoints, and no capture-trim metric or phase exists.

## Proposed solution

Built: fixed in 6f7bbe7; own pauses and a served disk's delta growth continue in 0155.

## Alternatives considered

None.

## Acceptance criteria

- [x] Fixed in 6f7bbe7; own pauses and a served disk's delta growth continue in 0155.

## References

- Found during the node disk, capture and memory work.
- Scenarios: `further.04-capture-trims` (`crates/tools/bench/tests/acceptance/`).
- Fix: `6f7bbe7`.
