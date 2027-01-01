---
id: 62
title: "On the x86_64 host the startup recorder's root device serves no read: no startup checkpoint's disk chain carries a recorded order"
type: bug
labels: [type/bug, area/node, area/remote, platform/x86_64, priority/p2, needs/x86-kvm]
status: closed
opened: 2026-12-08
closed: 2027-01-01
milestone: M7
resolution: "fixed in 29ec571e"
---

## Summary

On the bare-metal x86_64 KVM host, with Firecracker and with Cloud Hypervisor alike, the restore that records a startup
checkpoint's first reads serves its whole run without a single read from its root device. The
memory order is recorded (about 22 runs of 19,000 pages), but the drive gets no prefetch list.
`r2.startup.recorded`, `r2.startup.hot` and `r2.discovery.peer` fail. On the Lima aarch64 VM the
same scenario recorded 42 ranges (issue 0045) and passed again with every r2 scenario (issue 0046).

## Environment

- Host: x86_64, 240 CPUs, KVM (`kvm_intel`), kernel 7.0, Ubuntu 26.04.
- Firecracker 1.18.0 (`firecracker_io_uring`, `firecracker_direct_io`, `firecracker_pmem_device`,
  `firecracker_read_advice` all enabled), ublk feature word `0x7ffff` (`ublk_user_copy` on).
- Guest kernel `firecracker-x86_64/vmlinux`; template root from the host-built root origin.

## Steps to reproduce

1. A host set up as issue 0057 says, Firecracker kit.
2. `acceptance --exact r2.startup.recorded --test-threads 1`.

## Expected behavior

The recorder's restore stands on the drive's served root device. The blocks its guest reads first
become the drive's recorded order: `disk_chain=` in the recorder's log line, and the published
two-layer chain names prefetch ranges (`docs/control-plane/templates.md`, "Startup checkpoints").

## Actual behavior

The served drive's device keeps a read record, and the record counts zero reads. The recorder
then left the drive without an order and logged nothing about it; the working tree now logs that
case.

## Logs and evidence

```text
INFO agentrun_node::entry::recorder: the recorder's root device read nothing to order: the drive keeps no order drive=1 record=true reads=0
INFO agentrun_node::entry::recorder: a startup checkpoint's first reads are recorded runs=22 pages=19064 disk_ranges=0 took_ms=3932
a published disk chain ... of 1073741824 bytes over 2 layers names 0 prefetch ranges of 0 bytes
WARN agentrun_remote::backing::table: a backing's tasks did not end in 10 s; abandoned key=rootfs backing <recorder>-1
r2.startup.hot:     the node that did not build the checkpoint warms its memory and disk chains hot: not within 240000 ms
                    (its fill: key=hot-rootfs-... objects=0 filled=0)
r2.discovery.peer:  the builder serves the reader a range: not within 10000 ms
```

Cloud Hypervisor on the same host, once issue 0064 let its recorder restore over the served
devices, gives the same answer:

```text
INFO agentrun_node::entry::recorder: the recorder's root device read nothing to order: the drive keeps no order drive=1 record=true reads=0
INFO agentrun_node::entry::recorder: a startup checkpoint's first reads are recorded runs=21 pages=18944 disk_ranges=0 took_ms=4047
```

Ruled out on this host:

- `lower_dax`: the same result with `[remote_block] lower_dax = "off"` (the capability logged
  `choice="off" enabled=false`).
- A regression from issues 0049 to 0052: the tree at `007e5ba` (before 0049), built and run on
  this host with the same kit, fails the same way.
- A silent fallback to a blob: the drive was encoded as a chain (two layers), and the device's
  record exists (`record=true`).
- The ublk read path: `RecordedDisk::read_at` is the only read method of `BlockBacking`, so every
  read the device serves is recorded.

## Analysis

Hypotheses, none verified:

1. The guest reads nothing from drive 1 after the restore: its page cache came back with the
   checkpoint's memory, and the r2 template names no reclaim steps. On the aarch64 guest something
   still read the upper drive. Check: read `/proc/diskstats` in the recorder's guest, or add
   `drop_caches` to the template's `startup_reclaim`, and rerun.
2. The recorder's VM reads drive 1 from somewhere other than the served device. The run stands
   on a root device (`ServedSubsystem::disk_reads` answers only then), but the restore could
   patch the drive to the local chain. Check: log each restored drive's path in the Firecracker
   driver.
3. A host difference in the drive path (io_uring engine, `O_DIRECT`) changes when the guest's
   reads reach the device. The node file exposes no `io_engine` choice to rule this out. Weaker
   now: Cloud Hypervisor's local COW engine reads the drive another way and records nothing either.
4. On this host the pmem proof holds, so the template's lowers are pmem (DAX) devices; on the
   nested aarch64 host it failed (issue 0035). The recorded drive is the overlay's upper on both
   (issue 0045's hot fill warmed "the overlay upper's whole two layers"), so the lowers' transport
   decides only through what the guest still reads from the upper. Check: rerun with the pmem
   device off as well as `lower_dax = "off"`.

## Proposed next steps

Working tree: the recorder logs a served drive whose device read nothing (`recorded_order`).

None yet: decide among the hypotheses first. Whatever the cause, the scenario's claim needs a
guest that reads its root after the restore; if the design accepts a startup checkpoint whose
guest reads no disk, `r2.startup.recorded` should say so rather than fail.

## Acceptance criteria

- [x] The cause is known: a guest that reads nothing, or a read that misses the device.
      (measured: a restored guest reads nothing from any of its drives; see "Measurement")
- [x] `r2.startup.recorded`, `r2.startup.hot` and `r2.discovery.peer` pass on the x86_64 host, or
      the design states what a startup checkpoint whose guest reads no disk records. On Cloud
      Hypervisor `r2.startup.distributed`, `r2.startup.read-ahead` and `r2.hydration.running` fail
      the same way ("no node logged the build's recorded reads").
      (run 5: all six named scenarios pass on both backends)

## Review against sandbox-lab (2026-12-08)

Sandbox-lab (`docs/decisions/DR-435`, `DR-491`, `DR-163`, `DR-211`; its issue 560) records first reads where a
restored guest actually reads: the memory chain's device, and since DR-491 each overlay **lower** served
through a recording device of the recorder's restore alone (`crates/runtime/sandboxlet/src/service/create.rs`
`spawn_recording_images`, `service/startup.rs` `record_first_reads_with`), published as its own
`ImageReadsV1` document that the hot fill brings (capped at 256 MiB an image). Its writable disk keeps **no**
record: an overlay's disk holds "the writable `upper/`, `work/` and `direct/` and next to nothing else"
(DR-163), and with a DAX lower the captured page cache is the upper's and the tools drive's only. Its issue
560 measured agent-ready p50 at `hot` from 434-692 ms to 161-311 ms (one template) with the image records.

Reading of this issue (inferred, not measured): reads=0 is what the design yields on a DAX node. The
restored guest already holds what it read of a nearly empty upper in the checkpoint's page cache, and its
file data comes from the lowers (DAX, or other drives with `lower_dax=off`), never drive 1. The 42 ranges on
aarch64 were ext4 metadata misses of an upper of 16,896 bytes (issue 0045).

Verdict: sandbox-lab is better. AgentRun serves and encodes drive 1 on every build for a record that is
empty by construction, and records nothing of the layer that serves reads.

Recommendation:
1. Confirm in one run: compare the guest's `/proc/diskstats` for `vdb` with the host's
   `/sys/block/ublkbN/stat`. Both 0 confirms the reading; guest reads the device did not see is a routing bug.
2. Design first (`docs/decisions/open-questions-node.md`, `docs/node/disks/remote-reads.md`): a startup
   checkpoint's writable disk carries no recorded order. Then drop `served_drive` and the disk half of
   `recorded_order` in `crates/runtime/node/src/entry/recorder.rs`, and make `r2.startup.recorded`, `r2.startup.hot`
   and `r2.discovery.peer` assert on the memory chain's ranges.
3. Then adopt DR-491 (needs `specs/` first: an `image_reads` field and a document like `ImageReadsV1`):
   serve each pmem lower of the recorder's restore from a recording key of its own, reuse `RecordedDisk` on those
   keys only, publish the records with the checkpoint, and give the hot fill a per-image cap.
4. Do not add `drop_caches` to make the upper record something: every restore would then pay those reads
   (sandbox-lab measured no gain, DR-211).

## Fix (2026-12-08)

Recommendation 2 is done: the design now states that a startup checkpoint's writable disk carries no
recorded order, and the code no longer serves or records the recorder's drive. Recommendation 1 (the
confirming run) is not done, so the cause is still the reading above, not a measurement.
Recommendation 3 is issue 0073.

Design pages changed:

- `docs/decisions/open-questions-node.md` ("The disk's record of first reads"): a new reading for a
  startup checkpoint, with the reason, the x86_64 and aarch64 readings, why the drive is not
  served, and why there is no `drop_caches`.
- `docs/artifacts/remote-reads.md` ("The record of first reads"): the intro names pages only. The
  disk-chain row of the table says nothing records the disk, and a paragraph gives the reason.
- `docs/control-plane/templates.md` ("Startup checkpoints", step 7 and "Limits"): the recorder
  records memory only, so a `hot` node warms nothing of the writable disk.
- `docs/node/remote-process.md` ("Hot data"): the disk job warms only what the chain's prefetch
  list names. A fresh boot keeps the image's own hint when the chain names no record.

Code changed:

- `crates/runtime/node/src/entry/recorder.rs`:
  - Removed `served_drive`, `keep_disk_order`, `recorded_disk_key`, `parse_recorded_disk`, the
    disk half of `Recorded`, and the `disk_chain`/`disk_ranges` fields of the log line.
  - The recorder restores over the checkpoint's own served closure, or over its local chains when
    it has none. `run_recorder` and `settle_record` return the memory runs only.
- `crates/runtime/node/src/entry/publish.rs`: `disk_plan` publishes a locally held drive as
  `DiskPlan::Local` with `recorded: None`, so its document names no prefetch list.
  `recorded_disk_chain` and `local_drive` are removed.
- `crates/runtime/node/src/entry/delete.rs`: no longer deletes the removed metadata key.
- `crates/runtime/node/src/subsystems/assembly.rs` and `local.rs`:
  - Removed `StartAssembly::disk_reads`.
  - Removed the "whole drive" path of `lay_out_disks`: a served drive with no hold above its
    device.
- `crates/runtime/publication/src/record.rs`, `encode.rs`, `disk.rs`: removed `DiskPlan::Sealed`
  and its helpers (`sealed_chain`, `stored_document`, `with_prefetch`, `held_whole`).
- `crates/tools/bench/tests/acceptance/r2.rs`:
  - `r2.startup.recorded` checks that the memory chain the recorder's log names is published with
    prefetch runs. It prints the disk chains and asserts nothing about them.
  - `r2.startup.hot` waits for the memory chain's hot fill only.
  - `r2.discovery.peer` waits for a reader's memory hot fill that fetched bytes, and for its range
    hints to name the builder. Only then does it fill the memory chain whole and expect the builder
    to serve a range.

Readings taken:

- A build that booted over a served root (no realization held, or
  `remote_block.serve_overlay_startup_builds`) keeps its served drive. Its capture still carries
  the boot's record, through the general cut mechanism (`keep_disk_reads`, `drive-<i>.reads.json`).
  Nothing at publication marks a startup checkpoint, and that mechanism is what any cut over a
  served disk uses. This matches sandbox-lab, where served-root builds still record.
- A drive the build kept locally is always encoded over its image (`DiskBase::Image`), so its
  document now names no prefetch list. Only a served drive is encoded over a parent chain, and there
  the general cut rule still applies: the record if there is one, otherwise the parent's hint.
- Publication jobs persisted by an earlier build with a `sealed` disk plan, and `recorded-disk:`
  metadata keys, are no longer read. Neither is migrated (pre-release).

Tests:

- Local (macOS): `cargo test -p agentrun-node` (712 passed) and `-p agentrun-publication` (100, 7
  and 3 passed). Clippy with `-D warnings` is clean on both crates.
- VM: the same crates passed clippy and tests.
- `verify.py --only code-rules,doc-references,dependency-policy,unused-dependencies,anyhow-boundary`
  passes. `format` fails only in files other agents are editing.
- `agentrun-bench`: clippy with `-D warnings` is clean on both hosts. On macOS, with the simulated
  backend, `r2.startup.recorded`, `r2.startup.hot` and `r2.discovery.peer` pass. Their real-backend
  checks are skipped there.

Still open: the confirming run (recommendation 1), and the acceptance runs of the three scenarios on
the x86_64 host with both VMMs. No criterion below is proven by unit tests.

## References

- `crates/runtime/node/src/entry/recorder.rs` (`recorded_order`, `served_drive`, `settle_record`)
- `crates/runtime/node/src/subsystems/served.rs` (`disk_reads`)
- `crates/runtime/remote/src/driver/mod.rs` (`RecordedDisk`, `DeviceBacking::flush_reads`)
- `crates/tools/bench/tests/acceptance/r2.rs` (`startup_recorded`, the hot and peer scenarios)
- Issues 0035, 0045, 0046, 0057, 0061, 0064

## Verification (2026-12-08, run 5)

Run 5 on the x86_64 KVM host (2026-12-08, the working tree of issues 0053 to 0074, the kit rebuilt with Cloud Hypervisor patch 0035): full acceptance with one worker, Cloud Hypervisor 73 passed, 0 failed, 51 ignored in 15 min 41 s (run 4: 54 passed, 18 failed); Firecracker 73 passed, 0 failed, 51 ignored in 18 min 56 s. Each ignored scenario names its reason (simulated backend only, or not built yet). Scoreboards `results/{ch,fc}-run5.json` under the host's run directory.

The first criterion stays open: the reading taken (the guest reads its root from the page cache its checkpoint restored) is not measured, and the design no longer records the writable disk, so the scenarios no longer depend on it.

## Measurement (2026-12-08)

Recommendation 1, done on Cloud Hypervisor. A sampler on the host polled every VMM's API socket every 0.25 s during
`r2.startup.recorded` and `r2.startup.hot` (kit binaries, no code change; both scenarios passed). It read `vm.info`
for the disks and `vm.counters` for each virtio-block device. A block device's counters are not part of
Cloud Hypervisor's saved state, so a restored VM starts them at zero: what it shows is what the guest reads after the
restore.

| VM | `d0` tools (raw, ro) | `d1` upper (local COW) | `d2` lower image (raw, ro) |
|---|---|---|---|
| Cold boot of the template (each build, 2 runs) | 22 reads, 5.5 MB | 76 reads, 324 KB, 1 write | 18 reads, 1.5 MB |
| Restore of its startup checkpoint (4 VMs: the recorders and the other nodes' creates) | 0 reads | 0 reads, 3 writes | 0 reads |

Cause: hypothesis 1. A restored guest reads nothing from any of its drives during its whole run. Everything it
reads is in the page cache that came back with the checkpoint's memory. No read misses the device; there is
nothing to read. The memory chain records the pages (`runs=22 pages=18958`, `runs=23 pages=19070` in the same run).

Also seen: on Cloud Hypervisor the lower is a read-only virtio-blk disk (`d2`), not a pmem device (`vm.info` lists
none), and its restore reads nothing from it either. So a record of an image's first reads (issue 0073) is empty as
well for this template: it pays only where a template's startup work reads image files after the restore.

Firecracker was not sampled this way (its block metrics go to a metrics file the node does not configure). It
recorded `reads=0` on the served device before the fix, the same answer.

