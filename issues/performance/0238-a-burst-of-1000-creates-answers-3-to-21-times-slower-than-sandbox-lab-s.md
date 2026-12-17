---
id: 238
title: "A burst of 1,000 creates answers 3 to 21 times slower than sandbox-lab's, and over one template 3 to 4 times slower than over twenty"
type: performance
labels: [type/performance, area/node, area/vmm, priority/p2, needs/x86-kvm]
status: open
opened: 2026-12-17
milestone: M8
---

## Summary

`r1.burst.1000` (1,000 application creates at once, 2 vCPUs and 4 GiB each, over twenty
templates in turn (`spread`) and over one (`one`)) passes on both VMMs: every create is usable,
none is answered retryable. But each create is answered 3 to 21 times later than in
sandbox-lab's runs of the same scenario, at the median. The `one` arm's answers come 3 to 4 times
later than the `spread` arm's; sandbox-lab answers both arms in about the same time. The time to
usable is level with sandbox-lab's for `spread`, and 1.7 to 2.3 times longer for `one`.

## Restored from feat/align

This record was issue 0203 on feat/align (`d520c429`). The rebuild of feat/align onto main (`3d02b73`) dropped
the file, and another branch has since taken its number, so it is restored here as 0238.

What main carries (`a8188cb6`, branch `feat/vmtest`): the scenario with four arms (`spread` and `one`, each `cold` and
`first-reads`), but no burst number yet. Main's first lab run of it ended "no answer within 3600 s" for harness
reasons the main repair is fixing: the node's first data directory sat on the host's tmpfs, so disk admitted only 796
guests and the other 204 creates were retried every 500 ms for 1,200 s; on Firecracker a guest call read to the close
with no timeout. The repair also restores the timing that locates this gap: a restore's layout logs its steps, and a
root backing's open logs its manifest size and open and bind times, under the `perf` target; and a run's chain
directory name is linked without a lookup first in the placed root's shared `vms/` directory.

## Environment

The x86_64 KVM acceptance host, feat/align, both VMMs. The Rust acceptance runs a debug `agentrund` (its kill points
break on symbols the release profile strips, issue 0137); sandbox-lab's drills run a release build.

## Workload and method

`r1.burst.1000`, aligned with sandbox-lab's application burst (`scripts/aio-populations.sh` with
`sandbox-bench-aio-burst`, step 1,000) as far as issue 0235 describes.

## Measurements

| | Against sandbox-lab, at the median |
|---|---|
| Create answered | 3 to 21 times later |
| `one` arm against `spread` | 3 to 4 times later (sandbox-lab: about the same) |
| Usable, `spread` | level with sandbox-lab |
| Usable, `one` | 1.7 to 2.3 times longer |

## Target

sandbox-lab's answer and usable times for both arms, then better.

## Analysis

Hypothesis: the debug build is the largest part of the gap (issue 0235's last row); the `one` arm's extra cost points at
work serialized on one template's files (one chain directory, one `vms/` directory). Neither is measured yet.

## Proposed next steps

- Measure the burst on a release node, with `RUST_LOG=perf=debug`, and split the `one` arm's gap by the layout's steps.

## Acceptance criteria

- [ ] `r1.burst.1000` answers each arm's creates within sandbox-lab's times at the median.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Code: `crates/tools/bench/tests/acceptance/burst.rs`, `crates/runtime/node/src/subsystems/local.rs`
  (`lay_out_restore`, `LocalAssembly::fresh_run`), `crates/runtime/node/src/subsystems/served.rs`.
- Scenarios: `r1.burst.1000`.
- Related: issues 0137, 0235, 0240.
