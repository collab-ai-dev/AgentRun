---
id: 22
title: "The Mac sleeping makes the Lima VM's wall clock jump during long runs"
type: test-infra
labels: [type/test-infra, area/harness, platform/macos, priority/p3]
status: closed
opened: 2026-12-04
milestone: none
closed: 2026-12-05
resolution: fixed in e729681 and 933dce7 (a watcher counts the wall clock's steps; the runner holds caffeinate on macOS)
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

- [x] A scoreboard from a run that spanned a host sleep says so.
- [x] The Mac wrapper keeps the host awake for the run's duration.

## References

- `crates/runtime/daemon/src/cell.rs` (`members_due`), commit `68204f7`
- `crates/tools/bench/tests/acceptance/runner.rs`
- `docs/decisions/open-questions.md`: "How often a node reads its range members"

## Resolution

`crates/tools/bench/tests/acceptance/runner.rs`:

- A watcher thread compares the wall clock (`SystemTime`) with the monotonic clock (`Instant`,
  which neither macOS nor Linux moves during a sleep) every `CLOCK_TICK` (0.5 s) and counts each
  step of the wall clock past `CLOCK_JUMP` (2 s) within one tick. Each scenario and the run record
  `clock_gap`, the seconds the wall clock stepped while they ran; the scoreboard's top carries
  `"clock_gap"` and `"clock_jumped"`, and the run's output says so in a line. A step that a clock
  set makes (by NTP, or by a VM's resync at a wake) is marked the same way, as it voids the same
  deadlines. A drift is not: on the Lima VM the wall clock ran 2.2 % ahead of the monotonic clock
  through a real R3 run (0.6 s over 27 s, 2.3 s over the run), which a comparison of a run's two
  ends would have marked on every run there; the watcher marks none of it.
- On macOS the runner spawns `caffeinate -dims -w <its pid>` at its start: the host stays awake
  until the runner ends. Checked: during `cargo test -p agentrun-bench --test acceptance --
  r1.lifecycle.exec` a `caffeinate -dims -w <pid>` ran, and none was left after.

The reading is recorded in `docs/decisions/open-questions-node.md` beside the harness's own. A run
in the Lima VM is kept awake from the Mac's side: `caffeinate -dims limactl shell agentrun -- …`.
A closed lid on battery still sleeps (`-s` holds on AC power only); such a run is the one the
scoreboard marks. Checked in the Lima VM: a simulated `r1.lifecycle` run whose wall clock was set 10 s ahead and
back (`date -s`) recorded `clock_gap` 20.19 and `clock_jumped: true`, the two steps on the two
scenarios they fell in (10.2 s and 9.99 s), and said so in its output. A run across a real sleep
is not yet seen.

