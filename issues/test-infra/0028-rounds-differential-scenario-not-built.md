---
id: 28
title: "The rounds differential scenario has no acceptance implementation"
type: test-infra
labels: [type/test-infra, area/node, priority/p2]
status: closed
opened: 2026-12-05
milestone: M8
closed: 2026-12-06
resolution: done in the commit after 134d448 (the restored guest moves with rounds after issue 0033)
---

## Summary

`docs/implementation/acceptance.md`, "Rounds differential" (R1), has a guest write through a
multi-queue local copy-on-write drive while rounds harvest, and compares the final disk and memory
with a reference built from the guest's own log. No scenario of the acceptance suite
(`crates/tools/bench/tests/acceptance/`) implements it, for a booted guest or a restored one.

## Environment

- Branch `feat/flat`; the scenario needs a real backend (Firecracker or Cloud Hypervisor on KVM)
  whose guest writes a known log, so neither the Mac nor the simulated backend can run it.

## Steps to reproduce

1. `cargo test -p agentrun-bench --test acceptance -- --list`: no scenario names the rounds
   differential.

## Expected behavior

A scenario that runs a writing guest through a running handoff with rounds on a real backend, then
compares the target's memory and disk with the reference, once for a booted guest and once for a
guest restored from a published checkpoint (whose first round lies over the chain it was restored
from).

## Actual behavior

Rounds are covered by unit tests (the node's handoff tests with a fake driver and publisher, the
publication's encode tests, each backend's round tests) and by the simulated cell's handoffs, whose
guests hold no bytes. Nothing compares a moved guest's memory page by page.

## Logs and evidence

None: the scenario does not exist.

## Analysis

The reference needs a guest workload that logs each write (page and content) and a reader of the
target's memory after the move; both belong with the real-backend scenarios of issue 0017.

## Proposed next steps

- Build the scenario beside the other real-backend scenarios (`crates/tools/bench/tests/acceptance/real.rs`).
- Run it on a KVM host for both guests.

## Acceptance criteria

- [x] The rounds differential passes for a booted guest on a real backend.
- [x] It passes for a guest restored from a published checkpoint.

## Progress

Built in `crates/tools/bench/tests/acceptance/rest.rs` as `named.rounds-differential` (booted
guest) and `named.rounds-differential.restored` (a guest restored from a published snapshot), both
`Scenario::run` and refused on the simulated backend through `real::needs_real` (scored
`needs-linux`).

- The guest's writer (a shell loop uploaded to `/dev/shm`) writes, per step, one page of a 16 MiB
  tmpfs file (memory) and one page of a 16 MiB file on the root disk past the page cache
  (`oflag=direct`), each page holding the step's number, then logs `step memory-page disk-page`.
  The strides (7,919 and 104,729, prime to 4,096 pages) rewrite every page while rounds harvest.
- An evacuation moves the sandbox while the writer runs; the scenario checks that at most one VMM
  runs it at once, lets the writer run on in the target, stops it, reads the disk file past the
  page cache, and compares both files page by page with the last step the log names for each page
  (a page no step names is zero). The log itself must hold every step in order.
- The data is checked before the rounds: the source's control log must hold `a handoff's rounds
  ended` for the sandbox with `rounds` of 1 or more.

First runs on real Firecracker (Lima VM, aarch64, nested KVM), with the harness at this issue's
commit:

- `named.rounds-differential`: the move keeps the data (`memory and disk equal the guest's log
  after 2303 steps`) but takes no rounds: `firecracker_rounds` is never proved, so the driver
  takes none (issue 0030).
- `named.rounds-differential.restored`: the restored guest's VMM faults one second after resume
  on the node that did not take the snapshot (issue 0031).

After issues 0030, 0031 and 0032:

- `named.rounds-differential` passes on real Firecracker with rounds: `1170 steps, 2 rounds;
  memory and disk equal the guest's log`.
- `named.rounds-differential.restored` restores and runs the published snapshot on the other
  node, and its evacuation loses the source's writes (issue 0033).

After issue 0033, on real Firecracker:

- `named.rounds-differential.restored` (restored over the other node's served devices) passes
  with rounds: `1972 steps, 2 rounds; memory and disk equal the guest's log`, then seven passes in
  a row.
- `named.rounds-differential.restored-here` (new: the other node drained while the restore is
  placed, so the guest runs over the publishing node's own checkpoint) passes with rounds over the
  chain that node's publication encoded: `292 steps, 2 rounds`.

## References

- `docs/implementation/acceptance.md` ("Rounds differential"), `docs/node/memory/capture.md` ("Rounds")
- Issues 0006, 0007, 0017, 0030 (the rounds proof) and 0031 (the restored guest's fault)
