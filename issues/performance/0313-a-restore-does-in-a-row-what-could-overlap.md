---
id: 313
title: "A restore does in a row what could overlap, and reads its checkpoint's manifest several times"
type: performance
labels: [type/performance, area/node, area/vmm, priority/p3]
status: open
opened: 2027-01-01
milestone: none
---

## Summary

The steps of a restore run one after another on one thread. Its memory device is asked for only once the VMM process is claimed and its network stands, and the checkpoint's manifest is read and decoded anew by each step that needs it.

## Motivation

With full stocks and local files each step is short. With an empty stock the spawn takes tens of milliseconds, and the remote process could open the memory device meanwhile. A burst from one checkpoint decodes one manifest several times for each guest.

## Current behavior

- `lay_out_restore` (`crates/runtime/node/src/subsystems/local.rs`) sends the open of the memory device before it lays the disks out. It runs after the claim of the process and after the network.
- The open needs the VM's own directory only where the run maps a base file under the device.
- On Firecracker `describe_snapshot`, `validate_snapshot` and the restore itself each call `CheckpointManifest::read` (`crates/vmm/firecracker/src/driver.rs`), and the node describes the checkpoint in `crates/runtime/node/src/entry/create.rs` and again in `crates/runtime/node/src/restore/mod.rs`. Cloud Hypervisor's driver does the same with its manifest.
- None of these costs was measured alone.

## Proposed solution

Measure first: the phases of a start are timed already. Then send the open of a memory device that needs no directory as soon as the start is recorded, with a guard that closes the run at the remote process on every way out; and describe a checkpoint once and hand the description on.

## Alternatives considered

- A cache of manifests by path: a manifest is written again when the memory's form changes, so each use would have to look at the file anyway.

## Acceptance criteria

- [ ] With an empty process stock, the wait for the memory device after the disks is shorter than before, by the node's own phases.
- [ ] A claim that fails after the open leaves no backing at the remote process.
- [ ] One restore decodes its manifest once.

## References

- `crates/runtime/node/src/engine/timing.rs`: the phases of a start.
