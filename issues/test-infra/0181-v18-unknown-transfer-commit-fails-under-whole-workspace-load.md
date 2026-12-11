---
id: 181
title: "v18.unknown-transfer-commit fails once under a whole-workspace test run: the migration never held the source's VM"
type: test-infra
labels: [type/test-infra, area/harness, priority/p3, needs/x86-kvm]
status: open
opened: 2026-12-11
milestone: none
---

## Summary

On the simulated backend, `v18.unknown-transfer-commit` failed once in `cargo test --workspace --no-fail-fast` on macOS with "the migration never held the source's VM". The same tree passed it in the whole-workspace run before, five times alone and in three runs of the acceptance binary on its own. It looks bound to machine load, like issue 0004.

## What is not validated

v18.unknown-transfer-commit fails once under a whole-workspace test run: the migration never held the source's VM.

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

- [ ] `v18.unknown-transfer-commit` runs on a real backend without a fault naming issue 0181.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the acceptance harness work (scenario runner, kill points, levels, isolation).
- Scenarios: `v18.unknown-transfer-commit` (`crates/tools/bench/tests/acceptance/`).
