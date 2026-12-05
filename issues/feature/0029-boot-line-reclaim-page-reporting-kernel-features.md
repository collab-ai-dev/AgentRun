---
id: 29
title: "The cold boot's command line has no DAMON reclaim, page reporting or kernel features; a restore's hello no reclaim age"
type: feature
labels: [type/feature, area/vmm, area/node, area/guest, priority/p2, needs/real-kernel]
status: closed
opened: 2026-12-05
closed: 2026-12-06
milestone: M1
---

## Summary

`docs/guest/boot-contract.md` ("Kernel command line") gives the node three rows that no code
renders:

- **DAMON reclaim**: `damon_reclaim.*` with the sandbox class's age (`enabled=Y`, `min_age`,
  `quota_ms=20`, `quota_sz=1073741824`, `quota_reset_interval_ms=500`, `wmarks_high=990`,
  `wmarks_mid=990`, `wmarks_low=200`, `wmarks_interval=1000000`, `skip_anon=Y`, and the monitored
  range spelled out to skip the PCI hole, by architecture and memory size), unless the base names
  it; a guest whose memory grows gets `agentrun_reclaim_min_age_ms=` instead, and its agent runs
  the reclaim.
- **Page reporting**: `page_reporting.page_reporting_order=6` unless the base names it.
- **Kernel features**: after the base, `mitigations=off` (guests outside the sentry only),
  `nowatchdog`, `selinux=0`, `debugfs=off` and, on an x86_64 node, `nopvspin`, each unless its
  feature of `vmm.firecracker.kernel_features` / `vmm.cloud_hv.kernel_features`
  (`cpu_mitigations`, `lockup_detector`, `selinux`, `debugfs`, `pv_spinlocks`) is `true` or the
  base names one of its arguments; Android keeps SELinux and debugfs unless told otherwise; a UEFI
  guest gets none; the node logs once at start what a cold-booted guest keeps of each.

And `docs/vmm/jail.md` ("Class", the reclaim age) and `docs/contracts/guest-wire.md` give a
restored best-effort guest its class's reclaim age in the hello.

## Motivation

Without the reclaim words no guest gives back file pages it stopped using: DAMON reclaim is "on by
default for every guest booted cold" (`docs/node/memory/README.md`), and the density the memory
pages count on assumes it. Without page reporting at order 6 a large privately mapped guest can
pass the default `max_map_count`. Without the kernel features every guest runs the kernel's
mitigations, its lockup detector, SELinux and debugfs, which the design turns off by default, and
x86_64 guests keep the paravirtual spinlock whose lost kick the boot contract records.

## Current behavior

Found while looking for a way to run the agent's DAMON context in a real guest (issue 0020).

- `crates/vmm/firecracker/src/plan.rs` `kernel_command_line` and
  `crates/vmm/cloud-hypervisor/src/translate.rs` render the base, `init=`, `agentrun_root=`,
  `agentrun_disk_atime=`, `maxcpus=`, `memhp_default_state=`, the lower stack and Android's word,
  and nothing of the three rows: no crate names `damon_reclaim.`, `page_reporting_order`,
  `nowatchdog`, `selinux=0`, `debugfs=off` or `nopvspin`.
- `agentrun_guest_wire::boot::BootArguments` can render `agentrun_reclaim_min_age_ms`, but no
  driver builds one with it set.
- `crates/runtime/node-config/src/lifecycle.rs` reads `classes.*.reclaim_min_age_ms` (30,000 and
  5,000); nothing reads it.
- `crates/runtime/node/src/subsystems/link.rs` sends a restore's hello as
  `Hello::restore(seed, None)`: no reclaim age.
- `agentrun_node_config::KernelFeatures` and `vmm.firecracker.kernel_features` /
  `vmm.cloud_hv.kernel_features` (`docs/inventories/settings.md`) are read from the node file,
  but nothing past the configuration uses them, and `selinux` / `debugfs` are plain `bool`s, so an
  Android guest cannot tell "unset" (keep them) from `false` (turn them off).

The kit's guest kernel (6.18.48) has `damon_reclaim` built in, so a real Firecracker guest would
run it once the words are there.

## Proposed solution

1. `vmm.firecracker.kernel_features` and `vmm.cloud_hv.kernel_features` in the node configuration,
   checked at start; the start's log line of what a cold boot keeps.
2. The sandbox's class reclaim age and the node's kernel features carried to the drivers with the
   VM's description; each driver renders the three rows after the base, in the contract's order,
   skipping a word the base names.
3. A restore's hello carries the class's reclaim age for a best-effort guest.

## Alternatives considered

None: the design states the words and their order.

## Acceptance criteria

- [x] A cold boot's command line on both drivers carries the DAMON reclaim words with the class's
      age and the range for its architecture and memory size, or `agentrun_reclaim_min_age_ms=`
      for a guest whose memory grows; page reporting at order 6; the kernel features; each left out
      where the base names it.
- [x] `kernel_features` is read and checked from the node configuration, and the start logs what
      a cold boot keeps.
- [x] A restored best-effort guest's hello carries its class's reclaim age.
- [x] On real Firecracker, a booted guest's `/sys/module/damon_reclaim/parameters/enabled` reads
      `Y` (and a growing guest's agent runs its DAMON context: issue 0020's DAMON row).

## Progress

The first three criteria are built and tested on macOS against the fake and simulated drivers;
the fourth passes on real Firecracker. Resolution: done in the commit after `80b4c7b`.

- **The line.** `agentrun_vmm_driver::boot_line` renders the three rows: `BootLine` (the class's
  age and the node's `KernelFeatures`) travels in `CreateRequest::boot_line`, and both drivers
  append `node_words` after their own words. The words are DAMON reclaim with `min_age` in µs and
  the monitored range by architecture and boot memory (or `agentrun_reclaim_min_age_ms=` for a
  guest whose memory grows), `page_reporting.page_reporting_order=6`, then the features. A word
  whose parameter the base names is left out (the range's two ends as a pair), a sentry guest
  takes no `mitigations=off`, Android keeps SELinux and debugfs unless told, and a UEFI guest gets
  none. The create and disk-only cold boots pass their class's line.
- **The configuration.** `kernel_features.selinux` and `.debugfs` become optional, so an Android
  guest can tell unset from `false`; `classes.*.reclaim_min_age_ms` is checked to 1 ms – 1 day,
  and a class section that names no age now keeps its own class's default (it took the
  latency-sensitive 30,000 before). The node's base command line is checked at start: one that
  names a word the layout fixes (`init=`, `maxcpus=`, `agentrun_root=`, …) is refused, while a
  reclaim or feature parameter in it is kept and the node leaves its own word out. The daemon logs
  once at start, on a real backend, what a cold-booted guest keeps of each feature.
- **The restore.** `RestoreInput::class` carries the create's class, the checkpoint's own on a
  resume, latency-sensitive for warm stock; a best-effort guest's hello carries
  `Hello::restore(seed, Some(age))`, a latency-sensitive one none.
- **Readings taken** where the design is silent (the rows' place on the line, what "unless the
  base names it" leaves out, which arguments name a feature, Android's SELinux and debugfs, the
  class a restore names, the age's bounds) are in `docs/decisions/open-questions-vmm-guest.md`.

Tests: `cargo test` passes for `agentrun-vmm-driver` (109, 14 of them new for the line),
`-vmm-firecracker`, `-vmm-cloud-hypervisor`, `-vmm-simulated`, `-node-config` (86 and 3 examples),
`-node` (596), `-node-api`, `-daemon` and `-mounts`; `cargo clippy --all-targets -- -D warnings`
is clean for each.

- **On real Firecracker** (the Lima VM, the kit's 6.18.48 kernel, a tools drive built from the
  tree): the acceptance scenario `r1.guest.damon-reclaim` passes (132 s). A cold-booted guest's
  `/proc/cmdline` carries `nowatchdog`, `selinux=0`, `debugfs=off` and `mitigations=off`. Its
  `damon_reclaim` reads `enabled` `Y`, `min_age` the class's age in µs and `skip_anon` `Y`, and
  `page_reporting_order` reads 6. A growing best-effort guest's line carries
  `agentrun_reclaim_min_age_ms=5000` and its module stays `N`. The rest of that run is issue
  0020's DAMON row.
- **Found by that scenario and fixed**: the node's record answered every sandbox
  `latency_sensitive` and unlimited, because the stored record kept no class. The record now keeps
  the create's `class` and `limits` (`docs/node/store.md`, and "The class and limits a node's
  record answers" in `docs/decisions/open-questions-node.md`). Test:
  `a_record_answers_the_class_and_limits_its_create_asked_for`.
- **The acceptance kit's tools drive was stale**: `/opt/acceptance-kvm/tools/tools.erofs` predates
  the agent's DAMON context (built before `1a7bf44`). A drive built from the tree with
  `scripts/guest/build-tools-drive.sh` is at `/opt/acceptance-kvm/tools-current/tools.erofs`.

Found on the way, not in this issue: a restore does not apply its sandbox's priority or limits to
  the restored description, so a disk-only checkpoint booted cold takes the class its description
  was saved with.

## References

- `docs/guest/boot-contract.md` ("Kernel command line"), `docs/node/memory/README.md` (DAMON
  reclaim), `docs/vmm/jail.md` ("Class"), `docs/contracts/guest-wire.md` (boot arguments, the
  restore seed), `docs/inventories/settings.md` (`kernel_features`, `reclaim_min_age_ms`)
- Issue 0020 (the DAMON row of the real-kernel table)
