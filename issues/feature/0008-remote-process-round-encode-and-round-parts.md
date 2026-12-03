---
id: 8
title: "Rounds: encode in the remote process, and place each round into the target's part"
type: feature
labels: [type/feature, area/remote, area/node, priority/p2]
status: open
opened: 2026-12-04
milestone: M8
---

## Summary

Two pieces of the running handoff's rounds are not built:

1. **Encode in the remote process.** The design has the remote process carry out publication
   steps the control process orders. The rounds are encoded today by the node's remote publisher in
   the control process, into the publication store the remote process reads.
2. **The round's part on the target.** The design has the target place each fetched round's
   generation into a part over the source's `memory_base` and seal the filled part at the hold, so
   the restore maps the part instead of reading through a device. The target fetches each round
   into its hydration store, and the restore reads the fetched objects from there.

## Motivation

- Encoding a round costs CPU and I/O on the control process's lanes while the guest runs; the
  remote process's background and serving runtimes are the design's place for it.
- Without the part, a target that holds the base decoded still restores over the hydration store
  rather than a mapped part; the design quotes the part path at 36 ms against 65 ms at the median
  for the part of the stop after the commit (`docs/lifecycle/migration.md`).

## Current behavior

- `docs/decisions/open-questions.md`, "Where the rounds are encoded": the node's remote publisher
  encodes each round (memory under `snapshot.memory_object_compression`, the root's chain at the
  round's cut under `snapshot.disk_object_compression`).
- Same page, "The round relay and the target's fetch", **Still open**: "the round's part (placing
  each round's generation into a part under the base) is not built".
- Same page, "What carries a round's memory to the checkpoint": "the remote process's encode of a
  round and of the stop over the rounds' chain is still open".

## Proposed solution

Add a remote-process publication step for a round's generation (and for the stop's diff over the
rounds' chain) under the job's fence, and the target-side placement of each round into the part
store's staging as `docs/lifecycle/migration.md` ("The part") describes, with its fallback to the
device restore on failure.

## Alternatives considered

- Keep the encode in the control process: simpler, already works; costs control-process time
  during the rounds and differs from the design's process split.

## Acceptance criteria

- [ ] Rounds are encoded by the remote process; a remote-process restart during rounds retries
      the step from its record.
- [ ] A target holding the base decoded places each round into a part and restores by mapping it;
      a failed placement falls back to the device restore.
- [ ] R3 `r3.migration.running` passes on a real backend with the part path taken.

## References

- `crates/runtime/node/src/entry/rounds.rs`, `crates/runtime/node/src/entry/encode.rs`
- `crates/runtime/publication/`, `crates/runtime/remote/`
- `docs/lifecycle/migration.md` (rounds, "The part"), `docs/node/remote-process.md` ("Publication steps")
- `docs/decisions/open-questions.md`: sections named above
- Commits `af1d7ed`, `f165975`, `a07e6b0`
