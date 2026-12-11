---
id: 96
title: "A capture never fetches a memory device's read record: a pause or snapshot of a device-served guest seals no first reads of its memory"
type: feature
labels: [type/feature, area/guest, area/publication, area/node, priority/p3, needs/x86-kvm]
status: closed
opened: 2026-12-11
milestone: M8
closed: 2026-12-11
resolution: "fixed in a0baa5a; a local resume's playback and a shared device member's record continue in 0153"
---

## Summary

The design has a capture of a device-served guest fetch the read record of its memory backing, and seal the checkpoint with it. A failed fetch costs only the hint: - `docs/node/memory/capture.md`, What a failed capture leaves; - `docs/lifecycle/snapshot-fork.md`, the capture failure; - D-15 in `docs/decisions/register.md`. The node never asks for the memory read record at a capture. Only the startup recorder reads it. A pause or snapshot of a guest restored over a memory device therefore seals no record of what its memory read first. On a real backend, the memory half of V10(a) and KP-P8 has nothing to fail. Only the disk half (the root backing's flush at the seal) is real.

## Motivation

The design describes the capability and a scenario or a release depends on it; without it the node or cell behaves as the title says.

## Current behavior

A capture never fetches a memory device's read record: a pause or snapshot of a device-served guest seals no first reads of its memory.

## Proposed solution

Built: fixed in a0baa5a; a local resume's playback and a shared device member's record continue in 0153.

## Alternatives considered

None.

## Acceptance criteria

- [x] Fixed in a0baa5a; a local resume's playback and a shared device member's record continue in 0153.

## References

- Found during the node disk, capture and memory work.
- Fix: `a0baa5a`.
