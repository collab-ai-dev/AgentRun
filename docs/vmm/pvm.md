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
| Host kernel | A PVM host kernel built from the same tree and commit as the guest's (the host tool builds and installs it from a 40-hex commit), with `kvm_pvm` loaded and **no** vendor module (`kvm_intel`, `kvm_amd`); KPTI off |
| Guest kernel | The PVM recipe (6.12 only, x86_64): the PVM tree at the commit [vmm/host-qualification.md](host-qualification.md#pinned-upstream-releases) pins, `KVM_GUEST`, `PVM_GUEST`, `X86_PIE`, `X86_X2APIC` on, five-level paging off ([guest/boot-contract.md](../guest/boot-contract.md#kernel)); the node refuses a kernel whose published configuration lacks `CONFIG_PVM_GUEST=y` or `CONFIG_X86_PIE=y` |
| Backend | Firecracker only, with Linux guests only; a Cloud Hypervisor node fails qualification `host.virt`; an Android node is refused |
| Restore format | The KVM ABI class is `linux-<major>.<minor>-pvm`, so PVM and hardware hosts never share a restore format family |
| Placement | The node lists `virt.pvm`; a tenant whose policy names `pvm` runs only there, `hardware` never there ([control-plane/scheduling.md](../control-plane/scheduling.md#kinds-of-node)) |
| TSC | KVM under PVM cannot scale the TSC: a restore whose checkpoint's TSC rate differs keeps the vCPUs at the host's rate (no `KVM_SET_TSC_KHZ`) |

## Host setup

The node installs no kernel. The host tool builds and installs the PVM host kernel; a host that boots with Secure Boot
refuses it, because it is not signed.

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

3. **Reboot**, then run `agentrund --doctor`: it must report that `kvm_pvm` alone serves `/dev/kvm`. The host then needs the
same `ublk_drv` options and host limits as every node ([node/README.md](../node/README.md)).

## Host checks

| Condition | Answer |
|---|---|
| `kvm_pvm` and a vendor module both loaded, or neither | The node does not start (a host prerequisite); `--doctor` names the boot argument that kept `kvm_pvm` out |
| A vendor module serves `/dev/kvm` beside an unloaded `kvm_pvm` | `--doctor` warns |
| The Meltdown line reads `Vulnerable` | `--doctor` warns; the node registers the line in its CPU label (a PVM host runs with KPTI off, so an affected CPU reads `Vulnerable`) |
| The guest kernel's configuration file is missing or lacks a PVM option | The node does not start |

## Qualification

A PVM node's start-up proofs, the standalone drills and a restore across two TSC rates have run on a VM that hides VT-x; the node's runtime acceptance on a PVM host of a cloud provider has not
([decisions/open-questions.md](../decisions/open-questions.md#pvm-qualification)). PVM ships in release R3 ([product/releases.md](../product/releases.md)).
