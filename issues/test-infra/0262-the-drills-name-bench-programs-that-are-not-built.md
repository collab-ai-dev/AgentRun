---
id: 262
title: "The drills name bench programs that this repository does not build"
type: test-infra
labels: [type/test-infra, area/harness, priority/p2]
status: open
opened: 2026-12-24
milestone: none
---

## Summary

`agentrun-bench-egress-inspect` (an egress worker's admissions, read from its management socket), `agentrun-bench-quic-transport` (the QUIC peer and client of the transport probes), `agentrun-bench-guest-confinement`, `-exec` and `-transfer`, and a script that boots the runtime's kernel on the address-space switcher's self-tests. The steps that need them do not run.

## Proposed next steps

Each program under `crates/tools/bench`, the script under `scripts/`.

## Acceptance criteria

- [ ] The steps on `scripts/unported-steps.tsv` that name this issue run.
- [ ] The rows of `scripts/unported-steps.tsv` that name this issue are removed in the same change.

## References

- `scripts/unported-steps.tsv` and the `acc_unported` calls of the steps, which say what each lacks.
