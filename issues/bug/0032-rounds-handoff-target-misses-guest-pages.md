---
id: 32
title: "A running handoff with rounds on real Firecracker loses guest pages: the target's VMM panics at resume"
type: bug
labels: [type/bug, area/vmm, area/node, area/publication, platform/aarch64, priority/p0, needs/real-kernel]
status: open
opened: 2026-12-05
milestone: M8
---

## Summary

With rounds proved on (issue 0030), an evacuation of a booted guest that writes moves it with
rounds (`a handoff's rounds ended … rounds=2 end="converged"`), and the target's Firecracker
panics one millisecond after resuming it: the guest's virtqueue in the moved memory is older than
the device state saved with it. The target's memory misses pages the guest wrote. Every real node
now takes rounds by default (`firecracker_rounds` is `auto` and its proof holds), so every running
migration of a busy guest can lose its memory.

## Environment

- `feat/flat` at `61ca2f5` (issues 0029, 0030 and 0031 merged).
- Lima VM `agentrun` (aarch64, nested KVM, kernel 7.0.0-44-generic), Firecracker v1.18.0-dev, the
  kit's guest kernel 6.18.48; the acceptance harness's real backend.

## Steps to reproduce

1. On the Lima VM, run `named.rounds-differential` on real Firecracker (two nodes).
2. The guest's writer writes a tmpfs page and a disk page past the page cache each step; an
   evacuation moves the sandbox while it writes.

## Expected behavior

The target runs the guest; its memory and disk equal the guest's log.

## Actual behavior

Source, after its start decided `firecracker_rounds` and `firecracker_pagemap` on by their proofs:

```
agentrun_node::entry::rounds: a handoff's rounds ended sandbox=ar1-b9r59cah-… rounds=2 end="converged"
```

Target VMM (`fc-a14ff12292ec8c8f-2`):

```
PUT /written-pages {"source":"pagemap"}
PUT /snapshot/load {"snapshot_path":"restore.vmstate","mem_backend":{"backend_type":"File","backend_path":"restore.memory-device"},"track_dirty_pages":true,...}
Failed to send the transport reset of a restored vsock device: VsockError(EmptyQueue)
PATCH /vm {"state":"Resumed"}
Firecracker panicked at src/vmm/src/devices/virtio/block/virtio/worker.rs:130:34: called `Result::unwrap()` on an `Err` value: InvalidAvailIdx { queue_size: 256, reported_len: 65478 }
```

The node then waits for the agent to its boot budget (`the agent never answered within the boot
budget`) and the sandbox stays `restoring`. Before issue 0030 the same scenario moved the guest
with no rounds and its memory and disk equalled the log (2,303 steps).

## Analysis

Observed: `reported_len` 65478 is the avail index the guest's ring holds minus the device's saved
last index, modulo 2^16: the ring's page is 58 entries older than the saved device state. The
vsock event queue is empty where the saved state expects descriptors. Both are guest pages the
guest's drivers write constantly.

Hypotheses, not confirmed:

- A page written after the last round's harvest and before the stop is in neither the rounds nor
  the stop's delta, or the stop's delta is placed below a round that holds an older copy of it.
- Pages the VMM writes into guest memory (used rings, block reads) are not in the harvest: KVM's
  dirty log does not see them, only the VMM's own bitmap does.
- With pagemap on, the written-pages source changes what the stop's capture reads.

## Proposed next steps

1. Rerun with `firecracker_pagemap` off (`vmm.firecracker` setting) and then with rounds off, to
   see which one loses the page.
2. Compare the target's memory device with the source's memory at the stop for the ring's page.
3. Fix, and keep `named.rounds-differential` as the regression.

## Acceptance criteria

- [ ] `named.rounds-differential` passes on the Lima VM with rounds of 1 or more.

## References

- `crates/runtime/node/src/entry/rounds.rs`, `crates/vmm/firecracker/src/capture.rs` (`harvest`,
  `harvest_round`), `crates/vmm/firecracker/src/rounds_proof.rs`
- `docs/node/memory/capture.md` ("Rounds"), `docs/vmm/firecracker.md`
- Issues 0008, 0028, 0030
