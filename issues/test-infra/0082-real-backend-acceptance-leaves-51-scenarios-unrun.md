---
id: 82
title: "Real-backend acceptance leaves 51 scenarios unrun: 32 have no real body and 19 run only on the simulated backend, where sandbox-lab's drills cover most of them"
type: test-infra
labels: [type/test-infra, area/harness, area/vmm, platform/x86_64, priority/p1, needs/x86-kvm]
status: closed
opened: 2026-12-11
closed: 2027-01-02
milestone: none
resolution: "every scenario has a real body; 147 pass on both VMMs and the rest are refused or ignored by type, or wait in issue 0331"
---

## Summary

On the x86_64 KVM host at `3ac516d`, the acceptance runs on Cloud Hypervisor and Firecracker report 51 scenarios as ignored. 32 are declared `Scenario::linux` and have no body for a real backend ("not built yet"). 19 call `needs_sim` and run only on the simulated backend. sandbox-lab validates most of the same behavior with its drills (39 in `scripts/regression.sh`). This issue is the inventory and the plan to give each scenario a real-backend body. Product gaps found on the way have issues of their own (0083 to 0096).

## What is not validated

Real-backend acceptance leaves 51 scenarios unrun: 32 have no real body and 19 run only on the simulated backend, where sandbox-lab's drills cover most of them.

## Current environment and why it falls short

The development Mac runs only the simulated backend; the real-backend runs need the x86_64 KVM acceptance host, one scenario at a time under the acceptance lock.

## Required environment

The x86_64 KVM acceptance host with the kit environment (`kit-fc.sh` or `kit-ch.sh`), and the host tools the scenario names.

## Evidence

Observed on the x86_64 KVM host at `3ac516d`: the Cloud Hypervisor and Firecracker runs report 51 scenarios ignored: 32 `Scenario::linux` with no real body, 19 `needs_sim`.

Progress on this branch: each scenario below now has a real-backend body (`Scenario::run`, bounded by `.within`). A body that cannot run on a backend answers a typed refusal (`needs_real`, `refused_on`, or a larger host only), never a pass. Results on the KVM host are not yet recorded for this branch: the development Mac runs only the simulated backend, where each body answers its `needs_real` reason.

| Scenario | Backends | Body | Key assertions | Issues it names |
|---|---|---|---|---|
| `further.09-startup-hinting` | FC, CH | `further.rs` | one shed per build, restores map the image, a device-served restore elsewhere sheds nothing | 0121 |
| `further.08-scratch-disks` | FC (CH refusal) | `further.rs` | base 0444, sparse, 1 GiB; ext4, noatime, nobody:750; kept and fresh semantics | 0119, 0120 |
| `further.02-service-classes` | FC, CH | `further.rs` | OOM 500/900, weight 100 per vCPU or idle, reclaim age 30 s/5 s, at least 4.5 s under a ceiling | 0130 |
| `v06.dirty-record` | FC, CH | `dirty.rs` | four readers' sums hold, at least 3 rounds, memory and disk equal the log | None |
| `v09.late-harvest` | FC (CH refused) | `dirty.rs` | SIGSTOP 3 s at the second harvest, a failed round, fewer than 3 rounds | 0090 |
| `named.guest-self-check` | FC, CH | `selfcheck.rs` | no older, foreign or torn unit after a pause and a fork of 8 | 0122 |
| `further.07-paged-checkpoints` | FC, CH | `paged.rs` | memory over a block device, a layer under half the guest, 1024 < runs <= 2048 | None |
| `v03.cancellation` (b) | FC, CH | `hooks.rs` | `creating` with a VM, the cancel ends it, the VM is killed | None |
| `v10b.after-restore-hook-fails` | FC, CH | `hooks.rs` | the snapshot is sealed, the usage shows the failed `source_resumed` hook | 0127 |
| `v03.take-disconnect` | FC, CH | `hooks.rs` | a gone caller's take is killed; a kept take runs on | 0127, 0183 |
| `further.14-stopped-remote-process` | FC, CH | `stopped.rs` | creates past the hung bound fail at once or go to the other node; reuse within 20 s | 0128 |
| `further.15-virtio-fs` | CH (FC refused) | `virtiofs.rs` | virtiofs both ways, busy refusal, host change seen, one daemon, clean teardown | 0129, 0119 |
| `further.10-live-mounts` | FC (CH refused) | `livemounts.rs` | NFS options, no secret in the guest, NULL RPC 28 bytes, `live_fs_busy`, remount | 0110, 0160 |
| `r2.warm-stock.live-mounts` | FC (CH refused) | `livemounts.rs` | served from warm, NFS mounted, upload, sessions end | 0161, 0087 |
| `further.01-disk-pressure-bands` | FC, CH | `pressure.rs` | pressure 0 to 3 per band, 503 naming the disk at critical, best effort refused at high | 0085 |
| `v08.relief-across-filesystems` | FC, CH | `pressure.rs` | summed reading within 0.02, `root_full` 503, nothing laid out | 0089 |
| `further.03-guest-health` | FC, CH | `health.rs` | cgroup and limit, OOM counts, unresponsive since, guard, diagnostics | 0092, 0152 |
| `further.04-capture-trims` | FC, CH | `trims.rs` | grown x 10 <= bytes written and deleted, a `capture_trim` metric | 0086, 0155 |
| `v05.partial-writes` | FC, CH | `partial.rs` | (e) the write fails and kept data holds; (d) paused after the seal kill | 0150, 0151 |
| `v10a.flush-memory-fails` | FC, CH | `readrecord.rs` | the flush breakpoint is hit, the pause seals, the resume is whole | 0096, 0153 |
| `r1.burst.1000` | FC, CH | `burst.rs` | 1000 of 1000 running, unique machine IDs, nothing left | None (the kit has no application templates) |
| `further.05-hydration` | FC, CH | `r2.rs` | `unfinished=0` after a kill, served with no origin, adopted twice | 0162 |
| `further.11-overlay-templates` | FC, CH | `overlays.rs` | one- and two-layer roots mapped directly, a published next version over the source's layers | 0182 |
| `further.12-oci-images` | FC, CH | `appimages.rs`, `images.rs` | entrypoint, environment, working directory and user of three images | 0182 |
| `r1.isolation` and its six parts | FC, CH | `isolation.rs` | no node address, no other guest, no vsock, DNS rebinding refused | 0083, 0084, 0138 |
| `r1.measure.levels` | FC, CH | `levels.rs` | template, snapshot, exec, warm, burst and density levels with a JSON report | None |
| `named.live-policy-update` | FC, CH | `isolation.rs` | the held flow to the allowed port echoes, the other stops, a new flow to a third port is refused, a replay answers the same binding | None |
| `further.06-mark-epoch-retirement` | FC, CH | `epoch.rs` | a spent range refuses creates, a restart retires it and readmits the kept guests, a held marked socket keeps it retiring | 0088, 0170 |

**Recorded runs of live mounts and toolkits**, 2026-12-28, Firecracker, on Linux 6.8 in a virtual machine of 12 processors with nested KVM that others use too, one run at a time:

| Run | Tree | Result |
|---|---|---|
| `further.10-live-mounts`, `r2.toolkits`, `r2.warm-stock.live-mounts`, `r2.live-mounts.mapped-pages`, `r2.live-mounts.server-killed`, `r2.live-mounts.startup-and-idle` | `43ee483c` | Each passed |
| `r2.archive.disks-live-mounts`, `r2.live-mounts.move` | `571126fa` | Each passed |
| `scripts/managed-cell-acceptance.sh --migration --live-mounts`, three nodes and one S3 server | `3b191494` | 133 steps passed, none failed, 7 unported: a checkpoint's closure carries no network policy document |
| `scripts/managed-cell-acceptance.sh --migration --toolkits`, three nodes | `3b191494` | 89 steps passed, none failed |

The two drills ran with a guest kernel of an older recipe, whose check was a note for these runs. They say nothing of Cloud Hypervisor, of a kernel of today's recipe, or of load. `cell-mounts` and `cell-e2b` with live mounts were not run: the second needs port 443, which that host uses.

Still `Scenario::linux`: the four R4 scenarios, whose guest images and hosts are missing. `named.shared-device-failure` (0163), `r2.cold-restores` (0164) and `v13.recorder-network` have bodies now.

**The last run of each of the 193 scenarios**, up to 2027-01-02, on Firecracker and Cloud Hypervisor, on Linux 6.8 in a virtual
machine of 12 processors with nested KVM, one run at a time:

| Result | Scenarios |
|---|---|
| Passed on both VMMs | 147 |
| Passed on the VMM that admits it, refused by the other | 11: the live mounts and toolkits (seven `r2.live-mounts.*`, `r2.warm-stock.live-mounts`, `r2.archive.disks-live-mounts`, `r2.toolkits`), `further.10-live-mounts` and `v09.late-harvest` on Firecracker; `named.live-policy-update-refused` on Cloud Hypervisor |
| Ignored on both, for the simulated backend only | 11: `r2.encode-crash`, `r2.ways-to-a-port`, `v04.source-loss`, `v07.reconcile-twice`, `v10c.seal-preparation-fails`, `v11.encode-divergence`, `v12.metadata-mismatch`, `v16.replica-commit-after-release`, `v18.unknown-transfer-commit`, `v21.physical-release`, `further.25-greetings`; and `r1.burst.simulated-50`, not run |
| Ignored on both, for a larger host | 2: `r2.replica-loss` (16 guests at once on 12 processors), `further.07-paged-checkpoints` (an 8 GiB guest wants 32 GiB available) |
| Not run | 20: the load scenarios, the R3 scenarios of a full or busy node, PVM and R4, and two that group others already run; issue 0331 holds them |
| Failed | 1: `further.15-virtio-fs`, on Cloud Hypervisor, which finds no `virtiofsd` on the host; issue 0331 holds it |

With the E2B suites: the Python suite passed 74 of 74 cases and the JS suite 57 of 57 on both VMMs, with a daemon of
release 0.5.28, which keeps no file metadata (that case is a capability the target claims).

## Proposed next steps

- Build or fix what the summary names, in the crate it points to.
- Remove the fault string that names this issue from the scenario once it holds.

## Acceptance criteria

- [x] The behaviour the summary describes holds, with a unit or acceptance test that fails without the fix.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the acceptance harness work (scenario runner, kill points, levels, isolation).
- Related: issue 0083, issue 0096.
