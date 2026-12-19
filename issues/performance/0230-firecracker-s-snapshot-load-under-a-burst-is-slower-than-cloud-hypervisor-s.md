---
id: 230
title: "Firecracker's snapshot load under a burst from a full stock is slower than Cloud Hypervisor's: 1,522 creates a second against sandbox-lab's 1,909"
type: performance
labels: [type/performance, area/vmm, priority/p1, needs/x86-kvm]
status: in-progress
opened: 2026-12-11
milestone: M5
---

## Summary

Queue `1211j` on the lab host (tree C: `50f1417e` with the fixes of issues 0221 to 0226), the levels at sandbox-lab's M-92
shape (a stock of 256, 256 creates 32 at a time, after 3 warm-up creates): Firecracker's snapshot level made 1,522 creates a
second, against sandbox-lab's 1,909 on the same shape, and its snapshot load under the burst was slower than Cloud
Hypervisor's, though sandbox-lab's Firecracker restored faster than its Cloud Hypervisor.

In progress: the main repair on feat/vmtest. The located cause, the Firecracker API client, is fixed, and the level's burst measures
what sandbox-lab's measures; the burst has not been run again on the lab host.

## Environment

The x86_64 KVM acceptance host (240 CPUs), queue `1211j`, tree C (`50f1417e` with the fixes of issues 0221 to 0226); Firecracker
and Cloud Hypervisor, jailed processes.

## Workload and method

The levels' burst at sandbox-lab M-92's shape: a stock of 256, then 256 snapshot creates 32 at a time after 3 warm-up creates;
creates a second over the burst, and each create's phases from its server timing.

## Measurements

| Run | Creates a second |
|---|---:|
| AgentRun, Firecracker, tree C | 1,522 |
| sandbox-lab, Firecracker (M-92; `--level snapshot --samples 256 --concurrency 32`) | 1,909 (p50 16.0 ms), and 1,943 in a second run |
| sandbox-lab, Cloud Hypervisor, a stock of 256 (M-92) | 1,414 (p50 20.3 ms, p99 44.0 ms) |
| sandbox-lab, Cloud Hypervisor, no stock (M-92) | 680 to 864 (p50 35.0 to 44.8 ms) |

AgentRun's Firecracker made 0.80 of sandbox-lab's rate. In AgentRun the snapshot load, the phase that sends the restore's API
calls, took longer on Firecracker than on Cloud Hypervisor, the reverse of sandbox-lab's order.

## Target

At least sandbox-lab's 1,909 creates a second on the same shape, with the same command line, on a release build (the level's
burst of `docs/implementation/benchmarks.md`, "Node lifecycle levels and bursts").

## Analysis

The located cause is the Firecracker API client (issue 0232). At `50f1417e` each Firecracker call was a task of the node's async
runtime with a connection and an HTTP/1.1 handshake of its own, while the restore's blocking thread waited for its answer.
A restore's load sends up to five calls in turn before `PUT /snapshot/load` answers (`restore_calls`), so under a burst of 32
each call waited for a runtime worker that the burst's other work kept busy. Cloud Hypervisor's client ran each call on its calling thread over a blocking socket, which is why its load was the
faster of the two. Main (`3d02b73`) runs Firecracker's calls on their calling thread and sends a restore's calls before its
guest runs over one connection (`ApiConnection`); feat/vmtest (8902700) adds the client's `EINTR` retries and deadlines.

The memory read advice is not the load's cost: it is taken by the load and changes how the guest's later faults read. On
Firecracker a memory of local files reads a page at a time from `burst_restores_at` (10) unanswered restores, as the design sets
it (M-53: at 10 at once the two ways meet, 156 against 158 ms), and issue 0231's change touches only a memory that devices
serve.

What is left is the measurement. The 1,522 was not like-for-like with sandbox-lab's 1,909 (issue 0235): the levels' burst of
tree C retried refusals and tolerated failures where sandbox-lab's first error aborts, its rate window opened at a create's answer
rather than at a completion after its kill, and its stocks were newer than the reference's. Since 7569e55 the `snapshot` level's
burst follows sandbox-lab's: client retries off, the first error aborts the run, a completion is a create and its kill both
answered, and the rate runs from the first completion to the last; a rate from it decides against M-92.

## Proposed next steps

- Run the `snapshot` level's burst of 7569e55 on a release build on the lab host on both backends, sandbox-lab's command line
  beside it, and split the snapshot load by its API calls.
- If Firecracker stays below 1,909 a second, profile the load's calls under the burst.

## Acceptance criteria

- [x] A Firecracker restore's calls run on their calling thread over one connection.
- [x] The `snapshot` level's burst measures what sandbox-lab's measures (7569e55).
- [ ] Firecracker's snapshot burst at M-92's shape, on a release build, reaches 1,909 creates a second.
- [ ] Its snapshot load under the burst is no slower than Cloud Hypervisor's.

## References

- Design: `docs/implementation/benchmarks.md` ("Node lifecycle levels and bursts"), `docs/provenance.md` (M-53, M-92),
  `docs/vmm/firecracker.md` ("Memory read advice").
- Code: `crates/vmm/firecracker/src/api/client.rs` (`ApiConnection`), `crates/vmm/firecracker/src/plan.rs` (`restore_calls`),
  `crates/vmm/cloud-hypervisor/src/api/client.rs`.
- Related: issues 0224, 0231, 0232, 0235.
- Found during the burst work on feat/align, where it was issue 0195; restored on 2026-12-17 under its new number.
