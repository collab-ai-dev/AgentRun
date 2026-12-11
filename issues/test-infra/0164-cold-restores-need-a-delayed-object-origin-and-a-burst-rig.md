---
id: 164
title: "r2.cold-restores needs an object origin 30 ms away and a 1,000-create burst rig the acceptance cell does not have"
type: test-infra
labels: [type/test-infra, area/harness, area/control-plane, area/guest, priority/p3, needs/x86-kvm]
status: open
opened: 2026-12-11
milestone: none
---

## Summary

`r2.cold-restores` passes on "five bursts of 1,000 placed creates of application templates on a node pushed them at `head`, `hot` and settled `full`, the origin 30 ms away behind a link sized to its delay: every create usable and no guest hung", plus restores from the origin and from a peer holder. The acceptance cell's origin is a local directory (`[artifact_storage.origin] kind = "filesystem"`), which no link can delay, and its node network range and pools are sized for scenarios of a few sandboxes (issue 0134). The scenario stays unbuilt on real backends.

## What is not validated

r2.cold-restores needs an object origin 30 ms away and a 1,000-create burst rig the acceptance cell does not have.

## Current environment and why it falls short

The development Mac runs only the simulated backend; the real-backend runs need the x86_64 KVM acceptance host, one scenario at a time under the acceptance lock.

## Required environment

The x86_64 KVM acceptance host with the kit environment (`kit-fc.sh` or `kit-ch.sh`), and the host tools the scenario names.

## Evidence

The scenario reports the gap as a fault naming this issue.

## Proposed next steps

- Build or fix what the summary names, in the crate it points to.
- Remove the fault string that names this issue from the scenario once it holds.

## Acceptance criteria

- [ ] `r2.cold-restores` runs on a real backend without a fault naming issue 0164.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the cell, mounts and remote-process work.
- Scenarios: `r2.cold-restores` (`crates/tools/bench/tests/acceptance/`).
- Related: issue 0134.
