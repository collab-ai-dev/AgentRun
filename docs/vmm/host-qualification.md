# Host qualification

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | What a host must provide, each feature as required, optional or automatic with its proof and its refusal; kernel versions; KVM, ublk, `userfaultfd`, `io_uring`, `openat2`, filesystem and CPU features; hosts without hardware virtualization (PVM); the pinned upstream releases |
| Owner area | vmm |
| Depends on | [vmm/README.md](README.md), [vmm/firecracker.md](firecracker.md), [vmm/cloud-hypervisor.md](cloud-hypervisor.md), [node/ublk-devices.md](../node/ublk-devices.md), [node/network/topology.md](../node/network/topology.md) |

## How a feature is decided

Each feature a process uses of its host, its kernel, a driver or a binary is declared once:

| Kind | Meaning | Setting |
|---|---|---|
| **Required** | One code path. A host without it is refused at the process's start, with the feature and what its probe found. | None |
| **Optional** | A second code path. | `auto` (take it where the probe finds it), `on` (refuse a host without it), `off` (take the second path and do not probe) |
| **Automatic** | The process adapts with no setting (for example, a kernel that lacks an optional ioctl answers `ENOTTY`, and the code takes the older call) | None |

A feature is judged by a **probe of the running kernel**, never by its release number: two builds of
one release can differ in configuration. Each process probes once at its start, logs one line per
feature, and exports `agentrun_capability_enabled{process, capability, choice}`.

What a probe cannot tell, a **proof** does, before the node makes anything on the host. The control process proves itself:

| Proof | What it makes, and removes with it |
|---|---|
| `cgroup_v2`, `clone_into_cgroup` | A tree with `cpu` and `memory` in a group of the proof's own, and a process born in a leaf of it |
| `nf_tables_destroy` | A set, in a network namespace of the proof's own, that gives up an element it held and one it did not |
| `native_network` | In the same namespace, with the node's own requests and limits: the hub's settings and tables, a TAP, a slot's elements, its gate opened and shut, the slot's end and a pass of the sweep |

The VMM's own proofs run beside these, each once for one binary and one host.

`agentrund --doctor` judges the host as a start of the node file would, with the same probes and proofs: one line per feature,
or with `--json` a report. It needs root for the proofs; without it, or with `--no-proofs`, a feature that only a proof decides
is `unproven`, which refuses nothing. A feature that no start of this node asks for is shown and refuses nothing either.
Without a node file it judges what every node needs: `kvm`, `landlock`, `cgroup_v2` and `clone_into_cgroup`. It keeps no answer
in the node's directory unless the node keeps its own there already.

## Supported hosts

| Item | Qualified |
|---|---|
| Architecture | x86_64. aarch64 builds and runs the node, without the address space switcher; Firecracker only. On aarch64 only the Linux profile resolves; Android, Windows and macOS guests run on x86_64 only, and a node file or a template that names another pair is refused. |
| Host kernel | Linux 6.7 or later: Landlock ABI 4 is required ([D-18](../decisions/register.md#deviations-from-sandbox-lab)); native networking alone would need 6.3, and `PAGEMAP_SCAN` 6.7. The functionally qualified host kernel is 6.8 on x86_64; any other kernel is qualified by the acceptance suites before it carries tenants. It preempts fully, or by request (`voluntary`): one that preempts lazily delays each wakeup beside a best-effort guest, so there `preempt=full` belongs on its command line ([jail.md](jail.md#priority)) |
| Filesystem | ext4 for each data directory (its delta root among it) and the artifact root. XFS works; reflink is never used. |
| Systemd | 254 or later: `Type=notify`, `WatchdogSec` and a descriptor store kept across a stop (`FileDescriptorStorePreserve`, which the remote and network units set). The functionally qualified version is 255. A unit's system-call filter names every call its process makes that the version's sets may lack ([operations/units-and-manifests.md](../operations/units-and-manifests.md#node-units)) |
| Cgroup | v2 unified hierarchy, with `cpu` and `memory` delegated |

Which guest profiles each host runs, by architecture, virtualization and backend. A pair the table does not list is refused as
unimplemented when a template names it.

| Host | Firecracker | Cloud Hypervisor |
|---|---|---|
| x86_64, hardware virtualization (VT-x or AMD-V) | Linux (the sentry included), Android | Linux (the sentry included), Windows (UEFI), macOS (UEFI; Apple's licence is the operator's matter, [guest/README.md](../guest/README.md#profiles-and-dispatch)) |
| x86_64, PVM (no hardware virtualization) | Linux only ([vmm/pvm.md](pvm.md)) | Not qualified: refused `host.virt` |
| aarch64 | Linux, without the address space switcher, so no sentry guest | Not qualified (on a nested aarch64 host its virtio-pci devices lose MSI completions: [decisions/open-questions-vmm-guest.md](../decisions/open-questions-vmm-guest.md#runtime-proofs-on-a-nested-aarch64-host)) |

## Feature matrix

| Feature | Process | Kind | Probe | Without it |
|---|---|---|---|---|
| `kvm` | control | required | `/dev/kvm` opens; exactly one KVM module kind: `kvm_intel` or `kvm_amd`, or `kvm_pvm` | Refused |
| `vmm_accounts` | control | required | A VMM account can use the binary, the kernel, `/dev/kvm` and each node directory; `fs.protected_hardlinks` and `fs.protected_symlinks` are on | Refused |
| `firecracker` / `cloud_hypervisor` | control | required | The binary's version, its snapshot state format, and (Cloud Hypervisor) every required feature of [vmm/cloud-hypervisor.md](cloud-hypervisor.md#shape); none is optional (`vmm.cloud_hv.burst_restores_at` 0 turns the read advice's use off) | Refused |
| `firecracker_tap_queue` | control | required | A VM starts with an inherited TAP | Refused |
| `firecracker_vm_ahead` | control | required | The binary's `--help` names `--create-vm-ahead`, checked before any proof starts a VMM | Refused |
| `firecracker_threads_ahead` | control | required | The binary's `--help` names `--threads-ahead` | Refused |
| `firecracker_memory_runs` | control | required | A VMM asked to load a missing state file with `mem_runs: []` refuses the file and not the field | Refused |
| `cgroup_v2`, `clone_into_cgroup` | control | required | The tree is established and a process is made in a leaf | Refused |
| `erofs_utils` | control | required | `mkfs.erofs` from erofs-utils 1.9.4 or later | Refused (outside the simulated backend) |
| `nf_tables_destroy`, `conntrack`, `ip_forwarding`, `neighbour_limits`, `tun`, `native_network` | control | required with native networking | [node/network/topology.md](../node/network/topology.md#host-requirements) | Refused |
| `local_bind_detection` | network | required | [node/network/egress-workers.md](../node/network/egress-workers.md) | Refused |
| `ublk` | remote | required where the node serves a device | The ublk control device and its feature word | Refused; with `remote_memory.userfaultfd` on or `auto` the remote process presents no device ([node/ublk-devices.md](../node/ublk-devices.md#the-drivers-capabilities)) |
| `firecracker_io_uring` | control | optional (no setting) | A kernel newer than 5.10.51 | Drives run synchronously |
| `firecracker_direct_io` | control | optional (no setting) | A loop drive opens `O_DIRECT` | Host block devices use the page cache |
| `firecracker_discard` | control | optional (`vmm.firecracker.discard_writable_drives`, `on`) | A writable `Async` drive with discard | No drive offers discard |
| `firecracker_memory_device` | control | optional (`vmm.firecracker.memory_device`, `auto`) | A snapshot loads with its memory file on a block device: the VMM sizes a memory file that is a block device with `BLKGETSIZE64` and seeks no hole of it ([vmm/firecracker.md](firecracker.md#block-device-size)). The proof boots a small VM, pauses and snapshots it, and loads the snapshot with its memory on a loop device; an answer that held is kept per binary, guest kernel, host kernel and KVM module | No restore takes remote memory on this node |
| `firecracker_pmem_device` | control | optional (no setting) | Four guests at once each run from a read-only pmem device over a loop device, mounted with DAX | No served image is a pmem device |
| `firecracker_vcpu_resize` | control | optional (no setting) | The vCPU cgroup proof | No resizable sandbox starts |
| `firecracker_memory_hotplug`, `firecracker_memory_unplug` | control | optional (`auto`) | One VM plugs and unplugs one 128 MiB step within 5 s | No sandbox whose memory grows, or shrinks, starts |
| `cloud_hypervisor_vcpu_resize` | control | optional (`auto`) | No VM: the qualified binary lists `vcpu_cgroup`, the host kernel is Linux 6.0 or later (the self-move of [Other kernel interfaces](#other-kernel-interfaces)), and a scratch leaf under the node's `vms/` group takes a threaded `vcpus` child with the `cpu` controller, as a resizable VM's leaf does, and is removed. A vCPU thread whose move fails stops before its first guest instruction and fails its boot, restore or resize ([vmm/cloud-hypervisor.md](cloud-hypervisor.md#vcpu-cgroup)), so no VM proves more | No resizable sandbox starts |
| `cloud_hypervisor_memory_hotplug`, `cloud_hypervisor_memory_unplug` | control | optional (`auto`) | One VM of one vCPU and 128 MiB with a 128 MiB virtio-mem region, no disk, booted on `vmm.cloud_hv.kernel` with movable memory, in a VMM spawned as a fixed VM's is: `vm.resize` up one step at once, `vm.info` polled until it is plugged (within the guest's boot, 10 s, and 5 s), then down again within 5 s. A plug that fails offers neither; an unplug that fails offers the grow alone; the node logs that the guest kernel needs `CONFIG_VIRTIO_MEM`, or `CONFIG_MEMORY_HOTREMOVE`. An answer that held is kept in the system directory's `proofs/`, per binary, guest kernel, host kernel and KVM module, and so is a step that plugged and gave no block back; any other failure is proved again at the next start; the proof runs at start so a VM whose memory would resize is refused at its create, not at its first resize's deadline | No sandbox whose memory grows, or shrinks, starts |
| `firecracker_rounds` | control | optional (no setting) | One harvest on a probe VM | A running migration stops its guest once, with no rounds |
| `firecracker_pagemap` | control | optional (`vmm.firecracker.written_pages`, `auto`) | The rounds proof with pagemap, and a paused VM's start of the dirty log; Linux 6.7 | VMs restored from a file run on the dirty log |
| `firecracker_read_advice` | control | optional (`vmm.firecracker.burst_restores_at`, 0 is off) | A VMM keeps advice for a load | Every restore reads around its faults |
| `landlock` | control | **required** | The kernel's Landlock ABI is 4 or later; each VMM is restricted at `min(kernel ABI, 6)` | The host fails qualification `host.landlock` and the node does not start ([D-18](../decisions/register.md#deviations-from-sandbox-lab)) |
| `process_landlock` | network, remote, egress workers | optional (`node.landlock`, `off`) | As `landlock` | Those processes hold no ruleset ([security/isolation.md](../security/isolation.md#the-rulesets-of-the-node-processes)) |
| `cgroup_io`, `cgroup_pids` | control | optional (`vmm.cgroup_io`, `vmm.cgroup_pids`, `auto`) | The root delegates the controller | The controller is not enabled. Without `io` the bytes a VMM reads and writes are not counted: they are missing from the sandbox's usage and its [metrics](../operations/metrics.md#control-process). Without `pids` a VMM's tasks are bounded by the node's group alone |
| `userfaultfd` | control | optional (`remote_memory.userfaultfd`, `off`) | `/dev/userfaultfd` with missing faults and the event of a discard | No pager: on a host without `ublk` a published memory is laid out whole before its guest starts |
| `lower_dax` | control | optional (`remote_block.lower_dax`, `auto`) | The pmem device proof: four guests at once each run from a read-only pmem device mounted with DAX | Overlay images are block devices |
| `ublk_worker_recovery` | remote | optional (`remote_block.device.worker_recovery`, `auto`) | `UBLK_F_USER_RECOVERY` with re-issue | A device whose worker dies fails its I/O |
| `ublk_user_copy` | remote | optional (no setting) | `UBLK_F_USER_COPY` | The remote process serves no device |
| `ublk_update_size` | remote | optional (`pool.ublk.update_size`, `auto`) | `UBLK_F_UPDATE_SIZE` | A kept disk device serves only a disk of its own size |
| `ublk_batch_io` | remote | optional (no setting: never used) | The batch commands (Linux 7.0); needs user copy | One command per tag |
| `cachestat` | remote | optional (`pool.ublk.cachestat`, `auto`) | The `cachestat` system call | No disk device is kept started |

The host probe also reads `/sys/devices/system/cpu/vulnerabilities/meltdown` and reports it in the
node's CPU label; no check judges it. The kernel limits and files a host needs, and what `--setup-host` does of them, are in
[operations/units-and-manifests.md](../operations/units-and-manifests.md#host-setup); the start warns of each that is not met.

## KVM

| Capability | Use | Without it |
|---|---|---|
| `KVM_CAP_MAX_VCPU_ID` | Limit vCPU IDs to the count (5.19 or later) | Accepted: the VM pays the larger tables |
| `KVM_CAP_TSC_CONTROL` | Scale the TSC on a restore across hosts of different frequency | The host's rate is kept (kvm-clock keeps time). A macOS runtime refuses the host as a prerequisite when `KVM_CHECK_EXTENSION` (60) on `/dev/kvm` answers 0: macOS reads the TSC directly, and without scaling its clock runs slow |
| Dirty logging (`KVM_GET_DIRTY_LOG`, `KVM_MEM_LOG_DIRTY_PAGES`) | Captures and rounds | Refused under `snapshot.mode = soft-dirty` |
| The in-kernel irqchip | Every VM; on Firecracker created with the VM as the process starts (x86_64) | Refused |
| `KVM_CREATE_PIT2` | Never used | — |

## Guests that boot firmware

For a node whose guests boot UEFI firmware (`vmm.cloud_hv.runtime`), `--doctor` prints one line more for each thing they need
(`guests` in the JSON report), each judged on its own. A refused line refuses the host, as the start would:

| Line | Judged | Where it fails |
|---|---|---|
| `runtime` | The runtime has a launch profile | Refused |
| `firmware` | `vmm.cloud_hv.firmware` is a file that nobody may write, of the runtime's size and SHA-256 | Refused |
| `agent disk` | `vmm.tools_drive` against its attestation; not applicable where it names none, because each registered version pins its own | Refused |
| `guest kernel` | Not applicable: no kernel is read, and no start-up proof boots one | — |
| `TSC scaling` (macOS) | KVM scales a guest's TSC | Refused |
| `machine default` (macOS) | The machine's default size is the runtime's one shape | Refused |
| `desktop devices` (macOS) | The VMM lists every feature of a macOS guest's devices ([vmm/cloud-hypervisor.md](cloud-hypervisor.md#shape)) | Refused |
| `display directory` (macOS) | `<node.run_dir>/display` is on a memory filesystem | Warned: guests run, and every change of a screen is written to the disk |

## Other kernel interfaces

| Interface | Use | Version or probe |
|---|---|---|
| `io_uring` | The local delta engine, async drives, ublk | Newer than 5.10.51 for Firecracker's async engine; the engine needs ring restrictions |
| `PAGEMAP_SCAN` | First captures | Linux 6.7 |
| `cgroup.threads` self-move by writing `0` | vCPU cgroups | Linux 6.0; a Cloud Hypervisor node checks the release for `cloud_hypervisor_vcpu_resize` |
| `openat2(RESOLVE_BENEATH \| RESOLVE_NO_SYMLINKS)` | Safe path resolution of every tenant-named path under a node directory ([security/isolation.md](../security/isolation.md#safe-path-resolution)) |  |
| `pidfd_open`, `pidfd_getfd`, `clone3(CLONE_INTO_CGROUP)` | Spawn, watch, adoption | Linux 5.7; required |
| `close_range(CLOSE_RANGE_UNSHARE)` | Spawn | Linux 5.9; required |
| `userfaultfd` with missing faults | The pager (off) | Optional |
| `FALLOC_FL_PUNCH_HOLE`, `SEEK_DATA`, `SEEK_HOLE` | Deltas, images | Probed per filesystem ([node/disks/roots.md](../node/disks/roots.md#filesystems)) |
| `FS_IOC_FIEMAP` with `FIEMAP_FLAG_SYNC` | The rebuild of an allocate-ahead writer's map; host-byte sampling; extent copies | Required for allocate-ahead (without it a writer allocates its own blocks); otherwise automatic: without it a copy is dense |
| `nf_tables` with set element destroy | Network policy | Required with native networking |
| `BLKGETSIZE64` | Sizing a block device that backs guest memory, a pmem device or a drive | Required |
| `fsopen`, `fsconfig`, `fsmount` | The control process's detached read-only sysfs view of the hub ([node/network/egress-workers.md](../node/network/egress-workers.md#usage)) | Linux 5.2; required with native networking |
| `BLKRASET` | The read-ahead of memory and image devices ([node/ublk-devices.md](../node/ublk-devices.md#the-read-ahead-of-memory-and-image-devices)) | Required where the node serves memory or image devices |

On Linux 6.18 and later a VM's I/O bus registration starts an SRCU grace period the kernel does not hurry; the
restore order of [vmm/firecracker.md](firecracker.md#restore-order-of-kvm-requests) and the interrupt routes given
once on Cloud Hypervisor ([vmm/cloud-hypervisor.md](cloud-hypervisor.md)) avoid waiting for it. A host kernel that
expedites that grace period needs neither change. From Linux 6.15 a host KVM loses a paravirtual spinlock kick across an
async page fault's completion, which is why every x86_64 Linux guest boots with `nopvspin`
([guest/boot-contract.md](../guest/boot-contract.md#kernel-command-line)).

## Hosts without hardware virtualization

A host without hardware virtualization can be a node with PVM (Pagetable-based Virtual Machine): a
KVM module out of the mainline kernel, `kvm_pvm`, that serves `/dev/kvm` with shadow paging and runs a
guest kernel built for it in user mode.

| Item | Rule |
|---|---|
| Kind of node | A PVM host is a node class of its own: its KVM ABI class is `linux-<major>.<minor>-pvm`, so its checkpoints restore only on PVM hosts and hardware checkpoints never on it |
| Modules | Exactly one of `kvm_pvm` and a vendor module is loaded; `--doctor` fails where both or neither are, and names the boot argument that kept `kvm_pvm` out |
| Guest kernel | A kernel built for PVM, from the same recipe with the PVM guest options |
| TSC | No `KVM_CAP_TSC_CONTROL`: a restore keeps the host's rate |
| KPTI | A PVM host runs with KPTI off; on a CPU that Meltdown affects, the line reads `Vulnerable` and `--doctor` warns |
| Placement | A guest's checkpoint goes only to a node of its kind |

## Pinned upstream releases

| Dependency | Pin | Notes |
|---|---|---|
| Firecracker | Upstream `main` at commit c774bddb8246b64daa7cae6d09d56194a07d7851, version 1.18.0-dev, with the changes of [vmm/firecracker.md](firecracker.md) | Snapshot state 14.0 with the changes. The v1.18.0 tag is not taken: it is cut from an older commit and writes state 12.0. |
| Cloud Hypervisor | Upstream `main` at commit 4806dc0f9fb1679517784b5331011565fa3d5dd6, package 55.0.0, release line 55, with the changes of [vmm/cloud-hypervisor.md](cloud-hypervisor.md) | Built with `io_uring`, `kvm`, `local-cow` |
| Guest Linux kernel | Amazon Linux `kernel6.18-6.18.48-109.150.amzn2023` (commit fb0c2f9564186d5d5facfbaf8ea01286b52d76d5) | With the address space switcher for sentry guests, or the ashmem change for Android guests ([guest/boot-contract.md](../guest/boot-contract.md#kernel)) |
| PVM kernel (guest and host) | https://github.com/virt-pvm/linux, branch `pvm-612`, at abbreviated commit 9a5f15e83e89 (6.12.33, the branch's head on 2026-11-02) | The branch moves: the commit is fetched by itself and its full hash recorded beside the built kernel ([vmm/pvm.md](pvm.md)) |
| gVisor (test source only) | Abbreviated commit f146ea385 (2026-11-22): its Linux syscall tests and test utilities. Abbreviated commit 9ee2906f5 (2026-11-07): its runtime images' Dockerfiles, the runtime test runner with its exclusion lists, and its benchmark programs | The sentry gate's oracle ([sentry/gates.md](../sentry/gates.md)); the first build of each records its full hash |
| OverlayBD tools | A `containerd/overlaybd` release pinned with its archive's SHA-256 at M0 | The portable formats' differential ([decisions/open-questions.md](../decisions/open-questions.md#overlaybd-release)) |
| erofs-utils | 1.9.4 or later | `mkfs.erofs` |
| E2B envd | 0.8.0 | [contracts/e2b-facade.md](../contracts/e2b-facade.md#the-guest-daemon-envd) |
| virtiofsd | The release the mount plane qualifies | [node/mounts.md](../node/mounts.md) |

A change of a pin is a release change: it re-runs the host qualification, the snapshot format check
and the acceptance suites of [implementation/acceptance.md](../implementation/acceptance.md).
