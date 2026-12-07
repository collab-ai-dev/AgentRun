---
id: 7
title: "Rounds beyond the first need a filesystem that shows holes page by page"
type: feature
labels: [type/feature, area/publication, area/node, platform/macos, priority/p3]
status: closed
opened: 2026-12-04
milestone: M8
closed: 2026-12-05
resolution: fixed in the commit after ab1e13b (each backend names the runs its round copied, in round.owned)
---

## Summary

A running handoff's second and later rounds are encoded as extensions whose pages are the data
runs of a sparse file. That needs a filesystem that reports a file's holes page by page. The
probe for it always answers no on macOS (APFS), so there every handoff falls back to the first
round only: the second round fails, every round is given back, and the stop captures every page.

## Motivation

The macOS development path (simulated backend) cannot exercise extensions over rounds, so that code
runs only on Linux hosts. On Linux, a node whose publication store sits on a filesystem without
page-granular holes would silently lose the rounds' benefit.

## Current behavior

- `crates/runtime/publication/src/memory.rs`, `shows_holes`: returns `false` on any non-Linux
  target ("Elsewhere (APFS) a file's holes come and go with how it was written"); on Linux it writes
  page 2 of a 16-page file and requires exactly that page as the only data run.
- `docs/decisions/open-questions.md`, "What a round owns": an extension over a round is refused on
  a filesystem without page-granular holes; the second round fails and the stop captures every page.

## Proposed solution

Let a round own an explicit page bitmap (the pages the copy wrote) carried beside the sparse file,
instead of deriving its pages from the file's data runs. The holes then stay an optimization of
space, not the record of ownership. On Linux, keep the data-run path where the probe passes.

## Alternatives considered

- Keep the refusal and document it (today's behavior): acceptable for production on ext4/XFS,
  where the probe passes; leaves macOS without coverage.
- Read the backend's dirty set directly: needs the backend's guest-address-to-image-offset layout,
  which the round does not have (same open question).

## Acceptance criteria

- [x] On macOS, the simulated backend runs a handoff with at least two encoded rounds, or the
      refusal is kept and stated in the node's startup log.
- [x] On Linux, a node whose publication store fails the probe reports it at start.

## Resolution

A round now owns the runs its backend names, not the file's data runs. `crates/vmm/driver/src/round_owned.rs`
defines `round.owned` beside `round.memory`: an 8-byte magic, then each byte run the copy wrote as a pair of
little-endian `u64`s, sorted and disjoint, written whole by rename (`OwnedRuns`, `read_owned`). A page the copy could
not read is in no run, so it keeps the page beneath.

- Firecracker: `copy_runs` records each run (or single page, on the page-at-a-time fallback) it wrote in
  `CopyReport::owned`, and the round writes them (`crates/vmm/firecracker/src/rounds.rs`, `capture.rs`).
- Cloud Hypervisor: the round records each copy piece, and now writes `round.memory` (it wrote `memory-ranges`, a
  name the node's encoder never read), sized to the saved ranges end to end (`crates/vmm/cloud-hypervisor/src/ops.rs`).
- Simulated: the round names its first `pages` pages (`crates/vmm/simulated/src/rounds.rs`).
- Node: `RoundEncoder::encode` passes the named runs to `encode_over` as `owned`; a seed reads every other page as
  zero, an extension owns only the named runs. A directory with no `round.owned` keeps the data-run path, which the
  hole probe still guards. `RoundEncoder::report_holes` runs the probe once at daemon start on the rounds' directory
  and logs a filesystem that fails it (`crates/runtime/node/src/subsystems/rounds.rs`, `crates/runtime/daemon/src/control.rs`).

The acceptance cell now takes rounds (`rounds = 3` in `crates/tools/bench/tests/acceptance/cell.rs`). Every running
handoff in the suite ends `converged` after two encoded rounds on macOS.

Turning rounds on in the cell exposed a second gap. The target's first round fetch met a provider whose view of the
members had not yet learned the target (`busy`), and the document read gave up at once, so the stop captured every
page. A round's chain document is now asked again while busy, backing off from 100 ms to 1 s for at most 5 s
(`while_busy`, `BUSY_WAIT_MOST` in `crates/runtime/remote/src/peer/import.rs`). A closure import from a holder still
fails fast: an unbounded retry there spent the hold's deadline on a busy holder and starved the fallback to the origin
(`v18.unknown-transfer-commit` failed until the retry was confined to the round fetch).

Tests: `round_owned.test.rs` (codec), the owned-runs assertion of `copies_place_pages_at_their_image_offsets_and_count_faults` (`crates/vmm/firecracker/src/rounds.test.rs`),
`a_round_copies_the_set_from_the_vmm_and_gives_it_back` (`crates/vmm/cloud-hypervisor/tests/driver.rs`),
`rounds_that_name_their_runs_extend_the_chain_on_any_filesystem` (`crates/runtime/node/src/subsystems/rounds.test.rs`),
`a_read_answered_busy_is_asked_again_until_its_deadline` (`crates/runtime/remote/src/peer/import.test.rs`).

## References

- `crates/runtime/publication/src/memory.rs` (`shows_holes`)
- `crates/runtime/node/src/entry/rounds.rs`
- `docs/decisions/open-questions.md`: "What a round owns"; `docs/node/memory/capture.md` ("Rounds")
- Commit `a07e6b0`; issue 0006
