---
id: 7
title: "Rounds beyond the first need a filesystem that shows holes page by page"
type: feature
labels: [type/feature, area/publication, area/node, platform/macos, priority/p3]
status: open
opened: 2026-12-04
milestone: M8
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

- [ ] On macOS, the simulated backend runs a handoff with at least two encoded rounds, or the
      refusal is kept and stated in the node's startup log.
- [ ] On Linux, a node whose publication store fails the probe reports it at start.

## References

- `crates/runtime/publication/src/memory.rs` (`shows_holes`)
- `crates/runtime/node/src/entry/rounds.rs`
- `docs/decisions/open-questions.md`: "What a round owns"; `docs/node/memory/capture.md` ("Rounds")
- Commit `a07e6b0`; issue 0006
