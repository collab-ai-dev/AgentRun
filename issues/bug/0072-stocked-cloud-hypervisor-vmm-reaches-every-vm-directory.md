---
id: 72
title: "A stocked Cloud Hypervisor VMM's ruleset grants every VM directory of each delta root: a compromised VMM can read every other VM's group-readable deltas"
type: bug
labels: [type/bug, area/vmm, area/security, priority/p2]
status: closed
opened: 2026-12-08
milestone: M8
closed: 2026-12-18
resolution: fixed in 95f4b56 (each stocked VMM's ruleset grants its own directory of each delta root, never `vms/`); its privileged test runs and passes since 5234b1b
---

## Summary

A Cloud Hypervisor VMM spawned for the stock, before its VM is known, gets `<root>/vms` of every delta
root in its Landlock ruleset, with read, write and truncate (`crates/vmm/cloud-hypervisor/src/spawn.rs`
`plan_ruleset`). Every file a VM has used is readable by `account_group`, the group every VMM account
belongs to, so the ruleset is what keeps one VMM from another VM's deltas. A stocked VMM's ruleset does
not do that. Firecracker's spawn has no such grant.

## Environment

- Commit: `b6f9ce9` plus the working tree (`feat/linuxvm`); found by reading the code while comparing with
  sandbox-lab, not by a run.

## Steps to reproduce

1. Enable the process stock on a Cloud Hypervisor node.
2. Take a stocked VMM for a VM, then read another VM's sealed delta from inside that VMM's jail.

## Expected behavior

A VMM reaches only its own VM's directories (`docs/vmm/jail.md`, "The VM's delta directory: read and write
its own files").

## Actual behavior

By the code: a stocked VMM can open any group-readable file under `<root>/vms` of each data directory.
Not exercised.

## Logs and evidence

None. Code reading.

## Analysis

- A VM's delta directory is its writer's directory, named by the node's chain layout
  (`crates/vmm/cloud-hypervisor/src/driver.rs` `delta_dir_of`). A ruleset fixed before `exec` cannot name it
  for a VM not known yet, so the spawn grants the parent.
- Sandbox-lab names a VMM's delta directories by its backend ID in every root at the spawn
  (`crates/vmm/cloudhv/src/driver/layers.rs:179-189`, `vm_dirs_everywhere`), so the ruleset names them exactly,
  and a taken VM's files are laid out there.
- Making stock usable (issue 0064, the chain given at `take`) makes this reachable.

## Proposed next steps

1. Name each VMM's delta directory by its backend ID in each delta root, made at the spawn, and lay a taken
   VM's writers there; grant only those directories.
2. Put the capture staging directory of issue 0064 there too.
3. A privileged test: from a stocked VMM's ruleset, another VM's delta is refused.

## Acceptance criteria

- [x] No VMM's ruleset grants a directory that holds another VM's files.
- [x] A test shows a stocked VMM refused another VM's delta (`agentrun-vmm-cloud-hypervisor`
      `tests/spawn.rs`, run as root in the Linux VM (aarch64, kernel 7.0, cgroup v2) on 2026-12-18:
      busybox `cat` under the stocked VMM's ruleset reads its own directory and is refused
      `vms/sandbox.g1` with `EACCES`). See "Privileged test (2026-12-18)" below.

## Fix (2026-12-08)

- The Cloud Hypervisor driver implements `take_process` and `give_back_process`.
- A VMM spawned before its VM is known (the stock, or one a start takes) gets `vms/<backend id>` in every
  delta root. They are made at the spawn (`0755`, user 0), each with `capture/` (`0700`). Its ruleset
  grants exactly those directories. `vms/` itself is never granted.
- When a start claims the process, the directory that holds the VM's writers is kept for the node, and
  the others are removed. A VM laid out anywhere else is refused, and the VMM ends.
- A start that knows only its chain directory never takes a stocked VMM.
- The daemon sets `delta_roots` to each data directory's `deltas`.
- Stock surplus, a process given back, a failed spawn, and leftovers reclaimed at start all remove their
  own directories.
- Design: `docs/vmm/jail.md` and `docs/vmm/cloud-hypervisor.md` (the Stock row).

Tests:

- `ruleset.test.rs` and `spawn.test.rs`: another VM's delta is granted nothing.
- `tests/driver.rs`: the stock is taken, given back or never claimed, the second root is kept, and a
  foreign layout is refused.
- `daemon backend.test.rs`.

A privileged test in `tests/spawn.rs` runs busybox `cat` under a stocked ruleset. Its own delta reads and
another VM's is refused. It needs root, cgroup v2 and a netns. It was compiled but not run.

## Privileged test (2026-12-18)

The test failed when it first ran as root, at a different line on each run (153, 183, 315). Every jailed
child ran `execve("/bin/busybox", ["cloud-hypervisor", ...])` and exited 127. The host's plan names the
program `cloud-hypervisor` (`linux.rs` `PROGRAM`), and a multi-call busybox picks its applet from that
first word. So the `sleep` died before the test read its `/proc` entries, and the own-delta `cat` never ran.
The other-VM check passed only because `assert_ne!(.., Exited(0))` also accepts 127. The product was
right; the test was wrong.

The fix, done the way the Firecracker spawn test does it:

- The test builds each request as the node does (`VmmCommand::new`) and plans it with `LinuxHost::plan`.
  It then replaces `plan.argv` with the applet's words (`sleep 60`, `cat <file>`).
- It runs that plan through `LinuxHost::spawn_planned`, a new public method. This is the part of
  `ChHost::spawn` that comes after planning: it makes the leaf (or a ready leaf's `vcpus`) and the
  ruleset's directories, runs the plan, and binds the clone's pidfd as a child. `ChHost::spawn` is now
  `plan` then `spawn_planned`, so the test covers the product's own path, the reaping exit watcher
  included.
- The Cloud Hypervisor binary part (`AGENTRUN_CLOUD_HYPERVISOR_BINARY`) still runs `ChHost::spawn` with
  the node's own argument list.
- No assertion changed.

Runs as root in the Linux VM (aarch64, kernel 7.0.0-44, cgroup v2, busybox-static), each one passed:

- Five runs with busybox alone. The Cloud Hypervisor part was skipped because no binary was named.
- Six runs with `AGENTRUN_CLOUD_HYPERVISOR_BINARY` set: three with a static v55.0 build and three with
  `/opt/acceptance-kvm/cloud-hypervisor`. The jailed VMM answered `vmm.ping` on its socket in `vmm/`.
- Under `strace -f`, the stocked VMM's `cat` opened `vms/ch-…-3/drive-0.cow` and exited 0. The other
  `cat` was refused `vms/sandbox.g1/drive-0.cow` with `EACCES`, though that file is mode `0444`, and
  exited 1.
- No cgroup, network namespace or temporary directory was left behind.

It has not run on the x86_64 host (`scripts/privileged-tests.sh`), which was out of reach.

## References

- `crates/vmm/cloud-hypervisor/src/spawn.rs` (`plan_ruleset`), `docs/vmm/jail.md`
- Issue 0064
