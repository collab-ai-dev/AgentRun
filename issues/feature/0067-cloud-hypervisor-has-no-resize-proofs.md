---
id: 67
title: "Cloud Hypervisor has no start-up proof for vCPU resize or memory grow and shrink: every resizable sandbox is refused"
type: feature
labels: [type/feature, area/vmm, area/node, priority/p2, needs/x86-kvm]
status: closed
opened: 2026-12-08
closed: 2027-01-01
milestone: M8
resolution: "fixed in 0f89a246"
---

## Summary

The capability matrix offers Cloud Hypervisor vCPU resize and memory grow and shrink "after their
proofs" (`Support::AfterProof`). No proof exists for that backend: the capability registry names
only `cloud_hypervisor`, the daemon composes the driver with `HostProofs::default()`, and nothing
sets them later. So validation refuses every resizable Cloud Hypervisor sandbox with "no vCPU
resize on this host for this guest" (and every growing or shrinking one likewise). On the x86_64
KVM host four scenarios fail for that reason alone: `r1.lifecycle.resize`,
`r2.cell-lifecycle.resize`, `r1.guest.damon-reclaim` ("create a growing guest") and `v01`, whose
create is resizable (it would otherwise be reported simulated-only, issue 0061).

## Motivation

Resize is an R1 lifecycle operation. The design lists it for Cloud Hypervisor Linux guests
(`docs/vmm/README.md`, the backend table: "Yes for Linux, after their proofs"), and the Cloud
Hypervisor series carries `vm.vcpu-cgroup` as a required feature
(`docs/vmm/cloud-hypervisor.md`, "vCPU cgroup").

## Current behavior

```text
WARN agentrun_vmm_cloud_hypervisor::driver: a VMM call failed operation="create" disposition=not_applied
  error=0: the VM specification is unsupported: no vCPU resize on this host for this guest
r1.lifecycle.resize ... FAILED (Cloud Hypervisor, x86_64)
```

- `crates/vmm/ir/src/capability.rs`: the Cloud Hypervisor matrix has `vcpu_resize`,
  `memory_grow` and `memory_shrink` as `Feature::new(Support::AfterProof, true)`.
- `crates/vmm/driver/src/proofs.rs`: only `firecracker_proofs` maps decided capabilities to
  `HostProofs`.
- `crates/runtime/daemon/src/backend.rs` (`cloud_hypervisor_config`): sets no `proofs`.
- `docs/vmm/host-qualification.md` ("Feature matrix") names `firecracker_vcpu_resize` and
  `firecracker_memory_hotplug`/`_unplug`, and nothing for Cloud Hypervisor.

## Proposed change

A design decision first: either
1. Cloud Hypervisor capabilities and proofs like Firecracker's (`cloud_hypervisor_vcpu_resize`:
   the vCPU cgroup proof; `cloud_hypervisor_memory_hotplug`: one virtio-mem step plugged and
   unplugged), decided at step 9 and mapped by a `cloud_hypervisor_proofs`; or
2. treat the series' required `vcpu_cgroup` and `virtio_mem_whole_region` features, checked when
   the binary is qualified, as the proof, and make these rows `Support::Yes` for Linux.

Option 2 is cheaper at start. A failed vCPU move already stops that vCPU before its first
instruction, and the node ends the VM. A host kernel without threaded cgroups would then fail each
resizable create, rather than being refused at the start.

## Acceptance criteria

- [x] The design states how a Cloud Hypervisor node proves vCPU resize and memory grow and shrink.
- [x] `r1.lifecycle.resize`, `r2.cell-lifecycle.resize` and `r1.guest.damon-reclaim` pass on
      Cloud Hypervisor on the x86_64 host.
      (run 5)

## Review against sandbox-lab (2026-12-08)

Sandbox-lab ended with a hybrid (`crates/vmm/cloudhv/src/driver.rs:1753-1763, 1836-1861`,
`driver/resize.rs:270-338, 383-407`, `driver/qualify.rs:201-232`; `docs/architecture/node/vmm.md:766-770`):
- **vCPU resize, no VM:** offered when the qualified binary has `vcpu_cgroup` and the cgroup leaf pool exists.
- **Memory grow and shrink, one VM at start:** a 1 vCPU, 128 MiB guest with one 128 MiB virtio-mem step is
  resized up, polled through `vm.info` within 5 s, and back; a failed plug offers neither, a failed unplug
  grow alone. Its DR-434 first said "no proof at the node's start"; a day later it was reversed so a VM that
  would resize "is refused at its create, not at its first resize's deadline".
- A failed vCPU move: sandbox-lab's patch returns before the start barrier and leaves the VMM thread waiting
  for the node's deadline; AgentRun's patch 0006 fails the boot, restore or resize. AgentRun is better there.

Verdict: sandbox-lab is better (it offers resize at all); AgentRun's VMM patch is better on a failed move.

Recommendation (this issue's option 2 for vCPU, option 1 for memory): add `cloud_hypervisor_proofs` in
`crates/vmm/driver/src/proofs.rs` filling `vcpu_cgroup` from the binary's feature, a threaded `cpu` controller
and Linux 6.0 or later, and `memory_grow`/`memory_shrink` from a start proof ported from sandbox-lab's
`prove_memory_resize`, kept per binary and kernel under `proofs/` as Firecracker's are. `config.proofs` must
become settable after the start proof. Add the rows to the feature matrix of `docs/vmm/host-qualification.md`.

## Fix (2026-12-08)

Sandbox-lab's hybrid: option 2 for the vCPUs, option 1 for memory.

- **`crates/vmm/driver/src/proofs.rs`**: `CloudHypervisorFacts` (the binary's `vcpu_cgroup`, a threaded
  `cpu` child under the node's leaves, the KVM ABI class, the memory proof's grow and shrink) and
  `cloud_hypervisor_proofs`: `vcpu_cgroup` where the binary lists the feature, the kernel is Linux 6.0
  or later (`VCPU_SELF_MOVE_KERNEL`) and the threaded child is made; `memory_grow`, and
  `memory_shrink` only with the grow. `memory_device` and `pmem_over_served_device` stay false: the
  Cloud Hypervisor matrix offers them with no proof.
- **`crates/vmm/cloud-hypervisor/src/resize_proof.rs`** (new): `threaded_cpu` makes a scratch leaf
  `vms/vcpu-proof` with its threaded `vcpus` child exactly as a resizable VM's leaf is made, reads the
  child's `cgroup.type`, and removes it (no VM). The memory proof spawns a VMM as a fixed VM's is (its
  jail, account and leaf, `memory.max` for 256 MiB), creates a VM of 1 vCPU and 128 MiB with a 128 MiB
  virtio-mem region and no disk (`console=off panic=0 i8042.dumbkbd root=/dev/vda rootwait
  memhp_default_state=online_movable`: the kernel waits for a root that never comes while its
  virtio-mem driver runs), boots it, asks `vm.resize` up one step at once and polls `vm.info` every
  5 ms until `memory_actual_size` holds it (10 s for the boot plus 5 s, Firecracker's bound), then
  asks for the boot memory and polls within 5 s; a plug that fails proves neither, an unplug that fails
  the grow alone, and the daemon logs the guest kernel hint (`CONFIG_VIRTIO_MEM`/`CONFIG_MEMORY_HOTPLUG`,
  or `CONFIG_MEMORY_HOTREMOVE`). The VMM is ended (`end_units`) before the proof answers. The pure
  parts (`memory_verdict`, `plugged_mib`, `proof_vm_config`, `poll_plugged`,
  `prove_memory_resize_on` over an API client) run without KVM.
- **Settable proofs**: the driver holds `RwLock<HostProofs>`, seeded from `CloudHypervisorConfig::proofs`;
  `CloudHypervisorDriver::set_proofs` replaces it and both reads (`preflight`, `restore`) take it.
  The `driver.rs` edit is the field, its seed and the two reads.
- **Daemon** (`backend.rs`): `run_start_proofs` for Cloud Hypervisor runs the memory proof (kept in
  `proofs/cloud-hypervisor-memory-resize.json` per binary and kernel with Firecracker's kept-answer
  helpers), takes the facts, logs `capability decided` for `cloud_hypervisor_vcpu_resize`,
  `cloud_hypervisor_memory_hotplug` and `cloud_hypervisor_memory_unplug`, and sets the proofs.
  `control.rs` (outside my files, one line) now runs the start proofs on every real backend, not only
  Firecracker.
- AgentRun's patch 0006 (a failed vCPU move fails the boot, restore or resize) is kept.
- Design: `docs/vmm/host-qualification.md` (feature matrix rows `cloud_hypervisor_vcpu_resize`,
  `cloud_hypervisor_memory_hotplug`/`_unplug`; the self-move row), `docs/vmm/cloud-hypervisor.md`
  (a "Resize proofs (node start)" row of the calls, a "Proof" row of the vCPU cgroup change),
  `docs/lifecycle/resize.md` (the vCPU cgroup proof row names the Cloud Hypervisor form).

**Readings taken.**
- The three names are log names of the decision, as Firecracker's post-compose proofs log theirs;
  they are not new `HostCapability` variants (the capability crate decides at step 9, before any
  driver exists, and these answers come after the driver is composed).
- A kept answer: only one whose guest booted and whose VMM lasted the proof is kept
  (`MemoryAnswer::booted`), so a VMM that did not start or exited, or a request that failed, is
  proved again at the next start (availability), while a guest kernel that cannot plug is not booted
  again at every start (start time). Firecracker keeps every answer.
- The plug's bound covers the guest's boot (10 s) plus the step (5 s), as Firecracker's hotplug proof
  does, rather than sandbox-lab's 5 s from the boot: a loaded or nested host should not lose resize
  for a slow boot.
- "A threaded `cpu` controller for the leaves" is checked by making one scratch leaf as a resizable
  spawn does, not by reading `subtree_control`: it proves both the delegation and threaded mode.

Tests, on the x86_64 VM and on macOS, over `HEAD` plus this change (the shared tree carried another
change of the crate in progress): `cargo test -p agentrun-vmm-driver --lib proofs` (6 pass),
`cargo test -p agentrun-daemon --lib` (142 pass), `cargo test -p agentrun-vmm-cloud-hypervisor`
(lib 70 pass, `tests/driver.rs` 40, `tests/resize_proof.rs` 3, and 2 that skip themselves off Linux). Unit,
`resize_proof::tests`: the verdicts, an exited VMM's answer not kept, the poll, the proof VM, the
scratch leaf. Integration, `tests/resize_proof.rs` against the fake VMM: the proof's requests, its
VMM ended, a spawn failure, the facts and `set_proofs`; `tests/driver.rs`: a resizable create
refused, then started after `set_proofs`. On Linux, with `AGENTRUN_CLOUD_HYPERVISOR_BINARY`,
`AGENTRUN_CLOUD_HYPERVISOR_KERNEL` and `/dev/kvm` (`real::a_real_guest_plugs_and_unplugs_the_proofs_step`),
and as root (`real::a_node_tree_takes_a_threaded_vcpus_child`, which makes and removes a node tree
under `/sys/fs/cgroup`): these two were `#[ignore]`, so `scripts/privileged-tests.sh` never ran them;
they now skip themselves, printing `skipped:` and why, as the other privileged tests do, and the
script runs them (`agentrun-vmm-cloud-hypervisor --test resize_proof real::`).

On the x86_64 KVM host (2026-12-08), as root through `scripts/privileged-tests.sh`: both pass, the
real guest's proof plugging and unplugging one 128 MiB step in 87 ms. `r1.lifecycle.resize` passes
on Cloud Hypervisor with the system and data directories apart, at pool depth 0 and 2 (issue 0074's
verification).

## References

- `crates/vmm/ir/src/capability.rs` (the Cloud Hypervisor `CapabilityMatrix`)
- `crates/vmm/driver/src/proofs.rs`, `crates/vmm/driver/src/validate.rs` (`check_description`)
- `crates/runtime/daemon/src/backend.rs` (`cloud_hypervisor_config`)
- `crates/common/capability/src/capability.rs`
- Issues 0001, 0017

## Verification (2026-12-08, run 5)

Run 5 on the x86_64 KVM host (2026-12-08, the working tree of issues 0053 to 0074, the kit rebuilt with Cloud Hypervisor patch 0035): full acceptance with one worker, Cloud Hypervisor 73 passed, 0 failed, 51 ignored in 15 min 41 s (run 4: 54 passed, 18 failed); Firecracker 73 passed, 0 failed, 51 ignored in 18 min 56 s. Each ignored scenario names its reason (simulated backend only, or not built yet). Scoreboards `results/{ch,fc}-run5.json` under the host's run directory.
