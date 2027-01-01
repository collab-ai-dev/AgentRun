---
id: 66
title: "A Cloud Hypervisor capture into the node's staging directory seals its drives as `capture.d<i>.cow`, so the node cuts the live writer again"
type: bug
labels: [type/bug, area/vmm, area/node, priority/p1, needs/x86-kvm]
status: closed
opened: 2026-12-08
closed: 2027-01-01
milestone: M8
resolution: "fixed in 9d7fc575"
---

## Summary

The node captures a snapshot or pause into a staging directory `.<name>.tmp` and places it as
`<name>` afterwards. The Cloud Hypervisor driver named its hold with a private `hold_name`, which
refuses a name that starts with `.` and falls back to `capture`. So its cut sealed
`capture.d<i>.cow` and its manifest recorded `snapshot_dir: "capture"`. The node's hold then
looked for `<name>.d<i>.cow`, did not find it, and cut the drive itself with its in-process
updater. That updater seals the writer the VMM still serves, and is refused. Every snapshot
failed with a 409. Fixed in the working tree by the agent that ran the x86_64 regression.

## Environment

- Host: x86_64 bare-metal KVM, kernel 7.0, Ubuntu 26.04; Cloud Hypervisor v55 with AgentRun's series.

## Steps to reproduce

1. A Cloud Hypervisor kit on x86_64, with issue 0064's capture fixes.
2. `acceptance --exact r1.lifecycle.snapshot`.

## Expected behavior

A capture into `.<name>.tmp` seals into the hold `<name>`
(`agentrun_chains::names::hold_of_checkpoint`), as the Firecracker driver does. The node's hold
finds the drive already cut and keeps it.

## Actual behavior

```text
snapshot: 409 lifecycle_conflict: the start assembly failed to retain a capture's disks
1: 0: the disk chains failed to cut a drive, at crates/runtime/node/src/subsystems/local.rs
1: the drive update failed, at crates/runtime/chains/src/cut.rs
2: the disk chains failed to seal a writer
4: ".../deltas/vms/<id>.g1/drive-1.1.cow" is locked by another writer
```

## Logs and evidence

As above. After the fix, `r1.lifecycle.snapshot` and `r1.lifecycle.fork-8` pass on Cloud
Hypervisor on the x86_64 host.

## Analysis

The driver's tests capture into plain directory names (`checkpoints/snap1`), so the staging form
never reached them. The node's `NodeUpdater` assumes that "a VMM that applied the update already
left it sealed". That holds only when the driver's sealed name is the one the node computes.

## Proposed next steps

Working tree (not committed): `crates/vmm/cloud-hypervisor/src/ops.rs` `hold_name` uses
`hold_of_checkpoint` (the capture's sealed names and the manifest's `snapshot_dir`). A driver test,
`a_capture_into_a_staging_directory_seals_under_its_checkpoint_s_name`, captures into `.snap.tmp`
and checks `snap.d0.cow` and `snapshot_dir: "snap"`.

## Acceptance criteria

- [x] `r1.lifecycle.snapshot` passes on Cloud Hypervisor on the x86_64 host.
- [x] The R1 run on Cloud Hypervisor (issue 0001) passes its capture scenarios (run 4).

## Review against sandbox-lab (2026-12-08)

Sandbox-lab has no counterpart: its checkpoint directory is final (`snapshots/<operation>`), published by
writing its manifest last, so the hold name is the directory's name (`crates/vmm/cloudhv/src/driver/layers.rs:221-231`).

Verdict: the fix is correct and matches AgentRun's Firecracker driver.

Recommendation: drop `hold_name`'s fallback to `"capture"` and refuse with `NotApplied` (the fallback
recreates this bug silently for a name it cannot parse). Better: the node passes the hold name in the
capture request, so no driver parses directory names.

## Fix (2026-12-08)

`ops.rs` `hold_name` no longer falls back to `"capture"`. A checkpoint directory that no hold name derives
from is refused with `not_applied` before the pause. It is computed once, and the manifest uses the same
name. `tests/driver.rs` shows a capture into `.odd` refused, with no call made to the VMM.

The node still does not pass the hold name. That would need a new `CaptureRequest` field in
`agentrun-vmm-driver` and a change at every node and Firecracker call site. No wire change is involved,
but the work is outside this fix's files, so `hold_of_checkpoint` stays.

## References

- `crates/vmm/cloud-hypervisor/src/ops.rs` (`hold_name`, `Inner::capture`, the manifest's `snapshot_dir`)
- `crates/runtime/chains/src/names.rs` (`staging_name`, `hold_of_checkpoint`, `sealed_name`)
- `crates/runtime/node/src/subsystems/local.rs` (`seal_drive`, `NodeUpdater`)
- `crates/vmm/firecracker/src/capture.rs` (the Firecracker capture's sealed name)
- Issues 0064, 0065
