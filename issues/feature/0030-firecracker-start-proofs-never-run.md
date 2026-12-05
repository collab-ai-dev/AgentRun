---
id: 30
title: "Most Firecracker start proofs never run: rounds, pagemap, read advice, discard, direct I/O and others stay off on a real node"
type: feature
labels: [type/feature, area/vmm, area/node, priority/p1]
status: in-progress
opened: 2026-12-05
milestone: M1
---

## Summary

`docs/vmm/host-qualification.md` ("Feature matrix") decides each Firecracker feature whose probe
is a proof by running that proof at the control process's start. The daemon decides at step 9 only
the capabilities probed from the kernel or a binary (`decided_capabilities` in
`crates/runtime/daemon/src/backend.rs` keeps `ProbeSource::Kernel | ProbeSource::Binary`), and its
`run_start_proofs` (`FirecrackerBackend` in the same file) runs three proofs: the vCPU cgroup, the
memory device and memory hotplug. Every other proof capability is never decided, so
`HostCapabilities::is_enabled` answers `false` and its feature is off:

| Capability | Kind | Proof in code | Effect today |
|---|---|---|---|
| `firecracker_rounds` | optional | none | `NodeFeatures::rounds` is false: `FirecrackerDriver::takes_rounds` answers false, and every running migration stops its guest once, with no rounds |
| `firecracker_pagemap` | optional | none | VMs restored from a file run on the dirty log |
| `firecracker_read_advice` | optional | none | Every restore reads around its faults |
| `firecracker_discard` | optional | `proofs::discard`, never called | No drive offers discard |
| `firecracker_direct_io` | optional | `proofs::direct_io`, never called | Host block devices use the page cache |
| `firecracker_pmem_device`, `lower_dax` | optional | none | No served image is pmem |
| `firecracker_memory_runs` | required | `proofs::memory_runs`, never called | A binary without the field is never refused |
| `firecracker_tap_queue` | required | none | A host whose VM cannot start with an inherited TAP is never refused |

## Motivation

Found while building the rounds differential (issue 0028): the control logs of the real R3 runs
on the Lima VM (four scenarios, Firecracker v1.18.0-dev) hold no `a handoff's rounds ended` line,
and their `capability decided` lines stop at `firecracker_memory_unplug`. The rounds path of issue
0008 (rounds placed into a part, the stop over the last round) has never run on a real VMM, and
every density feature above is off on every real node.

## Current behavior

```
capability decided ... capability="firecracker_memory_hotplug" ... enabled=true
capability decided ... capability="firecracker_memory_unplug" ... enabled=true
```

and nothing for the capabilities in the table. `NodeFeatures::from_capabilities`
(`crates/vmm/firecracker/src/config.rs`) reads them from the step-9 decisions, which never hold
them; the driver has setters only for the three proofs that run (`set_vcpu_cgroup_proved`,
`set_memory_device_proved`, `set_memory_hotplug_proved`).

## Proposed solution

For each capability of the table: its proof as the feature matrix states it (in
`crates/vmm/firecracker/src/proofs.rs`, kept per binary and kernel as the memory device proof's
answer is), run by `run_start_proofs` with the configured setting (`off` decides it off without a
proof; `on` refuses the start where the proof fails; `auto` takes the proof's answer), one
`capability decided` line each, and a driver setter the decision reaches before the node serves.
The rounds proof first, as the rounds differential needs it.

## Alternatives considered

Deciding them on at step 9 without a proof: the design names each proof, and a feature that a
binary or kernel lacks would fail sandboxes instead of being off.

## Progress

In progress (an agent of the issue 0030 worktree; commits 14448c2 to 737a140). The proofs that
need no node host now run at step 9, before the driver is composed, and their answers are the
decision's probes, so each one gets its `capability decided` line and the settings' rules
(`required` and `on` refuse, `auto` takes the answer, `off` runs no proof). Each proof runs only
after the binary passes its version and flag probes, and the proofs run in parallel. An answer
that held is kept per binary, guest kernel, tools drive and host kernel.

- `crates/vmm/firecracker/src/start_proofs.rs`: `START_PROOFS` and `prove`. They cover
  `firecracker_memory_runs`, `firecracker_discard`, `firecracker_direct_io` (over a 1 MiB loop
  device), `firecracker_read_advice`, `firecracker_rounds`, `firecracker_pagemap` (after its
  `PAGEMAP_SCAN` precondition), `firecracker_pmem_device`, and `lower_dax`, which takes the pmem
  proof's answer.
- `crates/vmm/firecracker/src/rounds_proof.rs`: the rounds proof (two harvests through the lent
  set of a round, one while the guest runs and one paused) and the pagemap proof.
- `crates/vmm/firecracker/src/proofs.rs`: the read advice and pmem device proofs.
- `crates/runtime/daemon/src/backend.rs`: `decided_capabilities` takes `START_PROOFS` on
  Firecracker. `start_proof_answers` and `prove_at_start` run the proofs from `qualify` in
  `control.rs`. `NodeFeatures::from_capabilities` reads the answers, so no driver setter was
  needed.
- `Prober::precondition` (`crates/common/capability/src/probe/mod.rs`): a capability's kernel
  part alone.
- The driver lends the pagemap only to a VM that loads with tracking on.

The design readings this took are in `docs/decisions/open-questions-vmm-guest.md` ("Found while
deciding Firecracker's features by their proofs").

Not yet done:

- `firecracker_tap_queue` has no proof (it needs a TAP and an inherited descriptor). It stays
  undecided, so a host that would fail it is not refused.
- The proofs ran on the real VMM of the Lima VM at each node's start of the acceptance runs, and
  a real running migration took rounds (`a handoff's rounds ended … rounds=2 end="converged"` in
  `named.rounds-differential`, after issue 0032).

## Acceptance criteria

- [x] `firecracker_rounds`: two harvests on a probe VM decide it.
- [x] A real running migration takes rounds (`a handoff's rounds ended` with `rounds` of 1 or
      more).
- [x] Each other capability of the table except `firecracker_tap_queue` is decided by its proof
      and logged at start.
- [ ] `firecracker_tap_queue` is decided by its proof.
- [x] A required capability whose proof fails refuses the start.

## References

- `docs/vmm/host-qualification.md` ("Feature matrix"), `docs/vmm/firecracker.md` (proofs)
- `crates/runtime/daemon/src/backend.rs` (`decided_capabilities`, `run_start_proofs`),
  `crates/vmm/firecracker/src/proofs.rs`, `crates/vmm/firecracker/src/config.rs`
  (`NodeFeatures::from_capabilities`), `crates/common/capability/src/capability.rs`
- Issues 0008, 0028
