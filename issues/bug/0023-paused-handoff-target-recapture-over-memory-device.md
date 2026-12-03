---
id: 23
title: "A paused handoff's target cannot pause a guest it restored over a memory device"
type: bug
labels: [type/bug, area/node, area/vmm, priority/p1]
status: open
opened: 2026-12-04
milestone: M8
---

## Summary

On Firecracker, `r3.migration.paused` fails. The target of a paused transfer restores the
checkpoint over the remote process's memory device and then pauses the run at once on its own
checkpoint. That checkpoint asks the VMM for an image of every page, which Firecracker refuses for a
guest that did not boot. The source never lets the paused sandbox go.

## Environment

- Commit: `164bd0a` plus the uncommitted work of agent `regress`: content-named delta layers, and
  a backing reading the objects a hold installed.
- Host: Apple M3, macOS 26.5.2; Lima VM `agentrun` (vz, aarch64, nested KVM).
- Backend: Firecracker v1.18.0-dev (`/opt/acceptance-kvm/firecracker-mmio`); guest memory 512 MiB.
- The remote process serves devices (`serves_devices=true`).

## Steps to reproduce

1. Build the daemon and the harness for the VM, and a tools drive the jailer can read
   (`/opt/regress/tools/tools.erofs`).
2. Run `r3.migration.paused` with `AGENTRUN_ACCEPTANCE_BACKEND=firecracker` and `MEM=512`.

## Expected behavior

The target holds the sandbox paused, the source lets it go, and the scenario passes within 40 s.

## Actual behavior

`the source lets the paused sandbox go: not within 40000 ms`. The closure import succeeds
(`objects=8 bytes=1318111`), and the restore over the memory device succeeds. The target's pause
then fails:

```text
WARN agentrun_node::engine::journal: an operation ends with a failure error=0: the VMM failed to checkpoint, at crates/runtime/node/src/entry/pause.rs
1: checkpoint is unsupported: an image holds every page only at a booted guest's first capture; a full dump is refused
WARN agentrun_daemon::keepers: an unheld backing was not closed ... memory backing ... is already opening or closing
```

## Analysis

- `LocalAssembly::memory_form` (`crates/runtime/node/src/subsystems/local.rs`) answers `Layered`
  only where the run directory holds a memory writer, and otherwise `Image`. A run restored over
  a memory device has no writer, so the pause asks for `Image`. Firecracker allows `Image` only
  at a booted guest's first capture (`check_memory_form` in the simulated backend mirrors this).
- The design's capture of a guest restored over a device is a diff over the served chain: the
  pages written since it was paged in. Today only a running handoff's held capture encodes a diff
  over a chain (`over_rounds_plan` in `crates/runtime/node/src/entry/publish.rs`).
- The reading "A paused handoff's target and its activation"
  (`docs/decisions/open-questions-mobility.md`) has the target restore and pause at once. That
  holds on a node with no device, where the memory is a local file. The simulated backend passes
  this way.
- Before the chain transfer (issue 0016), this scenario failed earlier, at the import. This
  failure is newly exposed, not a regression.

## Proposed next steps

1. Pick the memory form of a capture of a run over a memory device. Either capture a `Diff` and
   publish it as an extension of the served chain, or install the paused row from the fetched
   closure without starting a VM, as the design's paused transfer says.
2. Then rerun `r3.migration.paused` on Firecracker.

## Acceptance criteria

- [ ] `r3.migration.paused` passes on Firecracker with the remote process serving devices.
- [ ] A pause of a run restored over a memory device asks a memory form the backend accepts.

## References

- `crates/runtime/node/src/subsystems/local.rs` (`memory_form`), `crates/runtime/node/src/entry/pause.rs`
- `docs/lifecycle/migration.md` (paused transfer), `docs/node/memory/capture.md`
- Issue 0016 (the chain transfer that exposed this)
