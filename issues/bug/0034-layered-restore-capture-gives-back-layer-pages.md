---
id: 34
title: "A capture of a guest restored over memory layers gives back the pages its layers map: the next resume panics"
type: bug
labels: [type/bug, area/vmm, area/node, platform/aarch64, priority/p0, needs/real-kernel]
status: closed
opened: 2026-12-06
milestone: M1
closed: 2026-12-06
resolution: fixed in the commit that adds this file (a restore records the layers it lends; the given-back read counts their mappings)
---

## Summary

With pagemap on (the default wherever its proof holds), the first capture of a guest restored over
memory layers marked as given back every page the VMM mapped from a lent layer and the guest had
not written since the restore. The node then planned those pages as owned zero in the new layer.
The next restore of the chain read zeros there: the first virtqueue the guest had not touched since
the restore read an avail index of 0, and Firecracker panicked at resume. Every sandbox that was
paused, resumed, captured again and resumed again on a real node could lose memory.

## Environment

- `feat/flat` at `af081a9`.
- Lima VM `agentrun` (aarch64, nested KVM, kernel 7.0.0-44-generic), Firecracker v1.18.0-dev, the
  kit's guest kernel 6.18.48; the acceptance harness's real backend, `firecracker_pagemap` decided
  on by its proof.

## Steps to reproduce

1. On the Lima VM, run `r1.lifecycle.capture-again` on real Firecracker: create, two snapshots, a
   pause and resume, a snapshot, a second pause and resume.

## Expected behavior

The second resume runs the guest with the memory it had at the second pause.

## Actual behavior

The second resume fails, or (in other runs) the step after it hangs:

```
r1.lifecycle.capture-again fail 8.52 the second resume: 500 operation_outcome_ambiguous: the VMM failed to resume a restored VM
r1.lifecycle.capture-again fail 180.0 no answer within 180 s (a hung step)
```

The restored VMM (`PUT /memory-layers {"layers":4}`, then the load and the resume):

```
Firecracker panicked at src/vmm/src/devices/virtio/block/virtio/worker.rs:130:34:
called `Result::unwrap()` on an `Err` value: InvalidAvailIdx { queue_size: 256, reported_len: 65303 }
```

`reported_len` is the ring's avail index less the device's saved next index modulo 2^16:
65303 = 65536 − 233, so the ring's page read zero against a saved index of 233.

## Analysis

Observed:

- The run passes with `written_pages = "off"` (the dirty log only) and fails every time with it on.
- The chain was composed right: the second pause's layer names the snapshot's layer as its parent,
  and the restore lent all four.
- The capture taken on pagemap (the snapshot after the first resume) recorded a long `discarded`
  list; the one taken on the dirty log after it recorded none.

Cause: `given_back` in `crates/vmm/firecracker/src/capture.rs` passed only the base to
`crate::written::given_back`, although `MappedSource` was built for a base or a local layer. A
restore over layers maps each run of a lent layer from that layer's file, so every such page the
guest had not written since the restore read as unmapped, hence given back. The node's plan marks a
given-back page owned zero in the new layer (`plan_memory` in
`crates/runtime/node/src/subsystems/local.rs`), which then hides the older layer's copy.

Issue 0032 showed the same panic signature (`reported_len` 65478, a ring read as zero) on a
handoff with rounds; its cause there was the publication's plan, fixed separately.

## Resolution

- `crates/vmm/firecracker/src/layers.rs`: `MemoryLayer::sources` answers, for each lent layer, its
  file's identity, the offset its runs map it at less their image offset, and whether the run table
  maps any of it; a layer mapped at two such offsets is refused.
- `crates/vmm/firecracker/src/driver.rs`: a restore records them on the VM's state
  (`mapped_layers`) before it lends the layers; a VM the driver adopted records none.
- `crates/vmm/firecracker/src/written.rs`, `mapped_sources`; `capture.rs`, `given_back`: a page
  mapped from the base or from a lent layer is not given back; a VM whose lent layers the driver
  does not know reads no given-back range.

Tests: `the_pages_a_lent_layer_maps_are_not_given_back` and
`a_vm_whose_lent_layers_are_not_known_reads_no_sources` (`written.test.rs`);
`each_layer_maps_at_its_payload_offset_and_one_no_run_maps_holds_no_data` and
`a_layer_mapped_at_two_offsets_is_refused` (`layers.test.rs`).

On the Lima VM, `r1.lifecycle.capture-again` passes four times in a row with pagemap on
(9.1 to 9.3 s), and its pagemap captures still record given-back ranges (three each):

```
r1.lifecycle.capture-again pass 9.34
r1.lifecycle.capture-again pass 9.14
r1.lifecycle.capture-again pass 9.12
r1.lifecycle.capture-again pass 9.21
```

## Proposed next steps

None: fixed.

## Acceptance criteria

- [x] `r1.lifecycle.capture-again` passes on the Lima VM with `firecracker_pagemap` on.

## References

- `crates/vmm/firecracker/src/capture.rs` (`given_back`), `crates/vmm/firecracker/src/written.rs`,
  `crates/vmm/firecracker/src/layers.rs`
- `docs/vmm/firecracker.md` ("Other calls"), `docs/node/memory/layers.md`
- Issues 0030, 0032
