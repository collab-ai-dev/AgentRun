---
id: 32
title: "A running handoff with rounds on real Firecracker loses guest pages: the target's VMM panics at resume"
type: bug
labels: [type/bug, area/vmm, area/node, area/publication, platform/aarch64, priority/p0, needs/real-kernel]
status: closed
opened: 2026-12-05
milestone: M8
closed: 2026-12-05
resolution: fixed in the commit after 43a5749 (a held capture after rounds is a diff, encoded over the rounds)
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

## Resolution

The VMM side was sound: a new test of the real binary,
`a_guest_moved_with_rounds_runs_on_from_its_rounds_and_stop` in
`crates/vmm/firecracker/tests/binary.rs`, takes three running harvests, a paused one and a `Diff`
snapshot, copies each set with `process_vm_readv`, and restores from the result; every page is
held and the guest runs on.

The pages were lost above it. The source's held capture after rounds was written as the form the
node asked: for a booted guest's first capture, `Image`. The checkpoint's manifest said `image`
while its file held only the pages written since the last round (the rounds had taken and cleared
the dirty log). The publication planned `memory_plan` (a whole image, encoded as a seed) before
`over_rounds_plan`, so the stop's diff was published as the guest's whole memory, every page not
written since the last round reading as zero.

- `crates/vmm/firecracker/src/capture.rs`: a held capture taken after rounds writes a `Diff`
  whatever form the node asked, and the capture and its manifest say so (`memory_form: diff`).
  The manifest's `rounds` counts the rounds the capture stands on, not the stop's own harvest.
- `crates/runtime/node/src/entry/publish.rs`: an encode owed over a handoff's rounds is planned
  before any plan that takes the capture's file whole.

Tests: `a_held_capture_after_rounds_is_a_diff_over_them_whatever_form_was_asked`
(`crates/vmm/firecracker/tests/driver.rs`) and
`a_held_capture_after_rounds_is_never_published_as_an_image_of_its_own`
(`crates/runtime/node/src/entry/publish.test.rs`, with a driver that names the capture's file as
a whole image).

On the Lima VM, `named.rounds-differential` passes with 2 rounds:

```
agentrun_node::entry::rounds: a handoff's rounds ended … rounds=2 end="converged"
agentrun_node::entry::publish: a held capture's diff is encoded over its rounds … parent=sha256:3242cc… chain=sha256:967f3d…
1170 steps, 2 rounds; memory and disk equal the guest's log
test named.rounds-differential ... ok
```

## Proposed next steps

None: fixed.

## Acceptance criteria

- [x] `named.rounds-differential` passes on the Lima VM with rounds of 1 or more.

## References

- `crates/runtime/node/src/entry/rounds.rs`, `crates/vmm/firecracker/src/capture.rs` (`harvest`,
  `harvest_round`), `crates/vmm/firecracker/src/rounds_proof.rs`
- `docs/node/memory/capture.md` ("Rounds"), `docs/vmm/firecracker.md`
- Issues 0008, 0028, 0030
