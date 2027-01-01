---
id: 64
title: "A Cloud Hypervisor capture and restore hand the jailed VMM files its account cannot reach: every capture fails on a node that runs as root"
type: bug
labels: [type/bug, area/vmm, priority/p1, needs/x86-kvm]
status: closed
opened: 2026-12-08
closed: 2027-01-01
milestone: M8
resolution: "fixed in 4a82392e"
---

## Summary

A node that runs as root jails each Cloud Hypervisor VMM in its own account. Three steps of the
Cloud Hypervisor driver hand that VMM a path its account cannot open, so every snapshot, pause and
restore fails:

1. `vm.snapshot` names the node's checkpoint directory as its destination. The Landlock rules let
   the VMM make files only in its run directory's `vmm/` and `capture/`.
2. A cut's new writer (`vm.local-cow-update` switch) stays user 0's. The VMM opens it to read and
   write, and is refused.
3. A restore hard-links the checkpoint's `state.json` into its staging directory. The capture left
   that file `0600` and gave it back to user 0, so the restoring VMM cannot read it.
4. A restore whose memory is a served device (the startup recorder's) hard-links `/dev/ublkbN`
   into the delta directory (`EXDEV`). And a drive over a served device opens its base through an
   alias to `/dev`. The jail lets the VMM open neither, and grants `IOCTL_DEV` (the device's
   size) only in the run directory.
5. A VMM taken from the process stock was never given the VM's chain (`take` returned before
   `give_chain`). A node with a stock (`[pool.process]` above 0) would fail every start that
   takes one; the acceptance harness runs with no stock, so no run saw it.

The Firecracker driver already does each of these steps under the jail. The Cloud Hypervisor
driver's tests run unjailed, so none of them saw this. Fixed in the working tree by the agent that
ran the x86_64 regression.

## Environment

- Host: x86_64 bare-metal KVM, kernel 7.0, Ubuntu 26.04, 240 CPUs; the node runs as root with a
  VMM account base (`agentrund --setup-host`).
- Cloud Hypervisor v55 with AgentRun's series.

## Steps to reproduce

1. A Cloud Hypervisor kit (`AGENTRUN_ACCEPTANCE_BACKEND=cloud-hypervisor`), with issue 0063 fixed
   so that guests boot.
2. `acceptance --exact r1.lifecycle.snapshot`, then `--exact r1.lifecycle.pause-resume-memory`.

## Expected behavior

A capture's outputs reach the checkpoint, owned by user 0 once the request answers, and the VMM
reaches only its own files (`docs/vmm/jail.md`, "Run directory"). A cut switches the VMM to a
writer of its own account, as the Firecracker driver's updater does. A restoring VMM reads the
checkpoint's files through the VMMs' group.

## Actual behavior

Every scenario that captures failed: on the first run, `r1.lifecycle` pause-resume-memory,
snapshot, fork-8, capture-again, rollback and resize; `r1.guest.damon-reclaim`; `r1.startup.shed`;
and the `r1.restart` scenarios that capture. Each fix uncovered the next step's refusal.

## Logs and evidence

```text
1: vm.snapshot answered 500: ["Error from API","The VM could not be snapshotted","Cannot send VM snapshot",
   "Failed to send migratable component snapshot","Error creating VM config snapshot file","Permission denied (os error 13)"]
after (1): vm.local-cow-update answered 500: ["the drive d1 was not updated: open the writer of
   \".../deltas/vms/<id>.g1/drive-1.1.cow\" failed"]
after (1): VM Restore failed: Restore(MigrateReceive(Error opening VM state snapshot file
   ".../deltas/vms/<id>.g2/restore/state.json"  Caused by: Permission denied (os error 13)))
after (1)-(3) and issues 0065, 0066: r1.lifecycle.snapshot, pause-resume-memory, rollback, fork-8 ... ok
(4) restore failed (not_applied): /dev/ublkb1 cannot be linked into the staged checkpoint:
   Invalid cross-device link (os error 18)
(4) after a node in restore/: vm.restore answered 500: [..."Error opening snapshot file","Permission denied (os error 13)"]
(4) after the memory node: [..."Cannot open disk path", "open the device base of
   ".../deltas/vms/<id>.g1/drive-1.device" failed","Permission denied (os error 13)"]
after (4): r2.startup.recorded's recorder restores on Cloud Hypervisor (runs=21 pages=18944);
   its disk record is issue 0062's, as on Firecracker
```

Until the working tree's `with_causes`, the driver flattened an abandoned start's cause with its
`Display`, which for an I/O or backend error leaves out the reason: the log said only
`the VMM ... was ended: restore failed (not_applied)`.

## Analysis

- Patched Cloud Hypervisor opens `config.json`, `state.json` and `memory-ranges` with
  `create_new` (`vmm/src/vm.rs`, `vmm/src/memory_manager.rs`). So the design's form, outputs
  "made empty in a staging directory the VMM cannot reach and hard-linked in", does not fit this
  VMM: it refuses a file that already exists. The ruleset already grants the VMM file creation in
  `vms/<id>/capture/` (`crates/vmm/driver/src/jail/ruleset.rs`), and the spawn makes that
  directory. The fix uses that grant: the VMM makes its files there, and the node moves them in.
- Sharing the staged files with the VMMs' group (`0440`, or `0640` where the owner wrote) is what
  the Firecracker driver does with its linked state file (`FirecrackerHost::share`).

## Proposed next steps

Working tree (not committed), `crates/vmm/cloud-hypervisor`:

1. `capture.rs`: `STAGING_DIR`, `prepare_staging` (an empty `0700` directory of the VMM's
   account), `collect_staging` (moves each regular file into the checkpoint, given back to user 0;
   refuses a link or a name the checkpoint holds), `clear_staging`. `ops.rs` capture: the
   destination is `<run dir>/capture`; the files move once `vm.snapshot` answers; a failure clears
   the directory.
2. `ops.rs`: `LocalCowUpdater` takes the VMM's account and gives a switch's child to it first,
   at all three call sites (capture, `resume_held`, `cut_root`). `Inner::vmm_owner` answers the
   account where the node runs as root.
3. `restore.rs`: `share_staged` gives each file staged from the checkpoint to the VMMs' group to
   read; a memory file linked from elsewhere keeps its owner and mode. The restore calls it after
   `stage`.
4. `restore.rs` `make_device_node` and `MEMORY_DEVICE_NODE`: the restore makes a node of a memory
   device in the run directory (user 0, `0440`, the VMMs' group); `stage` names a device by a
   symlink in `restore/`, so the VMM's open resolves into the run directory. `device_nodes.rs`
   (as Firecracker's): each served alias of the chain directory gets such a node and is pointed at
   it.
5. `driver.rs` `take`: a stocked or a spawned VMM is given the chain and the device nodes
   (`give_vm`); a failure ends the VMM instead of leaking it. `with_causes` renders an abandoned
   start's cause with each source.

Tests: `capture.test.rs` (the move, a refused link, a refused existing name), `restore.test.rs`
(the shared modes; as root on Linux, a memory device staged as a name of its shared node),
`device_nodes.test.rs`, `driver.test.rs` (`with_causes`), and `tests/driver.rs` (the destination is
the run directory's `capture/` and the files land in the checkpoint).

Open: `device_nodes.rs` repeats Firecracker's module of the same name; both belong in
`agentrun-vmm-driver`'s jail module.

Open: the design's "Run directory" table describes only the Firecracker form. It should say that a
VMM which creates its outputs itself makes them in `capture/`.

## Acceptance criteria

- [x] `r1.lifecycle.snapshot`, `pause-resume-memory`, `rollback` and `fork-8` pass on Cloud
      Hypervisor on the x86_64 host.
- [x] The startup recorder's restore over a served memory device and a served root runs on Cloud
      Hypervisor on the x86_64 host.
- [x] A start that takes a stocked Cloud Hypervisor VMM runs (a run with `[pool.process]` above 0;
      2026-12-08, `AGENTRUN_ACCEPTANCE_POOL=2`, 17 of 17, see Verification).
- [x] A full Cloud Hypervisor acceptance run on the x86_64 host fails no scenario for a jail
      refusal (run 4: 54 passed, 18 failed for issues 0062 and 0067 to 0070).
- [x] A capture on a node whose data directory is another filesystem than its system directory
      succeeds: the staging directory is in the checkpoint's shard and no rename crosses filesystems
      (2026-12-08, see Verification).
- [x] The staging directory is user 0's again before any file moves, and a moved file is regular, has one
      link and is owned by the VMM's account, or the capture fails.
- [x] The memory device's node is readable by the VMM's own gid only.

## Review against sandbox-lab (2026-12-08)

Sandbox-lab (`crates/vmm/cloudhv/src/driver/vmm.rs`, `crates/vmm/core/src/vmm_dir.rs`, `core/src/chains/disk.rs`,
`core/src/readers.rs`; its issues 202 and 450; `docs/architecture/node/vmm.md`):

| Step | Sandbox-lab | This fix | Verdict |
|---|---|---|---|
| Capture outputs | `capture/` in the VM's **delta directory** of the checkpoint's shard, made at spawn `0700` user 0, lent to the account for the request (`lend_capture`) and taken back to user 0 before anything moves (`take_captured`); each file moves by `vmm_dir::take`: regular, `nlink == 1`, owned by the account, else the capture fails | `capture/` in the **run directory** (system disk), chowned to the account, never taken back; each file checked regular by `symlink_metadata`, then `chown` by path and `rename` | Sandbox-lab better |
| New writer after a cut | The child is given to the account before the VMM is told (`disk.rs:521-525`) | The same in `LocalCowUpdater` | Equivalent |
| Restore staging | Group read for good (`give_to_readers`) | `share_staged`: `0440`/`0640` to the group | Equivalent |
| Device aliases | A `mknod` node in the delta directory, `0440` `root:readers`, the delta directory granted `IOCTL_DEV`; no repointing | A node in the run directory and the alias repointed at it (`device_nodes.rs`, copied from Firecracker) | Sandbox-lab better |
| Memory device | `mknod` at `restore/memory-ranges`, group the VMM's own gid | A node in the run directory, group `account_group`, symlinked from `restore/` | Sandbox-lab better (own gid) |

Defects of the working-tree fix found by the review (verified in code):
1. **Cross-device rename.** The run directory is `<system_dir>/vms/<id>`; checkpoints are
   `<data_dir>/snapshots` and a data directory is "one on each disk" (`docs/node/README.md`). On a node whose
   data directory is another disk, `collect_staging`'s `fs::rename` fails with EXDEV and every capture fails;
   a whole-memory capture also writes the guest's memory onto the system disk. The x86_64 host has a root
   disk and two NVMe data disks, but run 4's acceptance nodes name no `data_dirs`, so the first data
   directory was the system directory and no capture crossed filesystems. Reproduced on 2026-12-08 with
   `AGENTRUN_ACCEPTANCE_DATA_DIR` (system directory on the root disk, data directory on an NVMe disk):
   `r1.lifecycle.snapshot` fails with `503 internal: ... the VMM failed to snapshot`, the node log's cause
   `Os { code: 18, kind: CrossesDevices, message: "Invalid cross-device link" }`. `docs/vmm/jail.md` already
   places capture outputs in "its `vms/<id>` of its shard's delta root".
2. **The directory stays the VMM's.** `capture/` is never given back to user 0, against `jail.md` ("each goes
   back to user 0 when the request answers"): a VMM can keep making files on the system disk.
3. **The move checks too little.** No owner or `nlink` check, and `chown` by path follows a symlink the
   VMM can swap in after the type check, since it still owns the directory.
4. **Repointed aliases can dangle.** A pin copies an alias's target (`crates/runtime/chains/src/hold.rs`
   `keep_device`), which then names a run directory removed with its VMM; `served_aliases` skips it silently.
   Firecracker's `device_nodes.rs` has the same exposure.
5. The memory device's node takes `account_group`, not the VMM's own gid.

Recommendation, in order:
1. Stage in `<delta dir>/capture` (the checkpoint's shard): grant make-file there instead of in the run
   directory; chown the directory back to `0:0` before moving; move each file only if regular, `nlink == 1`
   and owned by the account (port `vmm_dir::take`); clear the rest. For a stocked VMM this needs the delta
   directory named before the spawn (issue 0072).
2. Make the memory device's node group the VMM's own gid.
3. Later, with a `jail.md` change ("device nodes in the run directory" moves to the delta directory, granted
   `IOCTL_DEV`): make device aliases `mknod` nodes in the chain directory (`agentrun_chains` `bind`) and delete
   `device_nodes.rs` from both drivers.
4. Move `device_nodes.rs` into `agentrun-vmm-driver` meanwhile, so the two copies cannot drift.

Criteria added below. The status stays in-progress: the fix works only where the system directory and the
first data directory share a filesystem.

## Fix (2026-12-08)

Following sandbox-lab, the working tree now does this:

- `agentrun-vmm-driver` `jail/capture_dir.rs` (new) has `make`, `lend`, `take_back`, `take` and `clear`.
  The staging directory is `capture/` of the VM's delta directory, in the checkpoint's shard. The driver
  makes it at the spawn, mode `0700`, owned by user 0. It is lent to the VMM's account only for the
  `vm.snapshot` request, and is user 0's again before anything moves. `take` moves each named file
  (`config.json`, `state.json`, and `memory-ranges` where no layer is lent) only if it is regular, has
  `nlink == 1` and is owned by the account. Otherwise the whole capture fails and what moved is removed.
  Each moved file is set to `0:0`, and the rest is cleared.
- `ops.rs` capture:
  - It refuses with `not_applied` before the pause where the checkpoint and the staging directory are on
    different filesystems.
  - It refuses with `not_applied` before the pause where the VM has no delta directory.
- `ruleset.rs`: the run directory makes files only in `vmm/`. Each delta directory is granted
  `IOCTL_DEV`, and its `capture/` is granted `MAKE_REG`.
- Device aliases:
  - `jail/device_nodes.rs` (new, shared) turns each served alias in the chain directory into a `mknod`
    node in place (`0440`, user 0, `account_group`). Both drivers call it.
  - Both `device_nodes.rs` copies are deleted, and so is the repointing.
  - `chains` `Pin::keep_device` hard-links an alias that is a node.
- The memory device:
  - It is staged as `restore/memory-ranges`: a node whose group is the VMM's own gid
    (`StagedMemory::Device`).
  - `MEMORY_DEVICE_NODE` and the node in the run directory are gone.
- Design: `docs/vmm/jail.md` (the ruleset, device nodes, the run directory table, and that a data
  directory must not be `nodev`), `docs/vmm/cloud-hypervisor.md` (capture staging and memory device
  staging), `docs/node/disks/chains.md` (`capture/`).

Tests:

- `capture_dir.test.rs`, `device_nodes.test.rs` and `ruleset.test.rs`.
- `restore.test.rs`: run as root on Linux, the node's group is the VMM's own gid and the mode is `0440`.
- `hold.test.rs`.
- `tests/driver.rs`: the staging directory is `<chain>/capture`, a hostile symlink is refused, and a
  stocked VMM is taken and captured.

Each of these passed as root on the Linux VM. The cross-filesystem case and a `[pool.process]` run still
need a VM run.

## References

- `crates/vmm/cloud-hypervisor/src/ops.rs` (`Inner::capture`, `LocalCowUpdater`, `Inner::vmm_owner`)
- `crates/vmm/cloud-hypervisor/src/capture.rs` (`prepare_staging`, `collect_staging`)
- `crates/vmm/cloud-hypervisor/src/restore.rs` (`stage`, `share_staged`, `make_device_node`)
- `crates/vmm/cloud-hypervisor/src/device_nodes.rs`, `crates/vmm/cloud-hypervisor/src/driver.rs`
  (`take`, `give_vm`, `with_causes`)
- `crates/vmm/firecracker/src/capture.rs` (`ApiDriveUpdater`), `crates/vmm/firecracker/src/host.rs`
  (`give`, `share`)
- Issues 0001, 0063, 0065, 0066

## Verification (2026-12-08, x86_64 KVM host)

Cloud Hypervisor with patch 0035 installed in the kit, the kit's acceptance with the system directory on the root disk (`/var/lib/ars/…`, `vda`) and each node's data directory on NVMe (`AGENTRUN_ACCEPTANCE_DATA_DIR=/data/nvme1/ar/split/…`): `r1.lifecycle.*` (12, with
`snapshot`, `pause-resume-memory`, `rollback`, `fork-8`, `capture-again`, `resize`),
`r1.restart.s1-snapshot-at-entry`, `r3.migration.running` and `named.rounds-differential*` (3):

| Pool depth | Result | Scoreboard |
|---|---|---|
| 0 | 17 passed | `results/split-ch-p0.json` |
| 2 (stocked VMMs, a directory in each delta root) | 17 passed | `results/split-ch-p2.json` |

`scripts/privileged-tests.sh`: `agentrun-vmm-cloud-hypervisor --test spawn` passes as root.

## Verification (2026-12-08, run 5)

Run 5 on the x86_64 KVM host (2026-12-08, the working tree of issues 0053 to 0074, the kit rebuilt with Cloud Hypervisor patch 0035): full acceptance with one worker, Cloud Hypervisor 73 passed, 0 failed, 51 ignored in 15 min 41 s (run 4: 54 passed, 18 failed); Firecracker 73 passed, 0 failed, 51 ignored in 18 min 56 s. Each ignored scenario names its reason (simulated backend only, or not built yet). Scoreboards `results/{ch,fc}-run5.json` under the host's run directory.

No scenario of the Cloud Hypervisor run fails for a jail refusal. A stocked VMM's ruleset no longer names a store that does not exist yet: the daemon makes the tools, decoded and assembled-image stores and the scratch bases before it spawns any VMM, as sandbox-lab's `vmm_inputs` does (before: 1,200 `a ruleset grant names no file` warnings in run 5; after: none in 18 scenarios at pool depth 2).
