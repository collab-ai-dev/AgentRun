---
id: 33
title: "A paused handoff of a guest restored over served devices stalls at the target after the closure's import"
type: bug
labels: [type/bug, area/node, area/remote, platform/aarch64, priority/p1, needs/real-kernel]
status: open
opened: 2026-12-05
milestone: M8
---

## Summary

On real Firecracker, an evacuation of a guest restored from a published snapshot over the remote
process's devices pauses and captures it on the source, the target imports the closure from the
source, and then nothing: the target starts no VMM and logs nothing, and the sandbox stays
`restoring` until the scenario's bound.

## Environment

- `feat/flat` at `61ca2f5`; Lima VM `agentrun` (aarch64, nested KVM), Firecracker v1.18.0-dev.

## Steps to reproduce

1. On the Lima VM, run `named.rounds-differential.restored` on real Firecracker (two nodes).
2. A published snapshot restores on the node that did not take it (issue 0031); its writer runs; an
   evacuation of that node moves it back.

## Expected behavior

The target restores the guest and it runs.

## Actual behavior

Source (`arq292ZH`):

```
13:28:11.665 agentrun_node::engine::fence: the admission fence closes reason="drain"
13:28:13.434 WARN agentrun_node::entry::pause: before_checkpoint had no answer … this guest does not run `run_hook` yet
13:28:13.461 INFO agentrun_node::entry::pause: the guest did not shed memory before its capture … does not run `reclaim_guest` yet
13:28:13.498 WARN agentrun_vmm_firecracker::capture: the given-back ranges were not read backend_id=fc-b52fdd592b84bce5-2 error=the VMM maps nothing of a memory file that holds data
```

Target (`arEmTL6L`), remote process:

```
13:28:17.125 agentrun_remote::service: a closure was imported from a peer attempt=01a2466421d9… artifact=art1-rk3qrv72-… objects=3 bytes=20222
13:28:17.141 agentrun_remote::service: a closure was imported from a peer attempt=01a2466421f0… artifact=art1-rk3qrv72-… objects=3 bytes=20222
13:28:33.057 WARN agentrun_remote::backing::table: a backing's tasks did not end in 10 s; abandoned key=rootfs backing ar1-rk3qrv72-…-1
```

The target's control log holds nothing from the import to its stop at 13:28:56; no VMM log of a
restore. The scenario's `until_state running` ended at 40 s: `last restoring`.

## Analysis

Not investigated. Observed: two imports of the same closure (two attempts); the source's capture
could not read the guest's given-back ranges because the guest's memory is a mapped device, not a
file the VMM maps; the root backing abandoned at the stop is the source's (`-1`, the restored
run's execution).

## Proposed next steps

1. Rerun with the node's `agentrun_node` log at `debug` and read where the target's restore waits.
2. Compare with issue 0023 (a paused handoff's target over a memory device).

## Acceptance criteria

- [ ] `named.rounds-differential.restored` moves the restored guest and passes on the Lima VM.

## References

- `crates/runtime/node/src/entry/` (handoff, pause), `crates/vmm/firecracker/src/capture.rs`
- Issues 0023, 0028, 0031
