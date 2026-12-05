---
id: 29
title: "The cold boot's command line has no DAMON reclaim, page reporting or kernel features; a restore's hello no reclaim age"
type: feature
labels: [type/feature, area/vmm, area/node, area/guest, priority/p2]
status: open
opened: 2026-12-05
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
- `KernelFeatures` and `vmm.*.kernel_features` (`docs/inventories/settings.md`) do not exist.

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

- [ ] A cold boot's command line on both drivers carries the DAMON reclaim words with the class's
      age and the range for its architecture and memory size, or `agentrun_reclaim_min_age_ms=`
      for a guest whose memory grows; page reporting at order 6; the kernel features; each left out
      where the base names it.
- [ ] `kernel_features` is read and checked from the node configuration, and the start logs what
      a cold boot keeps.
- [ ] A restored best-effort guest's hello carries its class's reclaim age.
- [ ] On real Firecracker, a booted guest's `/sys/module/damon_reclaim/parameters/enabled` reads
      `Y` (and a growing guest's agent runs its DAMON context: issue 0020's DAMON row).

## References

- `docs/guest/boot-contract.md` ("Kernel command line"), `docs/node/memory/README.md` (DAMON
  reclaim), `docs/vmm/jail.md` ("Class"), `docs/contracts/guest-wire.md` (boot arguments, the
  restore seed), `docs/inventories/settings.md` (`kernel_features`, `reclaim_min_age_ms`)
- Issue 0020 (the DAMON row of the real-kernel table)
