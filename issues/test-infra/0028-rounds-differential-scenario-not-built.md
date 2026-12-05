---
id: 28
title: "The rounds differential scenario has no acceptance implementation"
type: test-infra
labels: [type/test-infra, area/node, priority/p2]
status: open
opened: 2026-12-05
milestone: M8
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

- [ ] The rounds differential passes for a booted guest on a real backend.
- [ ] It passes for a guest restored from a published checkpoint.

## References

- `docs/implementation/acceptance.md` ("Rounds differential"), `docs/node/memory/capture.md` ("Rounds")
- Issues 0006, 0007 and 0017
