---
id: 74
title: "A Firecracker capture is refused on a node whose system directory and first data directory are different filesystems: its outputs are hard-linked from the checkpoint into the run directory"
type: bug
labels: [type/bug, area/vmm, priority/p1, needs/x86-kvm]
status: closed
opened: 2026-12-08
closed: 2027-01-01
milestone: M8
resolution: "fixed in 7ba350f3 and 8982f3d3"
---

## Summary

A Firecracker capture makes its outputs in the checkpoint directory (`<first data dir>/snapshots/…`) and
hard-links them into `vms/<id>/capture.<name>` of the run directory (`<system_dir>/vms/<id>`) for the
request. Where the system directory and the first data directory are different filesystems, which
`docs/node/README.md` allows ("Any filesystem"; data directories "one on each disk"), the link fails with
EXDEV and `crates/vmm/firecracker/src/capture.rs` `link` refuses every capture ("… is not on the filesystem
of the run directory; keep the checkpoints on the data directory's filesystem"). Found while fixing the same
defect on Cloud Hypervisor (issue 0064).

## Environment

- Commit: `b6f9ce9` plus the working tree (`feat/linuxvm`); found by reading the code. The Cloud Hypervisor
  counterpart was reproduced on the x86_64 host with `AGENTRUN_ACCEPTANCE_DATA_DIR`.

## Steps to reproduce

1. Run a Firecracker node with `system_dir` on one filesystem and `data_dirs` on another (acceptance:
   `AGENTRUN_ACCEPTANCE_DIR` on the root disk, `AGENTRUN_ACCEPTANCE_DATA_DIR` on an NVMe disk).
2. Run `r1.lifecycle.snapshot`.

## Expected behavior

The capture succeeds; nothing a capture writes crosses filesystems.

## Actual behavior

By the code: the capture is refused before the pause. To be confirmed by the run above.

## Logs and evidence

None yet.

## Analysis

- `docs/vmm/jail.md` already says what a capture writes goes "through hard links in its `vms/<id>` of its
  shard's delta root", but its Run directory table puts Firecracker's `capture.<name>` in the run directory.
- Cloud Hypervisor now stages in `capture/` of the VMM's directory in each delta root (issue 0064,
  `crates/vmm/driver/src/jail/capture_dir.rs`), lent for the request and taken back; Firecracker can link its
  outputs into the same directory of the checkpoint's shard.
- Firecracker's stock grants only the first data directory's VM directories (`delta_vms`).

## Proposed next steps

1. Link Firecracker's outputs into `capture/` of the VMM's directory in the checkpoint's delta root, using
   the shared jail module; grant that directory instead of the run directory's `capture.<name>`.
2. Give a stocked Firecracker VMM its directory in every delta root, as Cloud Hypervisor's.
3. Update `docs/vmm/jail.md`.
4. Run the reproduction above on Firecracker and Cloud Hypervisor.

## Acceptance criteria

- [x] `r1.lifecycle.snapshot`, `pause-resume-memory`, `rollback` and `fork-8` pass on Firecracker with the
      system and data directories on different filesystems (2026-12-08, see Verification).
- [x] No Firecracker ruleset grants the run directory a capture directory.

## Fix (2026-12-08)

Following the Cloud Hypervisor fix of issue 0064, and sandbox-lab's Firecracker capture, which also
hard-links the outputs it made into the VM's delta directory (`Outputs::made`). AgentRun puts the links
in `capture/` of the delta directory, not loose in it, so one directory serves both backends:

- **Capture** (`crates/vmm/firecracker/src/capture.rs`):
  - `staging_dir` picks `capture/` of the VM's delta directory and makes it where it is missing.
  - A checkpoint on another filesystem, or a VM with no delta directory, is refused `not_applied`
    before anything changes: before the rounds settle, before any file is made, before the pause.
  - The node still makes the state file, and the memory file where no layer is lent, empty in the
    checkpoint and gives each to the VMM's account.
  - It then lends `capture/` to that account (`capture_dir::lend`) and hard-links each file in.
    `PUT /snapshot/create` names them by their whole paths.
  - When the request answers, whatever it answers, the node takes `capture/` back to `0:0`
    (`take_back`), removes the links (`clear`) and gives the files back to user 0.
  - The VMM makes nothing there, so its ruleset adds no `MAKE_REG` (`capture_dirs` stays empty). The
    delta directory's grant covers `capture/`.
  - `RunDir::capture_dir` is gone.
- **Restore**, found while fixing the capture. It hard-linked `restore.vmstate` and `restore.memory`
  from the checkpoint into the run directory, so every Firecracker restore failed with `EXDEV` where
  the directories are apart, and `pause-resume-memory`, `rollback` and `fork-8` could not pass. It now
  links them into the VM's delta directory (`VmInner::delta_dir`) and names them by their whole paths
  (`RestoreInputs::state`). The links are removed on every failure path too.
- **Stock** (`host.rs`, `driver.rs`):
  - `NodeHostConfig::delta_roots` replaces `delta_vms`, and the daemon passes every data directory's
    `deltas`.
  - A VMM spawned before its VM is known gets `vms/<backend id>` in every root, each with its
    `capture/`. The first is its `delta_dir`, the others `other_delta_dirs`.
  - `start_process` keeps the own directory the VM is laid out in (`kept_own_dir`, matched by device
    and inode), or the first where the VM has no writer, and removes the others.
  - A VM laid out in none of them is refused `not_applied`, and the process ends, as on Cloud
    Hypervisor.
  - The reclaim and the end of an unused process remove the own directory in every root.
- **Shared module.** `jail/capture_dir.rs` gains `same_filesystem` and a module doc that covers both
  forms. This is backward compatible: Cloud Hypervisor's code is untouched and may adopt
  `same_filesystem` in place of its own.
- **Design.**
  - `docs/vmm/jail.md`: the ruleset row, the paragraph on what a VMM opens, the `capture.<name>` row
    removed, the `capture/` row for both backends, and a row for the restore links.
  - `docs/vmm/firecracker.md`: Restored paths, and a new "Capture outputs" paragraph.
  - `docs/node/disks/chains.md`, outside this fix's files: the `capture/` row and the restore links.

Readings taken:

- "The VMM's directory in the checkpoint's delta root" is the VM's delta directory: its writers' chain
  directory, else the own directory its start kept. A checkpoint goes to `snapshots/` of the VM's
  shard, and the ruleset names no other directory.
- An adopted VM with no writer has no known delta directory, so its captures are refused.
- `capture/` in a VM's chain directory is made at the first capture, not at every spawn: Firecracker's
  ruleset names no rule on it. This keeps a `mkdir` off each create's path. A VMM's own directories
  get it at their spawn.
- A failed `take_back` after the request only logs a warning. The checkpoint's files are the node's,
  and the VMM can make nothing in `capture/`.

Tests:

- `capture_dir.test.rs`: `same_filesystem`, and a lent link that goes while its file stays.
- `host.test.rs` (new): own directories in each root, made with `capture/`, and the kept directory.
- `capture.test.rs`: the staging directory, and the refusals for another filesystem and for no delta
  directory.
- `plan.test.rs`: the restore's state path.
- `tests/driver.rs`:
  - The capture's paths are `<chain>/capture/…`, the links are gone afterwards, and nothing named
    `capture` is in the run directory.
  - A checkpoint on another filesystem is refused before the pause, with no VMM call and no file. On
    the Linux VM the build's temporary directory is on NVMe and `/tmp` is tmpfs.
  - The restore links into the delta directory and removes the links.

Ran on macOS and on the x86_64 Linux VM (as root), all passing: `agentrun-vmm-firecracker` `--lib`
(117), `--test driver` (41), `--test proofs`, `--test early_block`; `agentrun-vmm-driver` `--lib`;
clippy `-D warnings` for both, the daemon and Cloud Hypervisor; Cloud Hypervisor `--lib` and
`--test driver`; the daemon `--lib`. Not run: `tests/spawn.rs` and `vmm-driver tests/cgroup.rs`, which
need privileges, and the acceptance reproduction above.

## References

- `crates/vmm/firecracker/src/capture.rs` (`link`, the run capture directory)
- `docs/vmm/jail.md`, `docs/node/README.md`
- Issues 0064, 0072

## Verification (2026-12-08, x86_64 KVM host)

The kit's acceptance with the system directory on the root disk (`/var/lib/ars/…`, `vda`) and each node's data directory on NVMe (`AGENTRUN_ACCEPTANCE_DATA_DIR=/data/nvme1/ar/split/…`), the same 17 scenarios on each backend
(`r1.lifecycle.*`, `r1.restart.s1-snapshot-at-entry`, `r3.migration.running`,
`named.rounds-differential*`):

| Backend | Pool depth | Result |
|---|---|---|
| Firecracker | 0 | 17 passed |
| Firecracker | 2 (stocked VMMs, a directory in each delta root) | 17 passed |
| Cloud Hypervisor | 0 | 17 passed |
| Cloud Hypervisor | 2 | 17 passed |

Scoreboards: `results/split-{fc,ch}-p{0,2}.json` under the host's run directory. Before the fix the
Firecracker capture failed with `EXDEV` on this layout. `scripts/privileged-tests.sh`:
`agentrun-vmm-firecracker --test spawn` and `--test binary` pass as root.
