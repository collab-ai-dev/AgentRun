---
id: 31
title: "A published snapshot restored on another node faults one second after resume (KVM_RUN EFAULT on the memory device)"
type: bug
labels: [type/bug, area/remote, area/vmm, area/node, platform/aarch64, priority/p1]
status: open
opened: 2026-12-05
milestone: M3
---

## Summary

On real Firecracker, a sandbox created from a snapshot published through a two-node cell, and
placed on the node that did not take the snapshot, runs for one second and then its VMM exits:
`Failure during vcpu run: Bad address (os error 14)`. Its memory is mapped from the remote
process's memory device (`mem_backend` `File`, `restore.memory-device`). The same restore on the
node that took the snapshot runs.

## Environment

- Commit `f6d5f59` plus the rounds differential scenarios (`named.rounds-differential.restored`
  in `crates/tools/bench/tests/acceptance/rest.rs`).
- Lima VM `agentrun` (aarch64, nested KVM, kernel 7.0.0-44-generic), Firecracker v1.18.0-dev, the
  kit's guest kernel 6.18.48 and root; the acceptance harness's real backend
  (`AGENTRUN_ACCEPTANCE_BACKEND=firecracker`); ublk with user recovery, user copy and size update.

## Steps to reproduce

1. On the Lima VM, run `named.rounds-differential.restored` on real Firecracker (the harness's
   environment as for the R3 runs).
2. It creates a running sandbox on a two-node cell, publishes a snapshot of it
   (`POST /v1/sandboxes/{id}/snapshot`, waiting for the operation), ends the source, and creates
   `{"source": {"kind": "restore", "from": {"kind": "snapshot", "snapshot": <artifact>}, "template": "base"}}`.

## Expected behavior

The restored sandbox runs on whichever node the cell places it.

## Actual behavior

Two runs, both on the node that did not take the snapshot:

- First: the create answered `running`; the next exec failed (`the agent closed the stream`).
- Second: the create answered `422 sandbox_not_ready: the guest did not become ready`.

The VMM's log, both times one second after the load:

```
[fc-b138e3fddf1210a1-2:fc_api] The API server received a Put request on "/snapshot/load" with body
  "{\"snapshot_path\":\"restore.vmstate\",\"mem_backend\":{\"backend_type\":\"File\",\"backend_path\":\"restore.memory-device\"},...
10:56:08.021888922 [fc-b138e3fddf1210a1-2:fc_vcpu 0] Failure during vcpu run: Bad address (os error 14)
10:56:08.022009091 [fc-b138e3fddf1210a1-2:main] Vmm is stopping.
```

(load at 10:56:07.01; in the first run, load at 10:54:25.48, resume at 10:54:25.49, the fault at
10:54:26.49). Then the node closes the run's backings, which the remote process refuses
(`memory backing … is already opening or closing`), `a backing was lost; its run ends`, and the
remote process abandons the root backing's tasks after 10 s at its stop. The remote process logs
nothing else for the backing at `debug` (`agentrun_remote`, `agentrun_remote_reads`), and the
VM's kernel log holds no ublk or block I/O error.

With a one-node cell (the same steps; the restore lands on the node that took the snapshot) the
restored guest runs, takes the writer's steps, and the scenario goes on to its evacuation.

## Analysis

Hypotheses, not confirmed:

- `KVM_RUN` answers `EFAULT` when a guest page fault on a file mapping fails: a read of the memory
  device answered with an error, or a page past the device's end. The node that took the snapshot
  holds the chain's objects locally; the other node's remote process reads them from a peer or the
  origin, so a fetch that fails (or a device sized short of the guest's memory where the chain is
  not local) fits.
- The one second matches the read provider's first cool-down after a failed read
  (`FIRST_COOLDOWN` in `crates/runtime/remote-reads/src/provider.rs`); unconfirmed.

## Proposed next steps

1. Log a memory device read answered with an error in the remote process (offset, chain, cause).
2. Rerun on the Lima VM and read which object or range failed and why.
3. Fix, and keep `named.rounds-differential.restored` as the regression.

## Acceptance criteria

- [ ] A published snapshot restored on a node that did not take it runs on real Firecracker.
- [ ] `named.rounds-differential.restored` passes its restore step on the Lima VM.

## References

- `crates/runtime/remote/` (memory backings, peer reads), `crates/runtime/remote-reads/`
- `docs/node/memory/` (served memory), `docs/runtime/` remote process pages
- Issues 0028 (the scenario), 0030 (rounds proof)
