---
id: 238
title: "A burst of 1,000 creates answers 3 to 21 times slower than sandbox-lab's, and over one template 3 to 4 times slower than over twenty"
type: performance
labels: [type/performance, area/node, area/vmm, priority/p2, needs/x86-kvm]
status: in-progress
opened: 2026-12-13
milestone: M5
---

## Summary

`r1.burst.1000` (1,000 application creates at once, 2 vCPUs and 4 GiB each, over twenty templates in turn (`spread`) and over one
(`one`)) passed on both VMMs on feat/align: every create usable, none answered retryable. But each create was answered 3 to 21
times later than in sandbox-lab's runs of the same scenario, at the median. The `one` arm's answers came 3 to 4 times later than
the `spread` arm's; sandbox-lab answers both arms in about the same time. The time to usable was level with sandbox-lab's for
`spread`, and 1.7 to 2.3 times longer for `one`.

In progress: the main repair on feat/vmtest. The harness faults that kept main's run from a number and the timing that locates the
gap are fixed; the burst has not been measured on a release node.

## Environment

The x86_64 KVM lab host (240 CPUs, 503 GiB, two NVMe data disks), feat/align runs `al4`, both VMMs. The Rust acceptance runs a
debug `agentrund` (its kill points break on symbols the release profile strips, issue 0137); sandbox-lab's drills run a release
build.

## Workload and method

`r1.burst.1000`, aligned with sandbox-lab's application burst (`scripts/aio-populations.sh` with `sandbox-bench-aio-burst`, step
1,000) as far as issue 0235 describes: twenty settled startup builds, a probe of each template, then the arms `spread` and `one`,
each `cold` and `first-reads`, each followed by its idle window, marks, deletes and residue. Each create is timed to its answer,
to ready (a gateway ping through ingress) and to usable (the shell and the business service's id).

## Measurements

feat/align against sandbox-lab, at the median:

| Case | AgentRun's time against the baseline's | Baseline |
|---|---:|---|
| Create answered, both arms | 3 to 21 times | sandbox-lab's runs of the same scenario |
| The `one` arm's answers | 3 to 4 times | AgentRun's `spread` arm (in sandbox-lab the two arms are level) |
| Usable, `spread` | level | sandbox-lab |
| Usable, `one` | 1.7 to 2.3 times | sandbox-lab |

sandbox-lab's references (`docs/provenance.md`): with the leaf at weight 1000 until the guest answers, 99.5 to 100 % of 1,000
creates answered within 1,000 ms, create p99 933, 692 and 910 ms over one template and 1,114, 743 and 839 ms over twenty, usable
p99 2,550 to 3,600 ms (M-311); a starts lane of 256 gave create p99 555 to 575 ms (M-288).

The runs, as each ended:

| Run | Result |
|---|---|
| feat/align `-t`, 2026-12-13, Cloud Hypervisor | two data disks, about 12,221,592 MiB of disk sold (about 1,491 guests); 1,000 created, 1,000 usable, 0 answered retryable |
| feat/align `-t`, 2026-12-13, Firecracker | ready p50 1,075 ms; the scenario failed only on the instance check (issue 0240) |
| feat/align, one data disk | the node's disk admits 743 guests |
| main, 2026-12-17, Cloud Hypervisor | 796 guests admitted (6,528,932 MiB of disk sold, 8,192 MiB a guest); `spread`: 1,000 creates in 1,357 ms, 796 created, 796 usable; ready p50 1,001 ms; then "no answer within 3600 s (a hung step)", the 204 retried creates holding each arm |
| main, 2026-12-17, Firecracker | 796 guests admitted; `spread`: 1,000 creates in 950 ms, 796 created, 796 usable; ready p50 610,631 ms, p99 611,018 ms; usable p50 1,220,865 ms; then "no answer within 3600 s (a hung step)" |

## Target

sandbox-lab's answer and usable times for both arms on a release build, then better; and the scenario's pass condition
(`docs/implementation/acceptance.md`, R1 "Burst"): every create usable, no `wrong_template`, every sandbox a guest of its own,
nothing left after the deletes.

## Analysis

Main's run measured nothing, for three harness faults:

1. **The node's first data directory was the host's tmpfs.** It was `tempfile::tempdir()`, /tmp on the lab host (255,601 MiB of
   RAM); the second was under `AGENTRUN_ACCEPTANCE_DATA_DISK` (3,604,224 MiB). The node sold (242,820 + 3,424,012 − 25,560 −
   360,422 − 16,384) × 2 = 6,528,932 MiB of disk, and each guest is charged its template's 8,192 MiB writable disk: 796 guests.
   Memory, vCPUs, network slots and `max_sandboxes` all held 1,000; disk alone stopped at 796. The other 204 creates were answered
   `capacity_unavailable` and retried every 500 ms until the create bound (1,200 s), so each of the four arms took at least
   1,200 s, past the 3,600 s bound.
2. **On Firecracker a guest call read to the close with no timeout.** `guest_get` sent HTTP/1.0 and read to the end; a guest's
   close did not reach the host through a Firecracker port stream, so each call ended only at the ingress relay's 610 s idle cut.
3. **The log said nothing of why**: no failure classes or retry counts, and the `first-reads` arms read 0 bytes (no flat memory
   entry in either data directory) and passed.

1aa1086 fixes them: the node's two data directories sit on the host's two disks; every guest call is one bounded HTTP/1.1
request; a create refused for capacity fails at once (nothing frees room within a burst) and other retryable refusals are sent
again and counted; each burst prints its retries and failures by class; each template is probed before the bursts, and its flat
memory image must hold first reads within 60 s; the scenario's bound is 3 h. 8902700 passes a Firecracker port stream's
half-close both ways. 7569e55 aligns the scenario further with sandbox-lab's: usable is probed through the image's shell
service, a connection for each create stands before the clock starts, each send of a create is one request (the client's own
retries are off, so every refusal is counted), and each guest must have been served from its startup checkpoint. A guest call is
bounded by 10 s within its step's 300 s, so a call that hangs is asked again rather than spending the step. The burst's own check
(`sent_again_self_check`, run first by `r1.burst.1000` on any backend) holds which refusals are sent again.

For the gap itself, two of the node's costs were found on the start's path, both fixed in 2e15b4b:

- A restore's layout no longer logged its steps, so a burst's gap could not be traced to one. It logs its per-step times (place,
  fresh run, closure, hold, memory device, part, disk record, disk open, disk writer, disks, served write, images, rest), and a root
  backing's open logs its manifest size and open and bind times, under the `perf` target.
- `fresh_run` looked a run's name up in the placed root's `vms/` directory before linking it, one more pass through the lock of
  the directory every start of a burst writes to. It links first and handles a stale name.

What is not yet located: how much of the gap is the debug build, and why `one` answers 3 to 4 times later than `spread` where
sandbox-lab's arms are level. A template is homed on one data directory, so `one` reads one disk (sandbox-lab measured 848 against
42 MiB across its two disks, M-285); the layout's step times split the rest.

## Proposed next steps

- Run `r1.burst.1000` on both backends with a release `agentrund` (`AGENTRUN_ACCEPTANCE_AGENTRUND`) and `RUST_LOG=perf=debug`,
  sandbox-lab's application burst on the same host beside it, and split the `one` arm's gap by the layout's steps and the disks'
  reads.

## Acceptance criteria

- [x] The scenario runs on two data disks, with bounded guest calls, and fails a capacity refusal at once.
- [x] A restore's layout and a root backing's open log their step times.
- [ ] `r1.burst.1000` passes on both backends within its bound.
- [ ] On a release node, each arm's creates answer within sandbox-lab's times at the median, and `one` within `spread`'s.

## References

- Design: `docs/implementation/acceptance.md` (R1, "Burst"), `docs/implementation/benchmarks.md` ("Application burst"),
  `docs/provenance.md` (M-285, M-288, M-311).
- Code: `crates/tools/bench/tests/acceptance/burst.rs`, `crates/tools/bench/tests/acceptance/burst/app.rs`,
  `crates/runtime/node/src/subsystems/local.rs` (`lay_out_restore`, `LocalAssembly::fresh_run`),
  `crates/runtime/node/src/subsystems/served.rs`.
- Scenarios: `r1.burst.1000`.
- Related: issues 0137, 0235, 0240.
- Found during the alignment work on feat/align, where it was issue 0203; restored on 2026-12-17 under its new number.
