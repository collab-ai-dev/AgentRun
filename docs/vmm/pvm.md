# PVM nodes

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | Nodes on hosts without hardware virtualization (a cloud VM that hides VT-x): the host kernel, the guest kernel, what a PVM node runs, its restore format family, its kind for placement, host checks, TSC rules, and what is not qualified |
| Owner area | vmm |
| Depends on | [vmm/README.md](README.md), [vmm/host-qualification.md](host-qualification.md), [guest/boot-contract.md](../guest/boot-contract.md#kernel), [control-plane/scheduling.md](../control-plane/scheduling.md#kinds-of-node) |

## What PVM is

PVM is a KVM module (`kvm_pvm`) that runs a guest's kernel in user mode under the host's shadow paging, so a host with no VT-x or AMD-V, such as a cloud VM,
can be a node. **A PVM host is a node class of its own**: a PVM vCPU's saved state is not a hardware vCPU's.

| Part | Rule |
|---|---|
| Host kernel | A PVM host kernel built from the same tree and commit as the guest's (`scripts/pvm-host.sh` builds and installs it; the pin of both is `scripts/guest/pvm-source.sh`), with `kvm_pvm` loaded and **no** vendor module (`kvm_intel`, `kvm_amd`); KPTI off |
| Guest kernel | The PVM recipe (6.12 only, x86_64): the PVM tree at the commit [vmm/host-qualification.md](host-qualification.md#pinned-upstream-releases) pins, `KVM_GUEST`, `PVM_GUEST`, `X86_PIE`, `X86_X2APIC` on, five-level paging off ([guest/boot-contract.md](../guest/boot-contract.md#kernel)); the node refuses a kernel whose published configuration lacks `CONFIG_PVM_GUEST=y` or `CONFIG_X86_PIE=y` |
| Backend | Firecracker only, with Linux guests only; a Cloud Hypervisor node fails qualification `host.virt`; an Android node is refused |
| Restore format | The KVM ABI class is `linux-<major>.<minor>-pvm`, so PVM and hardware hosts never share a restore format family |
| Placement | The node lists `virt.pvm`; a tenant whose policy names `pvm` runs only there, `hardware` never there ([control-plane/scheduling.md](../control-plane/scheduling.md#kinds-of-node)) |
| TSC | KVM under PVM cannot scale the TSC: a restore whose checkpoint's TSC rate differs keeps the vCPUs at the host's rate (no `KVM_SET_TSC_KHZ`) |

## Memory

A PVM guest runs on shadow page tables, and the kernel charges them to the group of its VMM. A shadow page of a guest's
page table takes two pages, the table and its translations, and KVM keeps at most a fiftieth of the guest's pages as
tables: 20.5 MiB of tables and as much again of translations for each GiB. `sec_pagetables` of the group counts the
tables alone. (From the source of Linux 6.8; not measured on a PVM host.)

| Setting of `capacity.overhead`, on a PVM host only | Default | Use |
|---|---|---|
| `pvm_shadow_limit_per_guest_gib_mib` | 41 | Room in the VMM's `memory.max` for all that KVM may keep: it costs nothing until it is used, and a large guest that filled its memory and its tables would else be ended by the kernel |
| `pvm_shadow_charge_per_guest_gib_mib` | 21 | What a sandbox is charged for them beside its overhead: design goal, not measured |

The node shows each guest's tables and its VMM's limit as metrics
([operations/metrics.md](../operations/metrics.md)).

## Host setup

The node installs no kernel. `scripts/pvm-host.sh` builds the PVM host kernel (`build-kernel`) and installs it (`install`,
on Debian and Ubuntu); a host that boots with Secure Boot refuses it, because it is not signed. The steps are in
[operations/runbooks.md](../operations/runbooks.md#make-a-pvm-host); this is what they do.

1. **Build.** Start from the host's own kernel configuration (`/boot/config-<release>`). Clear the trusted and revocation
keys, turn module signing, debug information and Rust off, build `KVM`, `KVM_INTEL`, `KVM_AMD` and `KVM_PVM` as modules,
run `make olddefconfig`, and refuse a commit whose configuration has no `CONFIG_KVM_PVM=m`. Build `bzImage` and the
modules with the release `<version>-pvm-<first 12 hex of the commit>`, so kernels of two commits install side by side.
The guest kernel is built from the same commit.

2. **Install** the kernel and its modules as the default boot entry, and set, for each boot:

| Setting | Where | Reason |
|---|---|---|
| `nokaslr` | The boot arguments | At the pinned commit, `kvm_pvm` refuses a memory layout KASLR randomizes and fails to load with `ENOMEM` |
| `pti=off` (opt-in) | The boot arguments | `kvm_pvm` refuses a kernel that runs KPTI, so the installer refuses such a host unless the operator opts in and accepts the exposure |
| `kvm.nx_huge_pages=never` where the CPU reports `itlb_multihit` as not affected | The boot arguments | As on every node ([host-qualification.md](host-qualification.md)) |
| `blacklist kvm_intel`, `blacklist kvm_amd` | `modprobe.d` | KVM loads one vendor module at a time: with `kvm_intel` loaded, `modprobe kvm_pvm` returns 0 and loads nothing |
| `kvm_pvm` | `modules-load.d` | The host loads the module at boot |

3. **Reboot**, then run `scripts/doctor.sh` and `agentrund --doctor`: they must report that `kvm_pvm` alone serves
`/dev/kvm`, and the node's report a `kvm_abi` that ends with `-pvm`. The host then needs the
same `ublk_drv` options and host limits as every node ([node/README.md](../node/README.md)).

## Host checks

A module's own state decides, never the exit status of `modprobe`: with a vendor module loaded, `modprobe kvm_pvm`
returns 0 and loads nothing.

| `kvm_pvm` | Vendor module | `scripts/doctor.sh` | The node's start |
|---|---|---|---|
| Loaded | None | Passes, and prints the Meltdown line | A PVM node |
| Loaded | Loaded | Fails | Refused |
| Installed, not loaded | Loaded | Warns: a node here is a hardware node | A hardware node |
| Installed, not loaded | None | Fails, and names the boot arguments that are missing | Refused, with the same names |
| Not installed | Loaded | Says nothing | A hardware node |
| Not installed | None | The check of `/dev/kvm` fails | Refused |

| Condition on a PVM host | Answer | Shown by the test |
|---|---|---|
| The kernel's line on Meltdown starts with `Vulnerable` | Both doctors warn; the node registers the line in its CPU label, and the admin worker counts such nodes ([operations/metrics.md](../operations/metrics.md)) | `scripts/pvm-lib.test.py` |
| The guest kernel's configuration is missing or lacks `CONFIG_PVM_GUEST=y` or `CONFIG_X86_PIE=y` | The node does not start; `--doctor` lists it under `refusals` | `a_pvm_node_starts_only_with_a_kernel_built_for_pvm` |
| The node's guests are Android's | The node does not start | `an_android_node_needs_its_kernel_and_no_pvm_host` |
| A boot argument that `kvm_pvm` needs is missing | The probe names it | `an_unloaded_pvm_module_names_the_boot_arguments_it_lacks` |
| A checkpoint of the other kind | Refused before it is read, and placement takes another node | `a_descriptor_the_node_cannot_restore_is_refused_before_any_read` |

`scripts/prepare-agentrun-runtime.sh` prepares the PVM recipe's kernel on such a host and refuses the pin of another, and
the drills accept no other there.

## A simulated host

`scripts/pvm-sim-host.sh` runs a VM on a bare-metal host whose CPU hides `vmx` or `svm` and five-level paging, so it stands
for a cloud VM. The bare-metal host's kernel does not change. `--mode vtx` shows the hardware virtualization to the same
VM, and `--tsc-khz` sets the TSC rate that its CPU reports.

- **Its functions count and its times do not**: they are two levels deep. PVM is compared with nested hardware
  virtualization in the same VM (`agentrun-bench-kvm-guest`), never with a bare-metal run.
- After the VM changes from one kind to the other, the initramfs is built again (`update-initramfs -u -k all`): it holds a
  copy of the module settings and loads the module before the root is mounted.
- The bench reads the shadow page tables of the whole host, so no other guest runs beside it.

## What was run

| What | State |
|---|---|
| The node's rules above: kinds, formats, placement, kernels by kind, refusals, memory limits | Built, and tested without a PVM host |
| `scripts/pvm-host.sh`, `scripts/pvm-sim-host.sh`, the PVM guest kernel recipe | Built; no host was made with them here |
| Start-up proofs, the guest-health, capture-trim, paged-checkpoint, class and scratch-disk drills, a restore across two TSC rates | Evidence (sandbox-lab): they ran on a simulated host in November 2026. They do not stand in for a run here |
| A guest's CPUID in user mode against its CPU template | Not known: PVM cannot trap the instruction there. Until it is shown, treat a template that unlike CPU models share as unproved on PVM |
| VMs and threads made ahead of a start, and memory in many runs, under shadow paging | Not measured: `agentrun-bench-kvm-guest --without`, `--together` and `--layered-runs` measure them |
| A cell of both kinds, the policy on each path | Tested on the simulated backend's models, not on two hosts |

The release scenario `r3.pvm` is the proof: it needs a PVM host, the R1 scenarios of its own run, and a line for each check
of `scripts/pvm-acceptance.py`, all passed ([implementation/acceptance.md](../implementation/acceptance.md)). It has not
passed yet ([decisions/open-questions.md](../decisions/open-questions.md#pvm-qualification)). PVM ships in release R3
([product/releases.md](../product/releases.md)).
