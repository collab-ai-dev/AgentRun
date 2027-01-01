---
id: 76
title: "A node reads no CPU template catalog: no node applies a CPU template, and Cloud Hypervisor writes no CPU profile file"
type: feature
labels: [type/feature, area/node, area/vmm, priority/p2, needs/x86-kvm]
status: closed
opened: 2026-12-08
closed: 2027-01-01
milestone: M8
resolution: "fixed in b655d464"
---

## Summary

The design gives a node a catalog of CPU templates (`[cpu]`, `docs/vmm/jail.md`, "CPU templates"):
the node asks its driver once at start, qualifies every template the host presents, and pins one
per create; Firecracker gets the body with `PUT /cpu-config`, Cloud Hypervisor gets each qualified
template as a CPU profile file named by its digest. None of it is reachable: the node file has no
`[cpu]` section, the engine always asks its driver with no catalog, and the Cloud Hypervisor driver
writes no profile file. Every node runs the template derived from its host, which nothing applies:
the guest sees the host CPU. A checkpoint is then portable only between nodes of one CPU model, and
issue 0065's last criterion (a node with a CPU profile boots and restores on Cloud Hypervisor)
cannot be run.

## Motivation

A cell of mixed CPU models places a restore only on a node that qualified the checkpoint's CPU
template. Without a catalog every node presents only its own derived template, so a checkpoint
restores only where it was taken or on an identical host: migration, evacuation and the reuse of a
template's memory base across hosts are confined to one CPU model.

## Current behavior

- `crates/runtime/node-config`: no `[cpu]` section; `docs/operations/configuration.md` names a
  "`[cpu]` catalog" (`vmm.firecracker.cpu_template_helper`) that no setting provides.
- `crates/runtime/node/src/engine/mod.rs`: `driver.cpu_templates(None)` at the engine's build.
- `crates/vmm/cloud-hypervisor/src/driver.rs`: with a catalog, `cpu_templates` qualifies it and
  requires `cpu_profile_dir`, then `cpu_profile` names `<dir>/<digest>.json`; nothing writes those
  files, and the daemon never sets `cpu_profile_dir`.
- `crates/vmm/firecracker/src/driver.rs`: with a catalog, `cpu_templates` reads the host through
  the helper and keeps the qualified bodies: in place, but never reached.

## Proposed change

As sandbox-lab does (`crates/vmm/cloudhv/src/cpu_profile.rs`, `crates/vmm/core/src/cpu_template.rs`,
the Cloud Hypervisor driver's `cpu_templates`, `crates/runtime/sandboxlet/src/config.rs` `templates`):

1. The node file's `[cpu] templates`: catalog files in the helper's format, checked at load.
2. The engine asks its driver with the catalog where one is configured; a catalog the driver
   refuses fails the start, naming the template.
3. The Cloud Hypervisor driver reads the host's supported CPUID and feature MSRs from `/dev/kvm`,
   renders one profile file for each qualified template (every register of the host's KVM), and
   writes them in a directory of its run directory that each VMM's ruleset reads.
4. Tests: catalog parsing and refusal, the profile's rendering against a fixed host, and on the
   x86_64 host a create and a restore under a profile.

## Acceptance criteria

- [x] A node file's `[cpu] templates` reaches the driver; a catalog no template of which the host
      presents refuses the start, saying so.
- [x] On the x86_64 KVM host a Cloud Hypervisor node with a catalog boots a sandbox under the
      pinned template's profile and restores its checkpoint (issue 0065's last criterion).
- [x] A Firecracker node with a catalog and `vmm.firecracker.cpu_template_helper` boots under
      `PUT /cpu-config`, or the issue says why the host cannot run it.

## Fix (2026-12-08)

Working tree (not committed):

1. **The node file.** `[cpu] templates` (`crates/runtime/node-config/src/cpu.rs`): absolute, distinct, at
   most 32 files (as many as a registration states qualified); empty is no catalog. A catalog is refused
   on the simulated backend, and on Firecracker without `vmm.firecracker.cpu_template_helper`
   (`config.rs` `check_combinations`).
2. **Read at load.** `agentrund --check` and the control process's start ("validate the configuration")
   read every file (`crates/runtime/daemon/src/control.rs` `cpu_catalog`) into a
   `CpuTemplateCatalog` that keeps each file's name and body (`CatalogFile`, `CpuTemplateCatalog::read`
   in `crates/vmm/driver/src/cpu_template.rs`). A file that cannot be read or parsed refuses, named.
3. **The engine asks once.** `EngineParts::cpu_catalog` reaches `driver.cpu_templates` in
   `Engine::new`; a refusal fails the start. `qualify` now names each template's file, its digest and up
   to four reasons the host does not present it (`Exclusion` displays), and names the maximal templates
   of an ambiguous catalog. `Engine::cpu_templates` states the set; the node API's inventory reads it
   (`crates/runtime/node-api/src/facts/inventory.rs`). It used to call `driver.cpu_templates(None)` at
   every inventory and registration, which put a driver with a catalog back on its derived template.
4. **Cloud Hypervisor** (`crates/vmm/cloud-hypervisor/src/cpu_profile.rs`, `cpu_profile/kvm.rs`): the
   driver reads `KVM_GET_SUPPORTED_CPUID`, `KVM_GET_MSR_INDEX_LIST`, `KVM_GET_MSR_FEATURE_INDEX_LIST` and
   `KVM_GET_MSRS` on x86_64 Linux. Elsewhere it gives a typed refusal (`Unsupported`). It qualifies the
   catalog against that host and renders each qualified template as sandbox-lab does: every register of
   the supported CPUID is named, and a register the template constrains keeps the host's `x` bits. An
   inverted bit the host lacks reads as 0. Every MSR of the index and feature lists is required. Each
   profile is written by a rename to `<node.run_dir>/cpu-profiles/<hex>.json` (`0444`, directory `0755`).
   Files of templates no longer qualified are removed. The driver makes the directory when it is built,
   before any VMM spawn. The daemon sets `cpu_profile_dir` where a catalog is configured, and the
   ruleset already reads it. `vm.create` and a restore's rewrite name `{"File": path}`.
5. **Firecracker** keeps the catalog file's own body for `PUT /cpu-config`.
6. **Design.** `docs/vmm/jail.md` ("CPU templates": the KVM reads, the refusal, the profile files and
   their directory, the ruleset row), `docs/vmm/firecracker.md` (the body sent),
   `docs/operations/configuration.md` (`[cpu]`, `cpu.templates`, the combination rules).
7. **Tests.** Catalog files named and kept, refusals naming templates (`cpu_template.test.rs`). The
   render against a fixed host: hidden bits, kept registers, inverted bits with and without the host's,
   MSRs (`cpu_profile.test.rs`). On x86_64 Linux, `/dev/kvm` read for real. The profile files and modes,
   with stale files removed. The driver writing its profile and `vm.create` naming
   `{"File": path}`, and a refusal naming the file (`tests/driver.rs`). Firecracker through a stand-in
   helper: `PUT /cpu-config` sends the file's body, a refusal names it, and no helper refuses. The node
   file: bounds and combinations. The engine: a catalog reaches the driver, a create pins its template,
   and a refused catalog fails the start naming the file. The daemon: the CH config's profile directory,
   and the catalog read with a bad file named.
8. **Acceptance knob.** `AGENTRUN_ACCEPTANCE_CPU_TEMPLATES=<file>[,<file>...]` gives every node of a
   real run the catalog (`crates/tools/bench/tests/acceptance/real.rs`).

### On the VM (2026-12-08)

The host is x86_64 with KVM, and its `cpuid(0x7,0,ebx)` is `0xf1bf27eb`. The catalog has two files. Each
was written from what this host's `KVM_GET_SUPPORTED_CPUID` and Firecracker's `template dump` both report:

- `baseline.json`: the vendor, and the `cpuid(0x1,0)` ECX and EDX features required.
- `hide-rdseed.json`: the baseline, and `cpuid(0x7,0,ebx)` as the host's with RDSEED (bit 18) cleared.

`hide-rdseed.json` contains the baseline, so a node pins it. Each run used `--test-threads 1` under
`flock /data/aenv/agentrun-vm/acceptance.lock`, with this tree's `agentrund` and acceptance binary.

- **Cloud Hypervisor with the catalog**
  (`AGENTRUN_ACCEPTANCE_CPU_TEMPLATES=.../baseline.json,.../hide-rdseed.json`): `r1.lifecycle.` passed
  12 of 12 (boot, exec, file-transfer, pty, pause-resume-memory, pause-resume-filesystem, snapshot, fork-8,
  capture-again, rollback, resize, kill).
  - Every node logged both templates qualified, with the RDSEED one pinned: `CPU template qualified
    template=sha256:05b0f7f4… name=".../hide-rdseed.json" pinned=true profile=<node>/run/cpu-profiles/05b0f7f4….json`.
  - The profile directory held both files, `root` and `0444`.
  - A snapshot's saved `config.json` named `cpus.profile = {"File": "<node>/run/cpu-profiles/05b0f7f4….json"}`.
  - The restores of snapshot, rollback and fork-8 pass only where the checkpoint names a profile file
    (`ConfigRewrite::apply` refuses one without it on a node that applies a profile).
  - The profile files were copied during a boot. Each has 236 CPUID adjustments (the 59 supported leaves ×
    4 registers) and 124 required MSRs. The pinned profile's `0x7.0 EBX` is `{"mask": "0x0", "replacements":
    "0xf1bb27eb"}`: the guest reads `0xf1bb27eb`, without RDSEED. The baseline's is `{"mask": "0xffffffff",
    "replacements": "0x0"}`: the host's register.
- **Cloud Hypervisor without the catalog**: `r1.lifecycle.` passed 12 of 12, and no node logged a
  qualified template.
- **Firecracker with the catalog**: `r1.lifecycle.` passed 12 of 12, with
  `vmm.firecracker.cpu_template_helper` set to Firecracker's `cpu-template-helper`. The helper was built
  from `upstream/firecracker` (`--release --target x86_64-unknown-linux-musl`) in this agent's own
  directory. The VMM logs dumped at a kill show `The API server received a Put request on "/cpu-config"`,
  answered `204`. The run without the catalog sends none.
- **A finding that is not this issue's.** Under `flock <file> <command>` every Firecracker start was refused:
  `the spawn block: descriptor 3 of the spawn block is taken`. This happened with or without a catalog.
  `flock(1)` leaves its lock file open in the command without close-on-exec, so the test binary and every
  `agentrund` it spawns inherit it as descriptor 3, which the Firecracker spawn block reserves. Cloud
  Hypervisor reserves no spawn block. `flock -o` (close the descriptor in the command; flock still holds
  the lock) runs Firecracker cleanly. The daemon could also close inherited descriptors above 2 before it
  reserves the block.

### Found, not changed

- A restore and a disk pause name the node's pinned template, not the checkpoint's
  (`crates/runtime/node/src/restore/mod.rs`, `entry/disk_pause.rs`: `spec.cpu_template =
  core.cpu_templates.pinned`). The record keeps the checkpoint's template, but on Cloud Hypervisor the
  VMM is given the pinned one's profile. If a node qualified several templates, a checkpoint taken under one
  that is not pinned there (taken on a node with a smaller catalog) would be restored under another profile. No
  run reaches this: every node of a cell has the same catalog, and a node pins one template.
  Fixed since. Nodes with one catalog and unlike CPU models do reach it: each pins the best template its CPU
  presents, and the cell sends a checkpoint to every node that qualified its template. Firecracker refused such a
  restore (`the checkpoint's CPU template is not the VM's`). A restore now runs under the checkpoint's template; no
  run on two CPU models has shown it.
- Firecracker refuses every start when the control process inherits descriptor 3 ("descriptor 3 of the
  spawn block is taken"). `flock(1)` without `-o` passes its lock to the command it runs. The VM runs use
  `flock -o`. A service manager starts the process with descriptors 0 to 2 only.

## References

- `docs/vmm/jail.md` ("CPU templates"), `docs/vmm/README.md`, `docs/operations/configuration.md`
- Issue 0065 (the restore of a saved CPU profile)
