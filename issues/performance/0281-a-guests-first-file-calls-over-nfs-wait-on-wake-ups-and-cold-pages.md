---
id: 281
title: "A guest's first file calls over NFS wait on wake-ups and cold pages: a mount after a restore takes 64 to 71 ms, against 7 to 9 ms in a guest that runs"
type: performance
labels: [type/performance, area/node, priority/p2, needs/x86-kvm]
status: open
opened: 2026-12-28
closed: null
milestone: none
resolution: null
---

## Summary

A guest mounts its live mounts, toolkits and exports over NFS. In a guest that was just restored the mount takes about ten times as long as in one that runs. A first load of many small files spends most of its time in round trips. No run on a host that nobody shares says how much of either can be saved.

## Environment

The shared test host: 12 processors, nested KVM, Linux 6.8. Firecracker, release build of the node without link-time optimisation, guests of 1 vCPU, one at a time. Two runs of the first load differ by a factor of 2.5, so a saving of a tenth cannot be shown there.

## Workload and method

The scenarios `r2.toolkits`, `r2.warm-stock.live-mounts`, `r2.live-mounts.startup-and-idle` and `r2.live-mounts.mapped-pages` of the acceptance suite, over real guests. They print the node's phases of a start, and what the guest's own kernel counts of its calls.

## Measurements

| Case | Measured |
|---|---|
| Two toolkits and an export path in stock that runs: the guest's part, and `mount(2)` in it | 8.8 and 11.9 ms; 3.6 and 4.9 ms |
| A live mount in stock that runs | 7.2 ms; 3.9 ms |
| A live mount in a guest just restored | 63.5 and 71.1 ms; 33.6 and 36.5 ms |
| 303 files of a toolkit, read for the first time, 302 of them under 100 bytes | 236 and 598 ms; read again from the guest's memory 21 and 91 ms |
| A round trip of that load, `ACCESS` and `READ` | 0.17 and 0.38 ms |
| The egress worker's part of it | 0.046 and 0.054 ms |
| What the guest's page cache holds after 5 MiB of toolkit files | 25 MiB in all |

## Target

- A mount after a restore costs less than twice what it costs in a guest that runs.
- Each change below shows a gain above the noise of two equal runs, or is dropped.

The first is not met: 52 ms against 7 to 9. At 40 us for each page fault on this host it allows about 400 of them, and a mount takes 1,600.

## Built

| Change | Before | After |
|---|---|---|
| The agent empties `/sys/kernel/uevent_helper` and compiles its wire's patterns ahead: a live mount in a guest just restored, the guest's part | 59.2 ms (runs 56.7 to 63.3) | 52.2 ms (48.3 to 57.3) |
| The same: `mount(2)` in it; the whole create | 29.9; 130.5 ms | 23.1; 121.7 ms |
| Short replies from the page cache on the worker's own thread: 300 small files, Linux's client on the same host | 86, 86 and 90 ms; 32 ms of the server's processor | 61, 63 and 66 ms; 16 ms |
| The same: the first load of a toolkit's 303 files in a guest | 225, 236 and 244 ms | 199, 206 and 210 ms |

Five runs of 10 restores each for the first two rows and three runs for the others, before and after in turn. The committed build once more, two runs of each scenario: a mount after a restore 53 and 54 ms, the first load 214 and 208 ms, a live mount in stock that runs 6.2 and 6.0 ms, two toolkits and an export path in such stock 7.6 to 10.8 ms.

## Analysis

- **Where a mount after a restore spends its time.** A trace of the host counts about 1,600 page faults for it, on 1,090 pages of the guest, about 40 us each on this nested host, one after another. The pages are in the host's page cache: a list of first pages, which saves reads from a disk or an origin, saves none of these faults. A third of them are second faults: a page that the guest reads and then writes is mapped twice.
- **What could still save much.** The pages that a mount writes, mapped before the guest runs: needs a record of them and a call of the VMM, and saves about a third of the faults. `KVM_PRE_FAULT_MEMORY` maps pages with no exit of the guest; the test host's Linux 6.8 is older than it. A host without nesting pays less for each fault: not measured.
- **Smaller, and outside the guest agent.** The guest's kernel configuration names the helper that the agent now empties; without it a boot would start none before the agent either. The checks of the wire use regular expressions for what are mostly sets of characters; plain code from the generator would touch fewer pages. Each call of the node to the guest dials and shakes hands anew, about 3 ms of a traced mount.
- **One copy a guest.** Each guest keeps its own copy of the toolkit pages it reads. At images of 1 MiB this is small. A device that maps the image into the guest costs every sandbox a slot, those without a toolkit too.

Tried or measured, and left out: two equal runs of a mount after a restore differ by up to 5 ms.

- **A thread that stays for the next lifecycle request**: 1.6 and 2.1 ms less in two series, below that noise.
- **A lookup of the mount's path in place of a read of the mount table**: 2.1 and 2.5 ms less in two series, below it too.
- **One admission for stock that takes toolkits**: the admission that a take opens costs 0.4 to 0.6 ms and the wait for it 0.5 to 0.6, of a take of 17 to 22 ms. An open admission with an empty table would also serve the export port to every sandbox from stock.
- **One descriptor a socket**: the second one costs 0.22 us, a connection on loopback 39.
- **The first TCP connection made before the checkpoint**: two patches of the kernel's code less, about 5 ms of a traced mount. It would also draw the kernel's secret for TCP sequence numbers before the checkpoint, the same one for every guest restored from it.

Measured and left as it is:

- **Read-ahead.** 128 MiB of a live mount read in the same 0.92 to 1.01 s under windows of 128 KiB to 4 MiB. The guest's one vCPU was busy for 85 to 95 % of the time, the egress worker for a quarter and the mount server for a fifth.
- **A live mount's server beside the start of the VM.** It is there after 1.5 ms where the node's mount server runs, and after 15 to 24 ms where this start is the first.

## Acceptance criteria

- [x] A bench without a VM mounts both NFS servers with the kernel's client and reports each case's median and 90th percentile, its calls by procedure and the servers' processor time; two equal runs state its noise. The egress worker's export server has the ignored test `what_a_kernel_clients_first_calls_cost`, the mount server `what_a_kernel_clients_calls_cost`.
- [ ] The same cases run in a guest, with and without the sentry, on a host that nobody shares.
- [x] Each item of the first analysis is built with its gain, or closed with its number.

## References

- `docs/provenance.md`, M-380 to M-386.
- `crates/runtime/egress/src/exports.rs`, `ExportService::answer_held`.
- `crates/guest/linux-agent/src/start.rs`, `UEVENT_HELPER` and `PATTERNS_AFTER`.
- `r2.live-mounts.first-mount` of the acceptance suite.
- `crates/runtime/node/src/entry/warm.rs`, `bind_take`.
