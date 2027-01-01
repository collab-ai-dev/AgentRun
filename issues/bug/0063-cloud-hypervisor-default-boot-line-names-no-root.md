---
id: 63
title: "A Cloud Hypervisor node's default boot line names no root: every guest panics before its init"
type: bug
labels: [type/bug, area/node, area/vmm, priority/p1, needs/x86-kvm]
status: closed
opened: 2026-12-08
closed: 2027-01-01
milestone: M8
resolution: "fixed in 2a10bb5d"
---

## Summary

A node whose file names no `vmm.cloud_hv.boot_args` gives its Cloud Hypervisor guests
Firecracker's default base command line, which has no root argument. Firecracker appends
` root=/dev/vda ro` itself; Cloud Hypervisor appends nothing. So every guest kernel panics with
`VFS: Cannot open root device ""`, reboots, and the VMM exits. Every create on such a node fails at
its attempt budget. On the x86_64 KVM host every Cloud Hypervisor acceptance scenario that boots a
guest failed this way. Fixed in the working tree by the agent that ran the x86_64 regression.

## Environment

- Host: x86_64 bare-metal KVM, kernel 7.0, Ubuntu 26.04, 240 CPUs.
- Cloud Hypervisor v55 with AgentRun's series; guest kernel `cloud-hypervisor-x86_64/vmlinux`
  (6.18.48+); the acceptance harness's node file, which sets no `boot_args`.

## Steps to reproduce

1. A Cloud Hypervisor kit (`AGENTRUN_ACCEPTANCE_BACKEND=cloud-hypervisor`).
2. `acceptance --exact r1.lifecycle.boot`.

## Expected behavior

The default on Cloud Hypervisor is Firecracker's "with `root=/dev/vda rw` after `panic=1`"
(`docs/guest/boot-contract.md`, "Kernel command line", the Base row). sandbox-lab's example node file
uses the same line. The guest mounts the tools drive as its root and runs `/agentrun/init`.

## Actual behavior

`GuestBase::of_node_file` (`crates/runtime/node/src/entry/register.rs`) fell back to
`DEFAULT_BOOT_ARGS` for both backends. The create ran out of its attempt budget after 60 s, three
attempts in a row, and the scenario reported `no answer within 180 s (a hung step)`. The node
gives a Cloud Hypervisor VM no console, so nothing showed the panic. It was read from a diagnostic
build whose serial port wrote to the control log.

## Logs and evidence

```text
WARN agentrun_node::engine::journal: an operation ends with a failure error=0: the attempt's budget ran out
WARN agentrun_vmm_driver::vmm_log: the VMM's log ... why="a kill found the VMM exited"
guest: Kernel command line: console=ttyS0 reboot=k panic=1 i8042.dumbkbd ... init=/agentrun/init agentrun_root=block:/dev/vdb ...
guest: virtio_blk virtio0: [vda] 5120 4096-byte logical blocks (21.0 MB/20.0 MiB)
guest: /dev/root: Can't open blockdev
guest: VFS: Cannot open root device "" or unknown-block(0,0): error -6
after the fix: r1.lifecycle.boot ... ok (Cloud Hypervisor, x86_64)
```

## Analysis

- The unit test `a_node_file_that_names_no_command_line_boots_the_quiet_default` asserted the
  same default for both backends, so it kept the defect.
- The Cloud Hypervisor driver's own tests and the daemon's test support pass `root=/dev/vda rw`
  explicitly, so no test booted a node default on Cloud Hypervisor.
- Issue 0001's nested aarch64 guests stopped earlier, at their first disk read (a lost interrupt),
  so this defect was hidden there. It would have stopped them at the root mount even on a sound
  aarch64 host.

## Proposed next steps

Working tree (not committed): `DEFAULT_CLOUD_HV_BOOT_ARGS` in `register.rs`, the design's line,
chosen when the Cloud Hypervisor section names no `boot_args`. The default test now checks each
backend's own default. A new test checks that only the Cloud Hypervisor default names
`root=/dev/vda`, right after `panic=1`, and that it is otherwise Firecracker's line.

Open: whether the node should refuse a configured Cloud Hypervisor `boot_args` that names no
`root=`. Such a line boots no guest, and the failure is silent without a console.

## Acceptance criteria

- [x] `r1.lifecycle.boot` passes on Cloud Hypervisor on the x86_64 host with no `boot_args`.
- [x] The R1 run on Cloud Hypervisor (issue 0001) passes its lifecycle scenarios (run 4; all but
      `resize`, issue 0067).

## Review against sandbox-lab (2026-12-08)

Sandbox-lab's default line is the same as this fix (`crates/runtime/sandboxlet/src/config.rs:768`), but its
Cloud Hypervisor driver does not rely on it: `rootfs_boot_args` (`crates/vmm/cloudhv/src/driver/rootfs.rs:100-122`)
drops every `root=`, `rootflags=`, `ro` and `rw` of the base and appends `root=/dev/vda ro` whenever there is
a tools drive, as its Firecracker driver does. A configured line with no `root=` still boots.

Verdict: sandbox-lab is better (availability: no base line can leave every guest without a root; one default
for both backends). The working-tree fix is correct as the design stands: the Base row of
`docs/guest/boot-contract.md` puts `root=/dev/vda rw` in Cloud Hypervisor's base.

Recommendation: change the Base row first ("on Cloud Hypervisor the driver appends ` root=/dev/vda ro`, as
Firecracker's does", and `root=` becomes an argument the driver renders, refused in a base). Then in
`crates/vmm/cloud-hypervisor/src/translate.rs` `kernel_cmdline` drop those words from the base and push
`root=/dev/vda ro` before `init=`, and delete `DEFAULT_CLOUD_HV_BOOT_ARGS`.

## Fix (2026-12-08)

Sandbox-lab's approach, replacing the working-tree default: the Cloud Hypervisor driver renders the
root itself, as Firecracker's does.

- `crates/vmm/cloud-hypervisor/src/translate.rs` (`kernel_cmdline`): the base loses every `root=`,
  `rootflags=`, `ro` and `rw`, and the line takes `root=<tools drive> ro` (the tools drive is the
  first drive of every kernel-booted guest: `/dev/vda`) right before `init=`. That is Firecracker's
  rule: its root drive is the tools drive of a kernel-booted guest.
- `crates/runtime/node/src/entry/register.rs`: `DEFAULT_CLOUD_HV_BOOT_ARGS` is gone; both backends
  take `DEFAULT_BOOT_ARGS`, which names no root. Its test checks one default for both backends and no
  root word in it.
- Design: `docs/guest/boot-contract.md`, the Base row ("Default on both backends ... on Cloud
  Hypervisor the driver appends ` root=/dev/vda ro`, as Firecracker's does, before `init=`, after
  dropping every `root=`, `rootflags=`, `ro` and `rw` the base names") and the paragraph on the
  line's bound.

**Reading taken: strip, not refuse.** The node-start check (`agentrun_guest_wire::boot::base_command_line`)
refuses base words that could only break what the driver renders (`init=`, `maxcpus=`, `pci=`, ...).
A root word in a base is what every node file written to the previous design carries (its own Cloud
Hypervisor default was `root=/dev/vda rw`, as is sandbox-lab's example and the CH driver's and the
daemon's test support), so refusing it would stop such a node at its first start after the upgrade.
On Firecracker the base's root words are already harmless (the VMM's appended root, last on the
line, wins), so refusing them there would add a refusal with no benefit. Stripping serves
availability and makes the two backends behave alike; the open question of this issue (refuse a
Cloud Hypervisor `boot_args` with no `root=`) is moot: no base can leave a guest without a root.

Outside my files: `crates/vmm/cloud-hypervisor/tests/driver.rs` (one assertion: the boot's line now
starts `... panic=1 root=/dev/vda ro init=/agentrun/init`, its base's `root=/dev/vda rw` dropped).

Tests, on the x86_64 VM and on macOS, over `HEAD` plus this change: `cargo test -p
agentrun-vmm-cloud-hypervisor` (translate: `the_driver_renders_the_root_and_drops_any_the_base_names`,
`the_command_line_is_bounded_and_ordered`; `tests/driver.rs` 40 pass, its boot test included),
`cargo test -p agentrun-node --lib entry::register` (33 pass). Still to run by the lead:
`r1.lifecycle.boot` on Cloud Hypervisor with no `boot_args` (the criteria above were ticked for the
earlier fix and need this one's run).

## References

- `crates/runtime/node/src/entry/register.rs` (`DEFAULT_BOOT_ARGS`, `DEFAULT_CLOUD_HV_BOOT_ARGS`,
  `GuestBase::of_node_file`), `register.test.rs`
- `crates/vmm/firecracker/src/plan.rs` (`FIRECRACKER_ROOT_SUFFIX`)
- `crates/vmm/cloud-hypervisor/src/translate.rs` (`kernel_cmdline`, the null serial port)
- Issues 0001, 0017
