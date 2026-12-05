---
id: 8
title: "Rounds: encode in the remote process, and place each round into the target's part"
type: feature
labels: [type/feature, area/remote, area/node, priority/p2]
status: closed
opened: 2026-12-04
milestone: M8
closed: 2026-12-05
resolution: fixed in cc9b1d6 and 3414346 (rounds placed into a part over the image, which the restore maps)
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

- [x] Rounds are encoded by the remote process; a remote-process restart during rounds retries
      the step (asked again, not replayed from a record: see Progress).
- [x] A target holding the base decoded places each round into a part and restores by mapping it;
      a failed placement falls back to the device restore.
- [ ] R3 `r3.migration.running` passes on a real backend with the part path taken: moved to issue
      0017, which holds every run that needs real KVM hardware.

## References

- `crates/runtime/node/src/entry/rounds.rs`, `crates/runtime/node/src/entry/encode.rs`
- `crates/runtime/publication/`, `crates/runtime/remote/`
- `docs/lifecycle/migration.md` (rounds, "The part"), `docs/node/remote-process.md` ("Publication steps")
- `docs/decisions/open-questions.md`: sections named above
- Commits `af1d7ed`, `f165975`, `a07e6b0`

## Progress

**Part 1, the encode in the remote process, is built.** Two more publication steps, `round` and
`stop` (`agentrun_publication::{RoundOrder, StopOrder}`, encoded by
`agentrun_publication::rounds::{encode_round, encode_stop}`), go over `Publish` and answer a new
outcome, `generation` {`memory_chain`, `rootfs_chain?`}. They belong to no publication job: the
handoff's checkpoint has no job while its rounds run, and the stop's encode is asked while its job
is planned, so they run at once outside any fence and keep no record (a record keyed by the
artifact would collide with the job's). Each generation and layer is named by its content, so a
step asked again answers the same chain; the control process asks again while the remote process
answers a retryable refusal, 100 ms to 1 s apart, for at most 10 s. The node keeps only the order
building (`RoundEncoder::{order, stop_order}`) and the check that the store holds a chain whole.
The format of a round's owned runs moved from `agentrun-vmm-driver` to `agentrun-chains`, which the
backends and the publication both depend on. Reading recorded in
`docs/decisions/open-questions-mobility.md` ("Where the rounds are encoded"); contract rows in
`docs/contracts/node-channels.md`.

## Resolution

Closed with both pieces built; the run on a real backend moves to issue 0017.

**Part 2, the round's part on the target** (`crates/runtime/node/src/entry/round_part.rs`). After a
round's fetch answers, the target places the round on a thread of its own into a layer in the part
store's staging, over the flat memory image it holds of the chain's oldest generations: the first
round placed makes the layer and places every generation above the image, each later round the
generations it adds. The remote process's flatten fills a layer in steps (`into.steps` {`first`,
`seal`}): a step that does not seal leaves the layer unsealed with its map written whole, and the
next loads that map (`agentrun_cow::file::load_written_map`), so a page a later round wrote or
zeroed replaces what an earlier one placed. Before the restore of the handoff's checkpoint plans its
memory, it waits at most 1 s for a placement still running, places the stop's generation, seals the
layer and installs it as the filled part of the checkpoint's chain, so the plan maps the image with
the part over it with no device. A failed placement, no room, or an image no longer offered removes
the layer and the restore takes the checkpoint's memory; an untouched layer is swept after
10 minutes. Readings: `docs/decisions/open-questions-artifacts.md` ("The round relay and the
target's fetch"), including what is not built (the run cap's merges; asking for a template's decode).

Tests: the cow reader (`a_map_written_whole_and_left_unsealed_loads_back_exactly`), the remote
flatten (`a_layer_filled_in_steps_reads_as_the_chain_once_its_last_step_seals_it`: two steps over
a zero base read back as the chain page by page), and five node tests (`entry::round_part`): the
rounds fill one layer and the restore maps the installed part; no image stages nothing; a failed
placement removes the layer and a later round starts again; a placement still running makes the
restore wait a second and take its own memory; an untouched layer is swept. Acceptance on the
simulated cell: 80 passed, 0 failed (its nodes lay no parts).

