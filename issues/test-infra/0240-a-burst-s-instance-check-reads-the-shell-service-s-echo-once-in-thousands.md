---
id: 240
title: "r1.burst.1000's instance check failed once in about 6,000 reads: the image's shell service answered its terminal's echo along with the output"
type: test-infra
labels: [type/test-infra, area/harness, area/guest, priority/p3, needs/x86-kvm]
status: open
opened: 2026-12-17
milestone: none
---

## Summary

`r1.burst.1000` failed on Firecracker in the full acceptance (run al4, tag `-t`), only because of
its instance check: one read in about 6,000 came back from the image's shell service with its terminal's echo along
with the command's output, and the check did not parse it. Every create of the run was usable.

## Restored from feat/align

This record was issue 0205 on feat/align (`d520c429`). The rebuild of feat/align onto main (`3d02b73`) dropped
the file, and another branch has since taken its number, so it is restored here as 0240. Only the record's opening line
survived; its evidence did not.

What main carries (`a8188cb6`, branch `feat/vmtest`): main's mark check does not read the image's shell service. It
writes and reads each guest's mark through the agent's exec (`steps::exec`), parses exactly three lines of digits
(`app::parse_mark`, `crates/tools/bench/tests/acceptance/burst/app.rs`) and reads twice before it records a fault. It
has not yet run to its end on the lab host (issue 0238).

## What is not validated

Whether the burst's per-guest check holds over a full run on Firecracker.

## Current environment and why it falls short

The development Mac runs only the simulated backend, with no application images.

## Required environment

The x86_64 KVM acceptance host with the application kit.

## Evidence

On feat/align run `al4` `-t`, Cloud Hypervisor passed, and Firecracker failed only on this check.

## Proposed next steps

- Run `r1.burst.1000` on main on both backends and check that no mark read fails to parse.

## Acceptance criteria

- [ ] `r1.burst.1000` passes its mark check on Firecracker over a full run.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Code: `crates/tools/bench/tests/acceptance/burst.rs`, `crates/tools/bench/tests/acceptance/burst/app.rs`.
- Scenarios: `r1.burst.1000`.
- Related: issue 0238.
