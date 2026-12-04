---
id: 6
title: "Running-handoff rounds for restored guests"
type: feature
labels: [type/feature, area/node, area/publication, priority/p2]
status: open
opened: 2026-12-04
milestone: M8
---

## Summary

Only a guest whose memory is a booted guest's takes running-migration rounds. A guest restored from
a checkpoint or taken from warm stock takes none, so its handoff's stop captures every page while
the guest is paused.

## Motivation

Rounds move most of a running guest's memory before the stop, which keeps the stop (the guest's
pause) short. Restored and warm-stock guests are the common case in production (forks, resumes,
warm takes), so most running migrations get the long stop.

## Current behavior

`crates/runtime/node/src/entry/rounds.rs`, `takes_rounds` requires `booted(entry)`: start kind
`Boot`, no snapshot, not served from warm stock. Its comment states why: "A restored guest's first
round would lie over the chain it was paged from, which the node does not name."

## Proposed solution

Record, at restore, the memory chain (artifact and generation) the guest was paged from, in the
node store row, and encode the first round as an extension over that chain instead of a seed.
`docs/node/memory/capture.md` ("Rounds") already describes the first round over the chain the guest
was paged from or over its lineage's chain.

## Alternatives considered

- Encode a restored guest's first round as a seed holding every page (as for a booted guest):
  correct, but the first round then moves the whole memory, which removes most of the benefit.

## Acceptance criteria

- [ ] A guest restored from a published checkpoint takes rounds; its first round is an extension
      over the chain it was paged from.
- [ ] A restart of the node keeps the recorded chain.
- [ ] The rounds differential scenario (`docs/implementation/acceptance.md`, "Rounds differential")
      passes for a restored guest on a real backend.

## References

- `crates/runtime/node/src/entry/rounds.rs` (`takes_rounds`, `booted`)
- `docs/decisions/open-questions.md`: "Which guests take rounds, and what the first round lies over"
- `docs/node/memory/capture.md`, `docs/lifecycle/migration.md`
- Commit `a07e6b0`
