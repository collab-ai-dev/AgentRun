---
id: 134
title: "The acceptance node's /24 network range holds 128 transit generations, too few for its own churn: pool plus slots are capped and a burst waits 1 to 10 s for a slot"
type: test-infra
labels: [type/test-infra, area/harness, area/node, priority/p2, needs/x86-kvm]
status: closed
opened: 2026-12-11
milestone: none
closed: 2026-12-11
resolution: "fixed in 159ef62 (each acceptance plane names a /18 transit pool of its own, 8,192 generations)"
---

## Summary

The harness gives its node a /24 range, which holds 128 transit generations. Each released generation stays out of use for about 40 s (the 10 s sweep plus the 30 s reuse delay). That caps the jail pool plus the slot pool (a pool of 256 is refused at node start: it needs 321 generations), and under fast churn the range runs dry: creates wait 1 to 10 s for a slot.

## What is not validated

The acceptance node's /24 network range holds 128 transit generations, too few for its own churn: pool plus slots are capped and a burst waits 1 to 10 s for a slot.

## Current environment and why it falls short

The development Mac runs only the simulated backend; the real-backend runs need the x86_64 KVM acceptance host, one scenario at a time under the acceptance lock.

## Required environment

The x86_64 KVM acceptance host with the kit environment (`kit-fc.sh` or `kit-ch.sh`), and the host tools the scenario names.

## Evidence

None beyond the summary.

## Proposed next steps

None: fixed in 159ef62 (each acceptance plane names a /18 transit pool of its own, 8,192 generations).

## Acceptance criteria

- [x] Fixed in 159ef62 (each acceptance plane names a /18 transit pool of its own, 8,192 generations).

## References

- Found during the acceptance harness work (scenario runner, kill points, levels, isolation).
- Fix: `159ef62`.
