---
id: 31
title: "A published snapshot restored on another node faults one second after resume: the keeper closed its backings"
type: bug
labels: [type/bug, area/remote, area/vmm, area/node, platform/aarch64, priority/p1]
status: closed
opened: 2026-12-05
milestone: M3
closed: 2026-12-05
resolution: fixed in 61ca2f5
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

The first hypotheses (a fetch of the chain failing, the read provider's one-second cool-down) were
wrong. The remote process logged no failed read once it logged them (`6aaa606`), and the memory
device was the guest's size (512 MiB). A kernel trace of block requests (`block_rq_issue`,
`block_rq_complete`, `block_rq_error` on the ublk major) showed the guest's root device answering
every request until, at once, a 256 KiB readahead and every later 4 KiB read failed `EIO` with no
`block_rq_issue`: the kernel failed them before the ublk server saw them, as ublk does for a device
being stopped (`force_abort`).

```
firecracker-mmi-8838 922.786481: block_rq_issue: 259,0 RA 131072 () 177408 + 256 [firecracker-mmi]
ublk-ring-4-8250     922.786533: block_rq_complete: 259,0 RA () 177408 + 256 [0]
kworker/0:1H-503     922.791532: block_rq_complete: 259,0 RA () 177664 + 512 [-5]
firecracker-mmi-8838 922.791598: block_rq_complete: 259,0 R () 177664 + 8 [-5]
```

The control process's keeper (`crates/runtime/daemon/src/keepers.rs`, `BackingKeepers::pass`, every
`KEEPER_EVERY` of 1 s) closed every backing whose sandbox was not `running` at the backing's
generation. A restore over the remote process's devices resumes its VM before its row runs (the
`after_restore` hook and the hello come after), so the first pass after the resume closed the
run's memory and root backings under the running VM. The node's own close at the VMM's exit was
then refused as `already opening or closing`. The same-node restore escaped because it mapped the
local memory file and ran before a pass met it; an R3 handoff's target is timed the same way and
was lucky.

## Resolution

Fixed in `61ca2f5`: a backing is held where the node's run opened it and has not given it back
(`ServedRuns::holds`, through `StartAssembly::holds_backings` and `Engine::holds_backings`), or
where its row runs at that generation (a run a restart adopted). The reading is recorded in
`docs/decisions/open-questions-node.md` ("The backings an execution of the node holds").

- Tests: `crates/runtime/daemon/tests/keepers.rs`
  `a_restore_s_backings_are_held_before_its_row_runs` (a held run's backing is kept, an older
  run's is closed, and both are closed once given back); `served.test.rs` checks `holds` over a
  run's life. `agentrun-node` 596 and `agentrun-daemon` 142 unit tests and their integration
  tests pass; clippy is clean.
- Real Firecracker (Lima VM): in `named.rounds-differential.restored` the source booted on one
  node and the published snapshot restored on the other; its `after_restore` answered and its
  writer ran its steps, and the scenario went on to its evacuation. That evacuation fails for
  another reason (issue 0033).

## Proposed next steps

None: fixed.

## Acceptance criteria

- [x] A published snapshot restored on a node that did not take it runs on real Firecracker.
- [x] `named.rounds-differential.restored` passes its restore step on the Lima VM.

## References

- `crates/runtime/remote/` (memory backings, peer reads), `crates/runtime/remote-reads/`
- `docs/node/memory/` (served memory), `docs/runtime/` remote process pages
- `crates/runtime/daemon/src/keepers.rs`, `crates/runtime/node/src/subsystems/served.rs`
- Issues 0028 (the scenario), 0030 (rounds proof), 0033 (the evacuation after it)
