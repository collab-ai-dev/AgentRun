---
id: 1
title: "Cloud Hypervisor v55 guest prints nothing and reads no disk on nested aarch64"
type: bug
labels: [type/bug, area/vmm, platform/aarch64, priority/p1, needs/x86-kvm, needs/bare-metal]
status: closed
opened: 2026-12-04
closed: 2027-01-01
milestone: M8
resolution: "wontfix: a nested aarch64 host does not qualify; the guest boots on x86_64"
---

## Summary

On the nested aarch64 development host, a Cloud Hypervisor v55 VM launched by the node starts,
but its guest writes nothing to the serial console or the virtio console and never reads any of
its disks. This holds with and without `pci=nomsi`. All 5 R1 lifecycle scenarios fail on the Cloud
Hypervisor backend; the same scenarios pass on Firecracker on the same host. The problem is not
debugged here: the host is nested, and the earlier MSI failure on it (below) suggests the
environment, not the driver, but that is unconfirmed.

## Environment

- Commit: `0a3c7f8` and later on `implementation` (VMs launch only since `0a3c7f8`).
- Host: Apple M3, macOS 26.5.2; Lima VM `agentrun`, `vmType: vz`, aarch64, nested virtualization
  exposing `/dev/kvm` to the Lima guest.
- Backend: Cloud Hypervisor v55 with AgentRun's series (`upstream/cloud-hypervisor/`).
- Guest kernel: `~/artifacts/guest/aarch64/kernel/cloud-hypervisor-aarch64/Image` (inside the
  Lima VM); root: the acceptance harness's EROFS root with `init=/agentrun/init`.

## Steps to reproduce

1. In the Lima VM, build the acceptance binary (`crates/tools/bench/tests/acceptance`) and run the
   R1 lifecycle scenarios with `AGENTRUN_ACCEPTANCE_BACKEND=cloud-hypervisor`, the patched Cloud
   Hypervisor binary as `AGENTRUN_ACCEPTANCE_VMM` and the kernel above as
   `AGENTRUN_ACCEPTANCE_KERNEL`.
2. Optionally add `pci=nomsi` through `AGENTRUN_ACCEPTANCE_BOOT_ARGS`.
3. Watch the VM's console log and the disks' read counters.

The VMs the node launches have this shape (reported from the runs):

```text
--kernel ~/artifacts/guest/aarch64/kernel/cloud-hypervisor-aarch64/Image
--cmdline "console=ttyAMA0 (or console=hvc0) pci=nomsi ... rootfstype=erofs init=/agentrun/init"
--memory size=512M,shared=on
--disk  x3 (root, upper, tools)
--fs    x2 (virtio-fs)
--vsock ...
```

## Expected behavior

The guest kernel boots, prints to the console named by `console=`, mounts its EROFS root, and the
agent answers on vsock; `r1.lifecycle.boot` passes as it does on Firecracker.

## Actual behavior

The VMM process runs; the console stays empty with `console=ttyAMA0` and with `console=hvc0`; no
disk is read; the agent never answers, so the create fails. Before `0a3c7f8` the create failed earlier
(`503 capacity_unavailable: the VMM failed to create`, a lock file the jail did not move with the
API socket); after it the VM launches and then stays silent.

## Logs and evidence

Scoreboard of the Cloud Hypervisor R1 run (before `0a3c7f8`; after it the scenarios still fail,
reported 0 of 5):

```text
host: linux aarch64 (CloudHypervisor backend)
counts: pass 0, fail 5
r1.lifecycle.boot                 fail  create by boot: 503 capacity_unavailable: the VMM failed to create
r1.lifecycle.exec                 fail  (same)
r1.lifecycle.file-transfer        fail  (same)
r1.lifecycle.pause-resume-memory  fail  (same)
r1.lifecycle.snapshot             fail  (same)
```

Firecracker on the same host: R1 30 pass, 1 fail (`r1.burst.simulated-50`, see issue 0018),
2 needs-linux, 1 sim-only.

## Analysis

- Known about this host: guests stop a few seconds after boot once virtio-pci uses MSI; the Cloud
  Hypervisor series' own runtime proofs boot with `pci=nomsi` and a PL011 console for that reason
  (`docs/decisions/open-questions.md`, "Runtime proofs on a nested aarch64 host";
  `crates/vmm/cloud-hypervisor/tests/binary.rs` module doc).
- New here: with `pci=nomsi` the node-launched guest still prints nothing, even on `ttyAMA0`.
  No output at all suggests the guest never reaches the kernel's early console, which points at
  the VM's configuration on this host (memory `shared=on`, the virtio-fs devices, the device
  count, firmware or kernel load) rather than at MSI alone. This is a hypothesis.
- The differences from the series' passing proof VMs (`binary.rs`: one squashfs root,
  `console=hvc0`, no `shared=on`, no virtio-fs) have not been bisected.

## Diagnosis (2026-12-06, on `59eb824`)

The guest is not silent because it fails to boot. The node gives a Cloud Hypervisor VM no console
(`serial` Null, `console` Off), so the guest's kernel log was read from the VMM process's memory
(`/proc/<pid>/mem`, the 512 MiB guest RAM mapping). The node-launched guest boots its kernel, enumerates
its six virtio-pci devices, and stops at `virtio_blk virtio0: [vda] 1536 4096-byte logical blocks`.
Its first read of vda never completes.

Reproduced without the node: a guest with one raw read-only disk (the tools drive),
`console=hvc0 root=/dev/vda rootfstype=erofs` and a virtio console written to a file:

- About half the boots lose the first read, whatever the disk options (`sparse`,
  `guest_block_size=4096`, io_uring on or off): the outcome varies between identical runs.
- The request was served: `vm.counters` names one 4 KiB read on the disk while the guest waits.
- The completion's interrupt is held: the Lima VM's KVM `vgic-state` (debugfs) shows the device's
  LPI (8194, and 8199) pending and enabled on vCPU 0, and the guest never takes it. A pause and resume
  of the VM, which re-enters every vCPU, does not deliver it either.
- With the VMM's threads pinned to one CPU, 8 of 8 boots mount the root. On two CPUs 1 of 10 hangs,
  and 2 of 10 beside busy tasks (which keep the vCPU's WFI trapped). So the loss comes with
  cross-CPU injection, and not from the halted vCPU's wake-up.
- `pci=nomsi` cannot help a guest that uses its devices. Cloud Hypervisor's aarch64 PCI host node
  has an empty `interrupt-map` (no INTx), so no virtio-pci device has an interrupt. With
  `console=hvc0 pci=nomsi` the guest prints nothing; with MSI on it prints its whole boot.
- `console=ttyAMA0` shows nothing because the acceptance artifacts' Cloud Hypervisor kernel is built
  without `CONFIG_SERIAL_AMBA_PL011`, not because the guest is stuck.
- Firecracker's virtio-mmio devices take wired SPIs and lose nothing on the same host. Its R1 and R3
  runs pass.

Reading: a limit of the nested host (the Lima VM's KVM, running on Apple's hypervisor, presents an
LPI it holds pending to the nested vCPU unreliably). The loss is below the node, the VMM and the
guest. It is recorded in `docs/decisions/open-questions-vmm-guest.md` ("Runtime proofs on a nested
aarch64 host") and in the supported-hosts table of `docs/vmm/host-qualification.md`, where Cloud
Hypervisor on aarch64 was already not qualified. No node change follows. The design pins no VMM
thread, and the node's own probe cannot tell this host from a sound one short of booting guests
until one loses an interrupt.

## x86_64 bare-metal run (2026-12-08)

On a bare-metal x86_64 KVM host (kernel 7.0, 240 CPUs) the Cloud Hypervisor guest boots, prints and
reads its disks with MSI-X on (no `pci=nomsi`): the series' binary tests pass 4 of 4 there. So
nothing of this issue's silence reproduces off the nested aarch64 host. The node-side path needed
fixes the nested host never reached, all in the working tree:

- every guest panicked at its root mount: the default boot line named no root (issue 0063);
- every capture and restore was refused by the jail (issue 0064), by the saved `"Host"` CPU profile
  (issue 0065), or by a second cut of the live writer (issue 0066).

After them the full acceptance run on Cloud Hypervisor passed 54, failed 18 and ignored 51. Every
`r1.lifecycle` scenario passes but `resize`. The 18 failures are issues 0062 (as on Firecracker),
0067, 0068, 0069 and 0070.

## Proposed next steps

1. Run the same scenarios on an x86_64 KVM host or bare-metal aarch64 first; if they pass, close
   this as an environment limit and record it under the host qualification.
2. If it reproduces there: bisect the VM shape against `binary.rs`'s proof VM (drop virtio-fs,
   drop `shared=on`, one disk), with `earlycon` on the command line.

## Acceptance criteria

- [x] R1 lifecycle scenarios pass on the Cloud Hypervisor backend on an x86_64 KVM host, or on
      bare-metal aarch64. (x86_64, 2026-12-08: all but `r1.lifecycle.resize`, issue 0067.)
- [x] Either the nested-aarch64 failure is reproduced and fixed, or it is recorded as a host
      limit in the host qualification with the evidence.

## References

- `crates/vmm/cloud-hypervisor/` (driver), `crates/vmm/driver/src/jail/run_dir.rs` (`0a3c7f8`)
- `crates/vmm/cloud-hypervisor/tests/binary.rs` (`AGENTRUN_CLOUD_HYPERVISOR_CMDLINE`, `pci=nomsi`)
- `docs/vmm/cloud-hypervisor.md`, `docs/vmm/host-qualification.md`
- `docs/decisions/open-questions.md`: "Runtime proofs on a nested aarch64 host"
- `docs/implementation/acceptance.md`: R1; `docs/implementation/milestones.md`: M8 runs R1 on Cloud Hypervisor
- Issue 0017 (real x86_64 KVM validation)
