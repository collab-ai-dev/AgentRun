---
id: 6
title: "Running-handoff rounds for restored guests"
type: feature
labels: [type/feature, area/node, area/publication, priority/p2]
status: closed
opened: 2026-12-04
milestone: M8
closed: 2026-12-05
resolution: fixed (a restored or captured guest's first round lies over its checkpoint's chain); the real-backend differential moves to issue 0028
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

- [x] A guest restored from a published checkpoint takes rounds; its first round is an extension
      over the chain it was paged from.
- [x] A restart of the node keeps the recorded chain.
- [ ] (Moved to issue 0028.) The rounds differential scenario (`docs/implementation/acceptance.md`, "Rounds differential")
      passes for a restored guest on a real backend.

## Resolution

The row's `memory` section ("where the guest's memory came from at its latest start") now records
it: a create or a cold boot writes `{"from": "boot"}`, a restore (a create from a checkpoint, a
handoff's target, a resume, a rollback) `{"from": "checkpoint", "checkpoint": ...}`, a warm take
`{"from": "warm"}`. A capture after which the guest runs on (a snapshot, a replica round) starts
the VMM's record of written pages again, so its `snapshotting` commit names it as `capturing` and
its seal moves it to `captured`; a capture that never sealed leaves the guest without rounds until
its next start or sealed capture. The section lives in the node store, so a restart keeps it.

A handoff's first round lies over the memory chain of the checkpoint the record starts at (the
captured one, else the restored one) where that checkpoint is the handoff's tenant's, an encode
installed its chain, and the publication store holds the chain whole with room for a round and the
stop (`agentrun_publication::memory::holds_whole`). The encode takes such a parent only as the
lineage (`GenerationOver::lineage`), of the subject's tenant. A booted guest's first round stays a
seed. The backends need no change: Firecracker's first harvest and Cloud Hypervisor's first round
already join the pagemap's private pages since the restore.

This also closes a gap the booted-only rule had: a booted guest snapshotted while running took a
first round as a seed although its record started at the snapshot, so the seed missed the pages
written before it. Such a guest now lies over the snapshot's chain.

Tests: the publication's lineage encode and `holds_whole`; the node encoder over a held chain; the
handoffs of a resumed guest, of a guest whose chain is not held, of one after a sealed snapshot and
after a failed one; the section's own reading. The design reading is in
`docs/decisions/open-questions-mobility.md` ("Which guests take rounds, and what the first round
lies over"). The real-backend differential has no scenario yet: issue 0028.

## References

- `crates/runtime/node/src/entry/rounds.rs` (`takes_rounds`, `booted`)
- `docs/decisions/open-questions.md`: "Which guests take rounds, and what the first round lies over"
- `docs/node/memory/capture.md`, `docs/lifecycle/migration.md`
- Commit `a07e6b0`
