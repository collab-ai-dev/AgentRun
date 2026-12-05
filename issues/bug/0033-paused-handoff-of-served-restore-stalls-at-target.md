---
id: 33
title: "A paused handoff of a guest restored over served devices stalls at the target after the closure's import"
type: bug
labels: [type/bug, area/node, area/remote, platform/aarch64, priority/p1, needs/real-kernel]
status: closed
opened: 2026-12-05
milestone: M8
closed: 2026-12-06
resolution: fixed in the commit after 134d448 (a checkpoint over a served closure is published as extensions of its chains)
---

## Summary

On real Firecracker, an evacuation of a guest restored from a published snapshot over the remote
process's devices pauses and captures it on the source, the target imports the closure from the
source, and then nothing: the target starts no VMM and logs nothing, and the sandbox stays
`restoring` until the scenario's bound.

## Environment

- `feat/flat` at `61ca2f5`; Lima VM `agentrun` (aarch64, nested KVM), Firecracker v1.18.0-dev.

## Steps to reproduce

1. On the Lima VM, run `named.rounds-differential.restored` on real Firecracker (two nodes).
2. A published snapshot restores on the node that did not take it (issue 0031); its writer runs; an
   evacuation of that node moves it back.

## Expected behavior

The target restores the guest and it runs.

## Actual behavior

Source (`arq292ZH`):

```
13:28:11.665 agentrun_node::engine::fence: the admission fence closes reason="drain"
13:28:13.434 WARN agentrun_node::entry::pause: before_checkpoint had no answer … this guest does not run `run_hook` yet
13:28:13.461 INFO agentrun_node::entry::pause: the guest did not shed memory before its capture … does not run `reclaim_guest` yet
13:28:13.498 WARN agentrun_vmm_firecracker::capture: the given-back ranges were not read backend_id=fc-b52fdd592b84bce5-2 error=the VMM maps nothing of a memory file that holds data
```

Target (`arEmTL6L`), remote process:

```
13:28:17.125 agentrun_remote::service: a closure was imported from a peer attempt=01a2466421d9… artifact=art1-rk3qrv72-… objects=3 bytes=20222
13:28:17.141 agentrun_remote::service: a closure was imported from a peer attempt=01a2466421f0… artifact=art1-rk3qrv72-… objects=3 bytes=20222
13:28:33.057 WARN agentrun_remote::backing::table: a backing's tasks did not end in 10 s; abandoned key=rootfs backing ar1-rk3qrv72-…-1
```

The target's control log holds nothing from the import to its stop at 13:28:56; no VMM log of a
restore. The scenario's `until_state running` ended at 40 s: `last restoring`.

## Analysis

Not investigated. Observed: two imports of the same closure (two attempts); the source's capture
could not read the guest's given-back ranges because the guest's memory is a mapped device, not a
file the VMM maps; the root backing abandoned at the stop is the source's (`-1`, the restored
run's execution).

## Resolution

The stall was the target's VMM, not its node: the target restored over the imported closure and
its Firecracker panicked at resume (`balloon/mod.rs:105: The number of available virtio
descriptors 65532 is greater than queue size: 256!`) because its memory lacked the pages the
guest wrote on the source. With rounds proved on (issues 0030, 0032) the same scenario also took no
rounds (`the chain a guest's memory lies over is not held whole; it takes no round`).

A guest restored over the remote process's devices writes layers over them, and a capture of it
holds only those layers: the checkpoint keeps no `memory.base` and no drive image, only its served
record. The publication had no plan that extends the served chains, so the memory took the blob
path: the target got the source's layer file as if it were the whole memory, and every page the
guest did not write read as zero. The design recorded this as not built
(`docs/decisions/open-questions-mobility.md`, "A guest restored over a memory device, paused and
resumed"); the record now states the reading taken.

- `crates/runtime/node/src/entry/served_hold.rs` (new): before the node sends or rounds anything
  over a served closure, it holds the closure's chains whole in its publication store: each
  chain's document written from the served record (checked against its digest), each object the
  store lacks fetched from the durable origin by the copy the closure's grants name.
- `crates/runtime/publication/src/memory.rs`: `encode_layers_over` encodes the layers a guest
  wrote over a served memory device as one generation over the chain the device served.
- `crates/runtime/node/src/subsystems/local.rs`: the seal of a run over a served closure stands a
  hole of the chain's size for `memory.base` and for each drive image a served chain stands for,
  so the artifact's layout names each file. A start that opens no served device (a cold boot)
  refuses a drive the served record names instead of reading its hole.
- `crates/runtime/node/src/entry/publish.rs`: `served_memory_plan` (a sealed chain over the served
  one) and `served_disk_plan` (the sealed deltas as content-named layers over the served disk's
  chain) come before the plans over a local base. Memory over a served chain that no plan extends
  refuses the publication. The single-`.json` manifest fallback skips the served record.
- `crates/runtime/node/src/entry/remote.rs`: a target drops a served record the closure carries,
  which names the source's devices, and writes its own from the root it imported.
- `crates/runtime/node/src/entry/rounds.rs`: a guest over a served closure takes its rounds over
  the served chain, held whole first; a guest restored from a checkpoint the node published itself
  takes them over the chain that publication encoded (the migration design's "resumed from a
  checkpoint no publication carries" is the only case without a lineage).

Tests: `encode_layers_over`'s two tests (`crates/runtime/publication/src/memory.test.rs`);
`served_hold.test.rs`; `memory_layers_over_a_served_chain_are_published_as_one_generation_over_it`,
`memory_over_a_served_chain_no_plan_extends_is_refused_never_sent_as_its_hole`
(`publish.test.rs`); `a_checkpoint_over_a_served_disk_is_published_as_layers_over_the_served_chain`,
`a_start_that_opens_no_served_device_refuses_a_disk_the_checkpoint_stands_a_hole_for`,
`a_served_record_a_closure_carries_is_dropped_for_the_one_its_root_serves` (`remote.test.rs`);
`a_guest_restored_from_a_checkpoint_the_node_published_lays_its_first_round_over_that_chain`
(`handoff.test.rs`). A restore over a served memory device needs a block device, so the node's
fake cannot stand one on macOS; the real scenario covers that path.

On the Lima VM (real Firecracker), `named.rounds-differential.restored`:

```
agentrun_node::entry::served_hold: the chains a served closure stands on are held whole objects=7 bytes=12533181
agentrun_node::entry::rounds: a handoff's rounds ended … rounds=2 end="converged"
agentrun_node::entry::publish: a held capture's diff is encoded over its rounds …
1972 steps, 2 rounds; memory and disk equal the guest's log
```

It passed seven times running with the restore placed on the node that did not take the snapshot.
One run placed the restore on the node that took it: the guest ran over the node's own checkpoint,
whose record named no chain (only the publication's job did), so it moved with no rounds and the
scenario refused it. The new scenario `named.rounds-differential.restored-here` drains the other
node while the restore is placed, and passes with the fallback to the publication's chain:
`292 steps, 2 rounds; memory and disk equal the guest's log`.

With rounds off (`AGENTRUN_ACCEPTANCE_MIGRATION_ROUNDS=0`) the stop alone is published over the
served chain (`a checkpoint's memory layers are encoded over the chain its device served`) and the
moved guest's memory and disk equal its log. `r3.migration.running`, `r3.migration.paused`,
`r3.migration.interrupted-source`, `r3.evacuation`, `r3.host-loss` and `named.rounds-differential`
pass on the same build.

## Proposed next steps

None: fixed.

## Acceptance criteria

- [x] `named.rounds-differential.restored` moves the restored guest and passes on the Lima VM.

## References

- `crates/runtime/node/src/entry/` (handoff, pause), `crates/vmm/firecracker/src/capture.rs`
- Issues 0023, 0028, 0031
