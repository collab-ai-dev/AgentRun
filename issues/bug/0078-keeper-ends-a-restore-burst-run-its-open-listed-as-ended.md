---
id: 78
title: "A keeper ends runs of a restore burst: a backing whose open runs is listed as ended, or closed as unheld, and the verdict lands once the row runs"
type: bug
labels: [type/bug, area/node, area/remote, priority/p1, needs/x86-kvm]
status: closed
opened: 2026-12-09
closed: 2027-01-01
milestone: M8
resolution: "fixed in 6da4b306"
---

## Summary

In a burst of 8 restores of one startup checkpoint over served devices (Firecracker, x86_64 KVM
host), runs failed in two ways. In the first, one restore was refused because its root device's
base could not be opened. In the second, 3 or 4 runs that had restored and resumed were ended with
`backing_lost` some seconds after they ran. Both come from the keeper, which judges the remote
process's backings every second, meeting a backing whose open has not answered yet:

1. **Closed as unheld.** The node registered a served run with `ServedRuns` only after its backing's
   open answered. A keeper pass that listed the backing earlier found no execution holding it and
   closed it. The open then answered with a device the close was taking down, and the VMM could not
   open the device base.
2. **Listed as ended.** The remote process's `List` marked a backing ended whenever its records
   named no backing the process served. An open writes its records before it serves, so a backing
   whose open was still running was listed `ended`. The keeper's verdict then waited on the
   sandbox's lock, which the restore held, and ended the run once the restore committed it
   `running`. A single keeper pass took 17 s, waiting on each restore's lock in turn.

This was found while measuring issue 0073, where the restores map shared image devices and their
opens take longer. Nothing in the image-device change causes it: any open that outlasts a keeper
pass's listing hits it.

## Environment

- Commit: `b6f9ce9` (feat/linuxvm) plus the working tree of issue 0073
- Host: Intel Xeon Platinum 8582C, bare metal, KVM, kernel 7.0, ublk with user copy
- Backend: Firecracker v1.18.0-dev with its patch series, a two-node cell over a filesystem origin
  delayed 30 ms a read (a scratch patch, not committed)

## Steps to reproduce

1. Build a startup checkpoint on one node of a two-node cell, and keep the other node from holding
   its template, so restores there map served devices.
2. Create 8 sandboxes of it at once on that node, then exec in each.

## Expected behavior

Each restore commits a running run that stays running. A backing whose open is still running is
neither closed as unheld nor listed as ended. A verdict ends only a run whose backing ended.

## Actual behavior

The first failure mode (before the hold fix):

```text
WARN agentrun_vmm_firecracker::driver: why the node abandoned the start operation="restore" cause=0: PUT /snapshot/load: the VMM answered 400: ... Local COW error: The local COW engine: open the device base of ".../vms/fc-...-7/drive-1.device" failed
WARN agentrun_node::entry::death: a backing was lost; its run ends sandbox=ar1-...-iq5dkzc8 execution=1
```

The second failure mode, with the remote process's listing instrumented (a scratch log line):

```text
17:14:21.491 WARN agentrun_remote::backing::table: scratch: listed ended key=rootfs backing ar1-...-1 id=1839872032908290 recorded_ended=false reason=None
17:14:30.797 WARN agentrun_node::entry::death: a backing was lost; its run ends sandbox=ar1-...-xlab7jhd execution=1
17:14:38.831 WARN agentrun_node::entry::death: a backing was lost; its run ends sandbox=ar1-...-xlab7jhd execution=1
17:14:38.872 WARN agentrun_daemon::keepers: a keeper ended a run ... reason=Ended   (x4, one pass)
```

`reason=None`: no served entry of the key exists yet, and its records do not say ended. The open of
the key was still running.

## Logs and evidence

| Run | Burst | Restores refused | Runs ended `backing_lost` |
|---|---|---|---|
| Before any fix | 8 | 1 | 3 |
| Hold from the open only | 8 | 0 | 4 (each of two rounds) |
| Hold, listing and keeper fixes | 8 | 0 | 0 (each of two rounds) |

Control run with the image decoded on the restorer (shorter opens): 8 of 8 usable before any fix.

## Analysis

Fixed in the working tree (not committed):

- `ServedRuns::open_memory`, `open_disk` and `open_lowers` (`crates/runtime/node/src/subsystems/served.rs`)
  hold the run before they ask for the open (`hold_from_open`). A lay-out that fails closes the run,
  and the hold goes with it. Test: `a_run_holds_its_backings_while_their_opens_run`.
- `Backings::list` (`crates/runtime/remote/src/backing/table.rs`) lists a backing whose key an open or
  a close holds as not ended (`ended_since`). It looks at the key's lock before the served entries,
  because an open serves its backing before it lets the lock go. Test:
  `a_backing_whose_open_runs_is_listed_but_not_ended` (the fake driver gained a gate on its opens).
- `Engine::end_lost_backing` (`crates/runtime/node/src/entry/death.rs`) leaves a run whose row does
  not run at once, before it takes the sandbox's lock. A later pass judges that run once it runs, and
  no pass waits out a start. Test: `a_lost_backing_of_a_run_that_does_not_run_waits_on_no_lock`.

Each test fails without its fix. The design records the rules: `docs/contracts/node-channels.md`
(`List`) and `docs/node/remote-process.md` (The keepers).
