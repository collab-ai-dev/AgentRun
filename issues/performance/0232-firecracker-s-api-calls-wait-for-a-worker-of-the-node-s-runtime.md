---
id: 232
title: "Firecracker's API calls wait for a worker of the node's runtime: each is a task with its own connection and HTTP handshake while the restore's thread waits"
type: performance
labels: [type/performance, area/vmm, priority/p1, needs/x86-kvm]
status: closed
opened: 2026-12-11
milestone: M1
closed: 2026-12-17
resolution: fixed in 3d02b73 (each exchange runs on its calling thread, and a restore's calls before its guest runs share one connection) and in 83e0f38 (the client retries an interrupted read, write or send, keeps a connection only after an answer that ended at its length, and refuses chunked answers and statuses outside 100 to 599); the lab check, `r1.restart.p3-pause-at-checkpoint-return` on Firecracker, is carried by issue 0235
---

## Summary

A Firecracker call made each exchange a task of the node's async runtime. The task connected, ran an HTTP/1.1 handshake, then
sent and read. The restore's thread, a blocking thread of the same runtime, waited on a channel for the answer. A restore's load
sends up to five calls in turn. Under a burst every one of them waited for a runtime worker that the burst's other requests also
kept busy. Cloud Hypervisor's client, by contrast, ran each call on its calling thread over a blocking socket.

## Environment

The x86_64 KVM acceptance host (240 CPUs), feat/align on `50f1417e`; Firecracker, bursts of restores from a full stock.

## Workload and method

Bursts of Firecracker restores (the levels' snapshot burst, 256 creates 32 at a time), timed by the node's phases: the snapshot
load is the phase that sends a restore's API calls and waits for `PUT /snapshot/load`.

## Measurements

| Case | Measured | Baseline |
|---|---|---|
| The levels' snapshot burst at M-92's shape, queue `1211j` (issue 0230) | 1,522 creates a second (0.80 of the baseline); Firecracker's snapshot load slower than Cloud Hypervisor's | sandbox-lab's Firecracker: 1,909 a second, p50 16.0 ms (M-92) |
| API calls a restore sends before its guest runs | up to five, each with a connection and a handshake of its own, each a task of the node's runtime | Cloud Hypervisor: each on the calling thread over a blocking socket |

## Target

A restore's API calls cost their exchange alone, with no wait for a runtime worker and no connection made per call.

## Analysis

The located cause was the client's shape (`crates/vmm/firecracker/src/api/client.rs` at `50f1417e`: "one connection a request
… the client runs each exchange as a task of the node's async runtime and waits for its answer"). A blocking caller handed each
call to the runtime and blocked a thread to wait for it, so a call waited twice under load: for a worker to run the exchange, and
for its own connection's handshake.

Main (`3d02b73`) runs each exchange on its calling thread: it connects, sends the request in one `sendmsg` that carries the lent
descriptors, and reads the answer by its `Content-Length`, each step bounded by what is left of the call's deadline.
`ApiConnection` keeps one connection across a restore's calls before its guest runs; `ApiClient::call` makes a connection of its
own for a lone call.

The new client had faults of its own, found by `r1.restart.p3-pause-at-checkpoint-return` on Firecracker in main's lab run of
2026-12-17 and fixed in 83e0f38:

- It sets `SO_SNDTIMEO` / `SO_RCVTIMEO` before each step, and a socket wait with a timeout is not restarted after a handled
  signal, even under `SA_RESTART`. No read, write or `sendmsg` loop retried `Interrupted`, so a debugger's stop or a graceful
  stop's `SIGTERM` (the control process handles `SIGTERM` and `SIGINT`) failed the call. Cloud Hypervisor's client retries it,
  which is why that backend passed. Every step now takes an interrupted read or send again; an interrupted first `sendmsg` sent
  nothing and is sent again with its descriptors.
- A timeout refused with `EINVAL` (macOS, a peer already closed) failed the call; the next read or write now reports the close.
- A chunked answer was read raw to the close, and any status (999, say) was accepted; both are refused, as is an answer with
  two lengths.
- Bytes past `Content-Length` were dropped while the connection was kept, so the next call on it read them as its answer; such
  a connection is now closed.

Evidence from the run (node log `araGCvlj-control.log`, Firecracker):

```text
PUT /snapshot/create: the exchange with the VMM failed
  at crates/vmm/firecracker/src/api/client.rs:156:28
  3: Os { code: 4, kind: Interrupted }
503 internal ... vmm_failed: the VMM failed to checkpoint
```

## Proposed next steps

None in the code. Issue 0230 measures the snapshot burst again with the ported bench; the restart scenario's lab run is carried by
issue 0235.

## Acceptance criteria

- [x] A Firecracker call runs on its calling thread, and a restore's calls share one connection.
- [x] An interrupted read, write or send is taken again; a pause under the restart scenario's debugger ends as the VMM answered.
- [x] A chunked answer, a status outside 100 to 599 and bytes past the answer's length are refused or close the connection
      (`crates/vmm/firecracker/src/api/client.test.rs`).
- [ ] `r1.restart.p3-pause-at-checkpoint-return` passes on Firecracker in the repair's lab run.

## References

- Design: `docs/vmm/firecracker.md` (the API the driver calls), `docs/node/control-process.md` (a stop's signals).
- Code: `crates/vmm/firecracker/src/api/client.rs` (`ApiClient`, `ApiConnection`), `crates/vmm/firecracker/src/plan.rs`
  (`restore_calls`), `crates/vmm/cloud-hypervisor/src/api/client.rs`.
- Related: issue 0230.
- Found during the burst work on feat/align, where it was issue 0197; restored on 2026-12-17 under its new number.
