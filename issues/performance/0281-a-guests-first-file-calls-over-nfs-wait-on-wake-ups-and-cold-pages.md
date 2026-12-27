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

## Analysis

- **After a restore** each page of the agent, the NFS client and the RPC code is a fault on the host. The recorded restore of a startup checkpoint mounts nothing, so its list of first pages lacks them.
- **One reply, two wake-ups.** The worker hands every call to a blocking thread, also one whose answer is in the page cache. `preadv2` with `RWF_NOWAIT` on the runtime's own thread would save them, for at most 35 µs of a round trip; the other sandboxes of the group share that thread, so one connection may use it for only a few calls at a time.
- **One admission for stock.** A take with a toolkit closes its stock's admission and opens another. Stock admitted with an empty export table could take its entries with the message that an export uses.
- **Two descriptors a socket.** A policy update marks every socket of a sandbox again, and the worker keeps a second descriptor of each for that. The flow could own its socket behind a shared pointer: one descriptor and two system calls less.
- **One copy a guest.** Each guest keeps its own copy of the toolkit pages it reads. At images of 1 MiB this is small. A device that maps the image into the guest costs every sandbox a slot, those without a toolkit too.

Measured and left as it is:

- **Read-ahead.** 128 MiB of a live mount read in the same 0.92 to 1.01 s under windows of 128 KiB to 4 MiB. The guest's one vCPU was busy for 85 to 95 % of the time, the egress worker for a quarter and the mount server for a fifth.
- **A live mount's server beside the start of the VM.** It is there after 1.5 ms where the node's mount server runs, and after 15 to 24 ms where this start is the first.

## Acceptance criteria

- [ ] A bench without a VM mounts both NFS servers with the kernel's client and reports each case's median and 90th percentile, its calls by procedure and the servers' processor time; two equal runs state its noise.
- [ ] The same cases run in a guest, with and without the sentry, on a host that nobody shares.
- [ ] Each item of the analysis is built with its gain, or closed with its number.

## References

- `docs/provenance.md`, M-380 to M-382.
- `crates/runtime/egress/src/exports.rs`, `ExportConnection::call`.
- `crates/runtime/node/src/entry/warm.rs`, `bind_take`.
