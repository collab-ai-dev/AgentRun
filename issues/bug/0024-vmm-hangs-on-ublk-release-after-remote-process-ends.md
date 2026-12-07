---
id: 24
title: "A VMM restored over ublk devices hangs on exit once its remote process is gone; the devices stay"
type: bug
labels: [type/bug, area/remote, area/vmm, priority/p2]
status: closed
opened: 2026-12-04
milestone: M8
closed: 2026-12-05
resolution: fixed in df5b339 (the harness ends a real node's VMMs before its remote process); verified on real Firecracker
---

## Summary

After real-Firecracker R3 runs whose targets restored over the remote process's ublk devices,
three Firecracker processes stayed as zombies. Each zombie has one thread in uninterruptible sleep
in `bdev_release`. Ten ublk devices stayed on the host with no process holding them. The harness
cleanup (killing every acceptance process, then removing the node directories) cannot remove
either. They stay until the devices are deleted or the VM reboots.

## Environment

- Commit: `164bd0a` plus the uncommitted work of agent `regress`.
- Host: Apple M3, macOS 26.5.2; Lima VM `agentrun` (vz, aarch64, nested KVM), uptime 15 h.
- Backend: Firecracker v1.18.0-dev; the remote process serves ublk devices
  (`serves_devices=true`); guest memory 512 MiB, disk 1 GiB.

## Steps to reproduce

1. Run the R3 scenarios on Firecracker (`r3.migration.running`, `r3.migration.paused`,
   `r3.evacuation`) so that targets restore over memory and root devices.
2. End the run the way the harness's cleanup does: SIGKILL the harness and every `agentrund`,
   then remove the node directories.
3. `ps -eo pid,stat,cmd | grep firecracker`, `ls /dev/ublkb*`.

## Expected behavior

Each VMM exits, and each device of a process that ended is deleted, either by the process at its
end or by the next process's take-back.

## Actual behavior

```text
1910207 1 Zl [firecracker-mmi] <defunct>     (one thread D, folio_wait_bit_common)
1916553 1 Zl [firecracker-mmi] <defunct>
1925610 1 Zl [firecracker-mmi] <defunct>
[<0>] folio_wait_bit_common / __folio_lock / truncate_inode_pages_range / blkdev_flush_mapping /
      blkdev_put_whole / bdev_release / blkdev_release / __fput / task_work_run / do_exit
/dev/ublkb0 … /dev/ublkb9  (sizes 1 GiB and 512 MiB; no process holds a ublk node)
```

## Analysis

- Hypothesis: the VMM exits while a read of a page it mapped from the memory device is still in
  flight. Its server, the remote process, was killed first, so the I/O never completes. The
  closing `bdev_release` then waits forever on the locked folio. The devices are kept for user
  recovery, so the kernel neither fails the I/O nor deletes them.
- The harness removes the run directories that a later remote process's take-back would read
  (`the backings of an earlier process are taken back reopened=0 ended=0 removed=0`), so nothing
  is left to delete the devices.
- This shows up only on a node that serves devices. Earlier real runs never restored a target over
  devices, so they ended with no device left.

## Proposed next steps

1. Have the harness cleanup end the VMMs before the remote processes, or delete every ublk device
   that a run's remote processes added (`DEL_DEV` through `/dev/ublk-control`).
2. Check the product path. A remote process that ends with backings open should not leave a VMM
   unkillable: a recovery timeout (`UBLK_F_USER_RECOVERY_FAIL_IO`) or the take-back deleting
   devices with no record.

## Acceptance criteria

- [x] After a real R3 run and its cleanup, no Firecracker process and no ublk device of the run
      remain.

## References

- `crates/runtime/ublk/src/lifecycle.rs`, `crates/runtime/remote/src/driver/`
- Issue 0023 (the run that left them), issue 0016

## Updates

- 2026-12-04: the Lima VM was restarted to clear the residue (5 `firecracker` processes in D state
  and 26 `/dev/ublkb*` devices before the restart, none after). This clears the environment only;
  the product defect (a VMM over ublk devices hangs on exit once the remote process is gone, and the
  devices are not deleted) stays open.

## Progress

**The harness's cleanup now ends a real node's VMMs first.** `Node::drop`
(`crates/tools/bench/tests/acceptance/node.rs`) `SIGKILL`s every VMM of the node's cgroup tree and
waits at most 10 s for their leaves to empty (`RealHost::end_vmms` in `real.rs`) before it stops
the control, network and remote processes. A VMM therefore exits while the remote process still
serves its memory and disk devices, so its last `bdev_release` flushes against a live server
instead of waiting on a folio no server will ever unlock, which is what left the zombies.

The product path is unchanged, as the design intends: a device whose server dies is kept, never
deleted, so a new remote process can recover it (`UBLK_F_USER_RECOVERY`), and a stopping process
leaves its kept devices with their records for the next one to delete. The cleanup that removes a
node's directory removes those records too, so devices a run leaves can still stay on the host
until reboot. Deleting them needs either the harness to run the node's remote process once more
before it removes the directory (its start deletes recorded devices whose server is gone) or a
`DEL_DEV` of the recorded IDs; neither is verified yet.

Not yet verified: a real Firecracker R3 run on the Lima VM, then `ps` and `ls /dev/ublkb*`.

## Resolution

Verified on the Lima VM `agentrun` (aarch64, nested KVM), Firecracker v1.18.0-dev with the remote
process serving ublk devices, at `208e214` plus the harness fix (`df5b339`): `r3.migration.running`,
`r3.migration.paused`, `r3.migration.interrupted-source` and `r3.evacuation` passed (4 of 4, 17 to
36 s each), and after the harness's cleanup `ps` showed no Firecracker process and `/dev/ublkb*`
held no device. The VMMs now end while their remote process still serves their devices, so no
`bdev_release` waits on a folio no server will unlock.

The product path stays as the design has it: a device whose server dies is kept for recovery by
the next remote process, never deleted, and a stopping process leaves its kept devices with their
records for the next one. A cleanup that removes a node's directory with devices still kept would
leave them until a reboot; the harness no longer does that, since every VMM ends first.

