---
id: 22
title: "The Mac sleeping makes the Lima VM's wall clock jump during long runs"
type: test-infra
labels: [type/test-infra, area/harness, platform/macos, priority/p3]
status: open
opened: 2026-12-04
milestone: none
---

## Summary

When the Mac sleeps during a long run, the Lima VM is suspended and its wall clock jumps forward
on wake. Anything that compares wall-clock deadlines then sees them all pass at once. This already
surfaced one real bug (range members' entries all expired together; fixed in `68204f7`), but it
also produces failures that are artifacts of the environment, and makes timing results from a
run that spanned a sleep meaningless.

## What is not validated

Results of long acceptance, soak or benchmark runs on the Mac whenever the machine slept during
them; there is no marker in the scoreboard that it did.

## Current environment and why it falls short

- Apple M3, macOS 26.5.2; Lima VM `agentrun` (`vz`). The VM pauses with the host's sleep.
- Runs were kept awake by hand with `caffeinate` (a `caffeinate.pid` beside the run scripts), which
  is easy to forget and does not cover a closed lid.

## Required environment

Either a host that does not sleep (a CI runner or a Linux host), or a harness that detects a jump
and marks the run.

## Evidence

- Commit `68204f7`: "range members refresh before expiry". `crates/runtime/daemon/src/cell.rs`
  (`members_due`) now writes the same members again once the wall clock comes within 60 s of the
  earliest written expiry (entries live 120 s). The design records that a host that slept expired
  every entry at once (`docs/decisions/open-questions.md`, "How often a node reads its range
  members").

## Proposed next steps

1. Have the acceptance harness record wall and monotonic (`CLOCK_BOOTTIME` against
   `CLOCK_MONOTONIC`) time at start and end and flag a run whose difference shows a suspend.
2. Run long scenarios under `caffeinate -dimsu` from the harness's wrapper on macOS.
3. Keep one deliberate clock-jump test for each wall-clock deadline the code relies on, as the
   range-member fix did.

## Acceptance criteria

- [ ] A scoreboard from a run that spanned a host sleep says so.
- [ ] The Mac wrapper keeps the host awake for the run's duration.

## References

- `crates/runtime/daemon/src/cell.rs` (`members_due`), commit `68204f7`
- `crates/tools/bench/tests/acceptance/runner.rs`
- `docs/decisions/open-questions.md`: "How often a node reads its range members"
