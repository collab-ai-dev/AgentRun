---
id: 313
title: "A restore does in a row what could overlap, and reads its checkpoint's manifest several times"
type: performance
labels: [type/performance, area/node, area/vmm, priority/p3]
status: closed
opened: 2027-01-01
closed: 2027-01-02
milestone: none
resolution: "measured: the wait for the memory device is about 0.8 ms and the repeated manifest reads below 0.2 ms of a 60 to 100 ms restore, so nothing is sent earlier"
---

## Summary

The steps of a restore run one after another on one thread. Its memory device is asked for only once the VMM process is claimed and its network stands, and the checkpoint's manifest is read and decoded anew by each step that needs it.

## Motivation

With full stocks and local files each step is short. With an empty stock the spawn takes tens of milliseconds, and the remote process could open the memory device meanwhile. A burst from one checkpoint decodes one manifest several times for each guest.

## Current behavior

- `lay_out_restore` (`crates/runtime/node/src/subsystems/local.rs`) sends the open of the memory device before it lays the disks out. It runs after the claim of the process and after the network.
- The open needs the VM's own directory only where the run maps a base file under the device.
- On Firecracker `describe_snapshot`, `validate_snapshot` and the restore itself each call `CheckpointManifest::read` (`crates/vmm/firecracker/src/driver.rs`), and the node describes the checkpoint in `crates/runtime/node/src/entry/create.rs` and again in `crates/runtime/node/src/restore/mod.rs`. Cloud Hypervisor's driver does the same with its manifest.
- Read from the phases of single restores of a small guest (Firecracker, no process in stock, the test host busy with
  nothing else): the check of the checkpoint takes 0.13 to 0.27 ms, the VMM's process 2.3 to 3.1 ms and the load of the
  snapshot 4.2 to 6 ms of the 60 to 100 ms until the guest answers. Reading the manifest once would save less than 0.2 ms
  of a restore.
- Read from eleven restores over served memory on the same host (2027-01-02, both VMMs; `perf` target, "a restore's layout"):
  the open of the memory device is sent in 0.06 to 0.18 ms, the disks take 1.3 to 12 ms, and the run then waits 0.06 to
  2.8 ms for the device, about 0.8 ms in the middle, of a restore of 60 to 100 ms.

## Proposed solution

Measure first: the phases of a start are timed already. Then send the open of a memory device that needs no directory as soon as the start is recorded, with a guard that closes the run at the remote process on every way out; and describe a checkpoint once and hand the description on.

## Alternatives considered

- A cache of manifests by path: a manifest is written again when the memory's form changes, so each use would have to look at the file anyway.

## Acceptance criteria

- [x] The wait for the memory device after the disks is measured. It is about 1 % of a restore: an earlier send, with a guard that closes the run on every way out, is not worth its risk.
- [x] The time the repeated reads of the manifest take is measured: below 0.2 ms of a restore.

## References

- `crates/runtime/node/src/engine/timing.rs`: the phases of a start.
