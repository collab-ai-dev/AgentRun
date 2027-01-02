# Fault injection

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | Where faults are injected in tests and drills, how, and what each injection proves |
| Owner area | engineering |
| Depends on | [implementation/test-strategy.md](test-strategy.md), [lifecycle/failure-matrix.md](../lifecycle/failure-matrix.md) |

**No fault hook is compiled into a release build.** Injection uses external means: debugger breakpoints against a debug build of the same source, process signals, network namespaces and
`tc`, filesystem fault devices, and test doubles at crate boundaries.

| Point | Means | Proves |
|---|---|---|
| Each commit point of each node operation | Breakpoint and kill of the control process | Recovery finishes or unwinds every operation; no guest is lost by a restart |
| Remote process at a device's start, a fill, a publication step | Kill | Guests stall and resume; steps resume from their rows |
| Network process and egress workers | Kill; `SIGUSR2` while an owner-ingress stream carries bytes both ways (an exec's output or a port's TCP stream) | Gates hold; flows of other groups continue; the stream finishes on the predecessor or ends at `node.stop_drain_secs`; new connections land on the successor after it took the control state; a failed candidate leaves the predecessor serving |
| A VMM at capture, cut, restore | Kill, stop | The capture failure table ([lifecycle/snapshot-fork.md](../lifecycle/snapshot-fork.md#capture-failure)) |
| The store (node and control) | Errors, busy, a full disk | Typed failures; retries bounded; no partial transaction visible |
| Durable origin | Latency, errors, stalled bodies, 503s | Hedging, stalls, retries; a restore fails over or answers unavailable |
| Origin link | A delay emulator on the store's egress with its queue sized for the delay, loss on the responses | Retries and hedges hold; a guest whose reads wait 30 ms each still becomes usable; no guest stops answering for good |
| Peers | Refusals, busy, partitions | Reads fall back to the origin; no read waits for discovery |
| Network between replicas and nodes | Partitions, delays | A silent node holds nothing; nothing ends a sandbox on silence alone |
| Disk | Full, I/O errors, a corrupted chunk | The disk guard, CRC checks and refetch; refusals of what cannot be fetched again |
| Guest | A hung agent, a refused seed, a busy mount | Readiness is inconclusive; captures fail with the guest running |
| Time | Clock jumps on a node | Monotonic deadlines; no lease or offer lives longer |

Each injection records the cut it applied, and the run verifies the existing VM, execution identity and file contents after each restart, then a fresh create, exec and kill.

## Kill points

A **kill point** is one place where a test ends a process: a step boundary of an operation, named `KP-<group><n>` in the table below. Each
names the process it kills, the commit point it straddles, the state the design requires after the restart, and how the test drives it. A
test drives a kill point by one of these means, never by a hook compiled into a release build:

| Means | How |
|---|---|
| Breakpoint | A debugger stops the process at the named boundary (a VMM driver operation of [vmm/README.md](../vmm/README.md#operations), a channel request of [contracts/node-channels.md](../contracts/node-channels.md), a node-control verb or node-to-cell call, or the commit of a named writer use of [node/store.md](../node/store.md#write-path)), then sends `SIGKILL` |
| Signal | `SIGKILL` at a time; `SIGSTOP` for a stall past a lease, a deadline or a request timeout, then `SIGCONT` |
| Network | A network namespace with `tc` (`netem` loss, delay) between two processes |
| Fault device | `dm-error`, `dm-flakey` or `dm-delay` under a delta root, the node store or a data directory |
| Test double | A double of the far side at a crate boundary: an origin that answers `503`, a store that refuses a write |

**The breakpoint harness.** Evidence (sandbox-lab): a debugger's breakpoints cut 9 steps of a launch and 6 of a recovery there, with
Windows guests; the stopped launcher below comes from it. The table of points is AgentRun's own, and none of its points ran with
such a guest under a drill. The harness is built before milestone M2 needs it:

1. Each named boundary is one function of its own in a `kp` module of the crate, `kp_<group><n>(operation: &OperationId)`,
marked `#[inline(never)]`, whose body does nothing with its argument but keep it observable (`std::hint::black_box`), called
once at the boundary. It exists in every build and costs one call; it has no behavior, so no hook is compiled into a
release.

2. The harness attaches `gdb --batch` to the process's pid with a breakpoint on the function's Rust path
(`<crate>::kp::kp_<group><n>`); at the stop it sends `SIGKILL` to the inferior. A boundary the process reaches while it starts
(the restart's adoption, AD1) needs the debugger in place before the process runs: the harness starts it through a shell that
stops itself and then replaces itself with the process (`bash -c 'kill -STOP "$$"; exec "$@"'`), attaches with the breakpoint
pending, and continues it with `SIGCONT`; the breakpoint resolves at the `exec`. A stall is never a debugger's hold: it is the
Signal means, `SIGSTOP` of the whole process and `SIGCONT` within the bound of whatever waits on it (an adoption waits on a
VMM's API socket for one control request, 2 s on Firecracker and 10 s on Cloud Hypervisor, before it refuses the VMM). To stall a
process at a boundary, the debugger sends the `SIGSTOP` at the breakpoint and lets go of the process: another process acts meanwhile,
and the `SIGCONT` lets the first one go on from there.

3. A boundary that several operations reach at once is conditioned on the operation ID the test started, read from the
function's argument.

4. A test that names a symbol the binary lacks fails: the table and the code cannot drift apart. The program that ships carries no
symbols. The harness takes them from the file kept beside it, where both have one build ID ([build.md](build.md#build-profiles)); with
neither, the scenario is reported as `needs-symbols`.

After each kill the run verifies the existing VM, the execution and the file contents, then a fresh create, exec and kill.

Processes: `CP` control process, `EW` egress worker, `RP` remote process, `NP` network process, `VMM`, `GA` guest agent, `API` API server replica, `AW` admin worker, `COL` collector.

| KP | Process | Operation, step | Straddles | State the design requires after the kill | Drive |
|---|---|---|---|---|---|
| CR1 | CP | Create, before step 10 | `creating` row | Nothing written; the scheduler places again or the attempt stays unknown (`create.md#node-side-create-by-boot`, rule 2) | BP before the admitting transaction |
| CR2 | CP | Create, steps 10 to 13 | driver `create` | Row ended, recorded cancelled; a redelivery is refused; `QueryOperation` answers `failed` (`failure-matrix.md#failures-by-node-state`, `create.md#dedup-across-a-restart`) | BP after the `creating` commit |
| CR3 | CP | Create, steps 13 to 20 | `running` commit | As CR2, and the VM is killed. Where its death is not proven the row and its resources stay (`restart-and-adoption.md#inventory`); a VMM that does not end leaves the row `quarantined` with its backend ID, holding its resources until a kill proves the VMM gone (`restart-and-adoption.md#inventory`) | BP after driver `create` returns |
| CR4 | CP | Create, after step 20 | — | `running`, adopted where the claim verifies, watched | BP after the `running` commit |
| CR5 | CP | Create or restore, the VMM process taken (from the pool or spawned) | the manifest file | As CR2. A VMM with no manifest that no row names is ended by the next start, with its run directory (`restart-and-adoption.md#adoption-evidence`) | BP after the start took its process |
| AP1 | API | Create, `TryCreate` sent | node's answer | Attempt unknown; charge held for budget plus `clock_skew_allowance_ms`; a ready orphan lives until its TTL (`create.md#charge`). a ready attempt the dead replica dispatched lives until its TTL, listed and safe to delete (the stated limit of `create.md#charge`) | `SIGKILL` the replica at BP after send |
| T1 | CP | Take, steps 2 to 7 | take commit | Stock stays; an admission a crash left on stock is closed; stock with an unfinished configuration intent is destroyed (`warm-stock.md#restart`) | BP before the step 7 write |
| T2 | CP | Take, after step 7 | — | `running`; a replay answers the sandbox it took | BP after the commit |
| P1 | CP | Pause, steps 7 to 9 | `pausing` commit | Row `running` with the pause journaled: recovery runs the pause again under the same operation where it adopts the VMM (the hook answers once for each operation); with no VMM the row is quarantined and the operation ends `indeterminate` (`pause-resume.md#transition-table`) | BP after the shard commit of use "accepted" |
| P2 | CP | Pause, steps 9 to 11 | driver `checkpoint` | Gated until its launch is held again; a guest the capture left stopped gets its disks and pages back and runs, then is captured again (`failure-matrix.md#failures-by-node-state`) | BP at `checkpoint` entry |
| P3 | CP | Pause, after step 11 | seal | Manifest exists and decodes: the hold is made, the VMM ended, the seal finished; a VMM that is gone keeps its chain directory until the hold has its files. Else an adopted VMM runs again and the pause runs again under `recovery`; no VMM: quarantined, operation `indeterminate` (`pause-resume.md#transition-table`) | BP at `checkpoint` return |
| P4 | CP | Pause, step 14 between the two commits | shard commit | Node database record that no row stands on is dropped by the reconcile; the row's seal is finished as P3 (`node/store.md#write-path` rules 5, 6) | BP after the node database commit |
| P5 | CP | Pause, after step 14 | — | `paused`; a replay answers `200` with the record | BP after the commit of use "seal" |
| P6 | VMM | Pause, step 11 | VMM answer | The capture failure table by disposition; `gone`: `quarantined`, `operation_outcome_ambiguous` (`snapshot-fork.md#capture-failure`) | `SIGKILL` the VMM at BP in `checkpoint` after the request |
| P7 | GA | Pause, step 8a hook | — | Bounded by the smaller of `hook_timeout_ms` and the hook's own; an abort is `not_applied`, the guest runs on | `SIGSTOP` the agent; or a hook that exits non-zero |
| P8 | RP | Pause or snapshot of a device-served guest, `FlushMemory` | read record | Sealed without a read record: the record of first reads costs only the hint (`snapshot-fork.md#capture-failure`) | `SIGKILL` the RP at `FlushMemory` |
| S0 | CP | Snapshot, step 2 hook | the hook's answer | The snapshot is journaled: recovery runs it again under the same operation, and the hook answers once for it (`snapshot-fork.md#snapshot-and-fork-source`) | `SIGKILL` the CP while the hook runs |
| S1 | CP | Snapshot, steps 3 to 4 | driver `snapshot` | Gated until its launch is held again, then captured again (`snapshot-fork.md#transition-table`) | BP at `snapshot` entry |
| S2 | CP | Snapshot, after `snapshot` returns | seal commit | The writer holds the pages; recovery runs the fork source again under the same operation (`capture.md#what-a-failed-capture-leaves`) | BP at `snapshot` return |
| S3 | VMM | Snapshot, step 4 | VMM answer | `still_running`, online, retryable: `indeterminate`, reconciled in its budget; other: `not_applied` | `SIGSTOP` the VMM past the 2 s control request |
| S4 | CP | Fork source, step 6 encode | selected result | As E1 to E4 | BP in the encode |
| C1 | CP | Cut, child made, update not sent | which writer the VMM serves | The move is settled at adoption and before the next cut or capture: symlink pointed back; child and sealed name removed (`chains.md#recovery`) | BP before the drive update |
| C2 | CP | Cut, update sent, answer lost | which writer the VMM serves | The move is settled: finished where the VMM serves the child over a sealed parent, taken back where it serves the old writer, and left whole with a refusal where nobody can say | BP after the update is sent |
| C3 | VMM | Cut, settle | — | VMM exit ends the run; the writer's map rebuilds at reopen | `SIGKILL` the VMM in the settle |
| C4 | disk | Cut, drain past 150 ms | — | Update refused; drive keeps its writer; counted; disk left to the next capture (`chains.md#bounded-drain`) | `dm-delay` 200 ms |
| C5 | CP | Cut sealed, before the hold link | hold link | Capture retried; the sealed writer linked into a new hold | BP before the hold link |
| L1 | VMM | Seal of a paused disk, before the sealed byte | sealed byte | The node seals again what the writer holds; map pages are idempotent | `SIGKILL` the VMM at BP on the header write |
| L2 | CP | Seal, after the sealed byte, before the hold links | hold | Capture retried into a new hold | BP before the link |
| L3 | disk | Seal write fails | — | Engine fatal; both writers stay unsealed; capture `not_applied` where the guest runs (`capture.md#what-a-failed-capture-leaves`) | `dm-error` on the map write |
| L4 | VMM | Rotation of a multi-queue drive, gate half joined | gate | No partial switch exists: the writer is unsealed or sealed; the node settles the move by what the VMM serves, and with no VMM left removes nothing; the run ends `vmm_exited`; a hold or pin that took the sealed writer reads it whole (`chains.md#recovery`) | BP in a worker at the gate join, then `SIGKILL` the VMM |
| F1 | CP | Fold in `merging/` | rename | The driver's start sweeps `merging/`; the hold is unchanged | BP before the rename |
| F2 | CP | Fold renamed into the hold, the hold's index not written | hold index | The hold of the unpublished checkpoint is removed at the driver's start, or by the sweep after `orphan_age_guard_secs`; the capture runs again and publishes a hold with its index; no attach meets the partial hold (`chains.md#recovery`) | BP after the rename |
| F3 | disk | Fold meets `ENOSPC` | — | The capture fails with its guest running; `merging/` holds no file; the hold is gone; a capture after room returns succeeds and folds (`chains.md#fold`) | `dm-flakey` full |
| R1 | CP | Rebase, names moved, no switch | switch | The engine reads the files it holds open; the next switch stands on the folds | BP after the names move |
| R2 | CP | Rebase, names moved, VM index not written | index rename | The next cut or capture rebuilds the VM's index before the switch; the switch stands on the folds; the guest self-check passes (`chains.md#recovery`) | BP before the index rename |
| DV1 | CP | Take of a disk version, its row open, the disks not cut | cut | The row goes: no version, and the key takes one anew. A guest whose two disks are cut in one stop is resumed (`versions.md`) | BP before the cut |
| DV2 | CP | Take, the disks cut, no record | record | As DV1. The cut file stays the guest's own, and the next version is cut over it | BP after the driver's `cut_disks` returns |
| DV3 | CP | Take, the version recorded, its row open | journal row | The version is there, and the row is closed with it: the key answers that version | BP after the record |
| CF1 | CP | Compaction, a fold written, not placed | rename | The start empties `merging/`; every version reads on over the old files; the next event of the store folds again | BP before the placement |
| CF2 | CP | Compaction, the fold in the store, not under the running VM | names of the VM's directory | Every version reads on; the VM goes on over its own files, and stands on the store's after the first cut of the new process | BP after the rename |
| DU1 | CP | Upload, the store of the cell has the version, the chain of the upload written, the version not | the version's record | The version waits; the cell is asked, nothing is sent again, and it is written as durable | BP between the two writes |
| M1 | CP | Memory layer written, before its seal | seal | The writer stays the VM's; the next capture writes into it again | BP before seal step 4 |
| M2 | CP | Memory layer seal, writer lock held | lock | Asks 1 s, then refuses the writer as held | The test holds the writer's `flock` |
| RD1 | VMM | Round, harvest past 2 s | answer | Rounds end as failed; the stop's capture settles first; the VMM answers within 120 s; the late set joins the journal and goes back with the others; the guest self-check finds every page it wrote across the rounds. A VMM still stopped at 120 s: the capture is refused, the guest runs on (`capture.md#rounds`) | `SIGSTOP` the VMM 3 s in `PUT /dirty-pages/harvest` |
| RD2 | CP | Round, set in `round-set/`, before the rename | journal | An adoption keeps a whole set left in `round-set/` | BP before the rename |
| E1 | CP | Encode, objects written, before select | select | Row `pending`; a retry encodes B, selects B; only B is installed (`encode.md#the-selected-result`) | BP before the select transaction |
| E2 | CP | Encode, after select | artifact install | Row `selected` with A; the next caller installs A and never encodes | BP after select |
| E3 | CP | Encode, artifact installed | sandbox install | Steps 4 and 5 run from the row | BP after step 3 |
| E4 | CP | Encode, sandbox installed | finish | Step 5 runs from the row | BP after step 4 |
| E5 | CP | Encode, sandbox killed meanwhile | — | Step 2 finds no row and writes nothing; its objects go by the orphan sweep after `orphan_age_guard_secs` | A kill of the sandbox at BP after step 1 |
| B1 | RP | Publication `encode` step in flight | outcome record | The restart loses the step; the job issues it again (`remote-process.md#publication-steps`) | `SIGKILL` the RP in `Publish` |
| B2 | RP | Publication `send`, multipart open | parts | The job sends again and resumes the parts its row kept by upload ID | `SIGKILL` in a part upload |
| B3 | RP | Outcome recorded, answer not sent | answer | The next request answers the recorded outcome | BP after the state directory write |
| B4 | CP | Publication between steps | job row | The row survives; the schedule turns it again | `SIGKILL` |
| B5 | API | `ready` committed, answer lost | store transaction | The node asks again; the store answers by the artifact | `tc` loss on the answer |
| B6 | origin | Objects stored, root put fails | root | Root last: no reader finds a root; the step retries | Test double origin: `503` on `roots/` keys |
| A1 | CP | Archive `committing`, answer lost | store transaction | Sent again, 2 s doubling to 300 s; `committed` by artifact (`archive.md#archive-stages-on-the-node`) | `tc` loss, then `SIGKILL` |
| A2 | CP | Decoded `committed`, before the local commit | local commit | Restart finds `archiving`, sends again, commits `ended` with a kept copy (`archive.md#transition-table`) | BP after the decode |
| A3 | API | Commit applied, replica dies | answer | As A1 | `SIGKILL` the replica after the store answers |
| A4 | store | Unavailable at commit | — | The sandbox stays paused; the call backs off | Stop PostgreSQL |
| A5 | CP | Local resume of `archiving`, abandon sent | abandon answer | A lost abandon answer is asked again | BP after the abandon send |
| AR1 | API | Archived resume, anchor written, restore not sent | anchor | The next resume or the settler settles the pending anchor; the settler skips an attempt younger than 10 s (`workers.md#pending-resume-settler`) | `SIGKILL` the replica after `Resume` |
| AR2 | CP (target) | Restore journaled, no `restoring` row | row | Ended with no effect where no VM is adopted; never restarted | BP after the journal |
| AR3 | CP (target) | VM may exist, before `running` | `running` commit | The journal settles; a VM it cannot end is quarantined, the attempt in doubt | BP after driver `restore` |
| AR4 | net | Target partitioned during settle | — | Unreachable: pass over by exact compare-and-set; `unknown` older than 2000 ms: fence (`archive.md#settling-a-pending-restore`) | `tc` loss to the target |
| H1 | CP (target) | Inbound hold held | hold | The hold is lost; the migration asks again (`restart-and-adoption.md#what-the-restart-rebuilds`) | `SIGKILL` |
| H2 | CP (source) | Rounds running | rounds | That delivery ends; recovery runs the handoff's pause again, alone, from the journal; a rounds record that disagrees with the VMM refuses the capture and the guest runs on (`migration.md#4-rounds-while-the-guest-runs`, item 8) | BP in `take_round` |
| H3 | CP (source) | VM held, commit not sent | commit | The held VM is ended; the handoff goes on or rolls back by a restore (`migration.md#rollback-on-the-source`) | BP after `checkpoint_held` |
| H3b | CP (source) | The held guest runs again, its row not yet without the mark | row `runs_again` | The VM is adopted and the guest runs on; the checkpoint is never restored; no VMM: quarantined (`migration.md#rollback-on-the-source`) | BP after `resume_held` |
| H4 | CP (source) | Commit sent, answer lost | store transaction | Sent every second, guest stopped; the store answers by the attempt | `tc` loss on the answer |
| H5 | CP (target) | Hold refused | `refused` | The source never runs on `refused` alone; abandon every second; `abandoned`: run the held VM; `committed`: end it, keep the copy | Target test double refuses `:hold` |
| H6 | store | Down at commit | — | Source stays stopped to its deadline, then abandons with the guest stopped | Stop PostgreSQL |
| H7 | CP (target) | After commit, before `running` | target commit | Reverted; the next candidate gets the same plan; the last is the source's own | `SIGKILL` the target |
| H8 | host (source) | After commit | — | The target holds the closure; recovery goes on; three failures together lose it (stated limit) | Power off the source node |
| H9 | CP (target) | A late `:restore` after a revert | fence | Refused at that tenancy or below | Replay the old request |
| RP1 | CP | Replica commit sent, answer lost | anchor | Sent again after a backoff; `superseded` or `deleted` stops the rounds | `tc` loss |
| RP2 | CP | Release asked while an earlier commit is still in flight | anchor | The release waits for every sent commit's decoded answer; a later copy of a settled commit is a replay answered `committed` with no write (`protection-and-host-loss.md#rounds-on-the-owner-node`, `anchors.md#transitions`) | `tc` delay 60 s on the commit |
| RS1 | VMM | Local resume, step 7 | `running` commit | Where the node proves no VM of the resume runs, the row returns to `paused` on its checkpoint; an unproven VM quarantines it; the checkpoint is never deleted (`pause-resume.md#local-resume`) | `SIGKILL` the VMM at BP in `restore` |
| RS2 | CP | Local resume, after step 6 | `running` commit | `resuming` found; the VM adopted where its lease verifies; with no VM restore again at the next generation | BP after the `resuming` commit |
| RS3 | RP | Restore of remote memory, device start | backing | Guests with remote memory stall; starts that need a backing are refused retryably; the device is taken back (`ublk-devices.md#recovery-by-a-new-remote-process`) | `SIGKILL` the RP at `START_DEV` |
| RS4 | RP | Shared device fails with members | device state | `ended` before its last record write; keepers end each member; no new start joins (`ublk-devices.md#failure-of-a-shared-device`) | The test stops the device as another program of the host would: the driver ends its queues |
| K1 | CP | Kill, after `killing` | `ended` commit | The kill is finished | BP after the `killing` commit |
| K2 | store | `killing` write refused | — | The VM is stopped anyway; recorded under `unrecorded-kills/`; the sweep records it | Read-only remount of the shard filesystem |
| K3 | API | Node killed, tombstone not written, tenancy above 0 | tombstone | The client's retry replays the kill; the tombstone is written by its operation | `SIGKILL` the replica |
| K4 | VMM | Kill cannot stop the VM | — | `running` for a healthy run, else `quarantined` | `dm-delay` holds the VMM in I/O past the 2 s exit bound |
| AD1 | CP | Restart, inventory step 4, a discovered VMM before the driver adopts it | adoption | The next restart takes inventory again from the same evidence: the VMM is adopted where its claim verifies, the row stays `running` with its execution, and the guest serves (`restart-and-adoption.md#inventory`) | BP at the adoption's entry, in a control process started stopped |
| N1 | EW (the execution's egress worker) | Create step 11, admission queued for the worker | `Admitted` | The create goes on to `running`; the restarted worker receives the state and the `Admit` again; the guest's egress works once it does; nothing unwinds (`create.md#node-side-create-by-boot`) | `SIGKILL` the worker at `Admit` |
| N2 | NP | Serving | — | Its connections end; ingress and user-space egress refuse retryably until the node is stated again; kernel policy holds | `SIGKILL` |
| N3 | egress worker | Mid-flow | — | That group's flows end; other groups continue | `SIGKILL` one group |
| SL1 | CP | Slot build, the TAP made, its elements not | the hub's transaction | The TAP is no slot's: the next start destroys it, and its generation is free again (`network/topology.md`) | Test double: the hub's kernel takes no change any more |
| SL2 | CP | Slot recycle or destroy, between the hub's transaction and the TAP | the TAP's removal | As SL1. The start's seal leaves no element of the slot | As SL1 |
| SL3 | CP | A slot given out, the run's row not written | `creating` row | The slot is no run's: as SL1 | As SL1 |
| SL4 | CP | An admission's gates, between the host's and the hub's, to open or to close them | hub's transaction | The seals leave the gates of the runs the store has running, and no other | As SL1 |
| SL5 | CP | A start over slots that stand, between the takeover, the hub's seal, the host gates' seal and the purge | each seal | The next start takes over the same runs, each with the TAP and the generation its row names | As SL1 |
| SL6 | CP | A stop, the slot record staged, not renamed | rename | No record: the slots of running runs are taken over from the store, the stock is built anew | As SL1 |
| W1 | AW | Tenure lost mid-round | fence | The next write is refused by its fence; the new holder starts its own round | `SIGSTOP` past `lease_ttl_secs` |
| W2 | AW | Fork pass, children in flight | child records | The next lease holder resumes from the recorded children | `SIGKILL` |
| W3 | AW | Reap, probe taken, tombstone not written | store transaction | The store checks tenure, probe age at most 5 s, the admitted instance and `last_contact_at` | `SIGSTOP` 6 s before the transaction |
| CL1 | COL | Condemnation recorded, delivery in flight | decide | The next holder finishes the unfinished condemnation | `SIGKILL` |
| CL2 | COL | Lease below a third of its TTL | batch | No batch is sent | `SIGSTOP` |
| CL3 | COL | A delete in flight lands after republication | — | It deletes nothing that a record names (V19) | `tc` delay on the origin link |
| G1 | GA | Create step 16 | readiness | Bounded by the attempt; once the budget runs out the attempt ends `budget_exhausted` (a host fault, answered `capacity_unavailable`); a guest that fails with budget left is `guest_not_ready` and never retried; the exit of its VMM ends the wait at once | `SIGSTOP` the agent; `SIGKILL` the VMM |
| G2 | GA | Silent while running | — | Unresponsive after 3 missed probes; nothing ends the sandbox | `SIGSTOP` the agent 200 s |
| V1 | VMM | Driver `create` or `restore` | VMM answer | `not_applied`: unwind; `gone`: unwind, ambiguous; other: quarantine naming the backend ID | `SIGKILL` the VMM at BP in the call |

### What drives them

Each point of the table stands once below. A point **crashed in the engine's tests** ends the operation at that boundary in a unit test of the node
over a fake VMM driver, and the test restarts the engine on the same store; no debugger and no real process is involved. A **scenario** is one of
`agentrun-bench`'s acceptance suite: with the breakpoint harness on a KVM host, or with the simulated backend, which breaks at the driver's call.
Of the control plane only admin workers are stopped and killed as processes, and at no chosen call: the acceptance suite runs the replicas and the admin workers inside its own process and no collector, and
an aborted task runs its destructors, which a killed process does not. What their tests drop is the work at the boundary, over a store that keeps what
was written.

| Points | Driven by |
|---|---|
| CR1, CR5, P4, T1, T2 | Crashed in the engine's tests (test `every_named_kill_point_of_the_slice_is_reached`) |
| CR2, CR3, CR4, P1, P2, P3, P5, S1, S2, RS2, K1 | Crashed in the engine's tests, as above, and the scenarios `r1.restart.*` that carry the point's name |
| CR3 at a create and RS2 at a resume, and the commit after each, with a guest whose agent is a service of its own system | Crashed in the engine's tests before the guest is bound to its run, after it, and with a guest that runs and was never bound (tests `a_create_killed_around_its_guest_s_binding_is_ended_by_the_next_process`, `a_resume_killed_around_its_guest_s_binding_is_finished_by_the_next_process`); the guest of the tests is a double, and no such guest ran under a drill |
| AD1 | Crashed in the engine's tests (test `a_restart_killed_at_the_adoption_of_a_vmm_leaves_it_to_the_next_restart`), and the scenario `r1.restart.ad1-killed-at-adoption` |
| E1, E2, E3, E4 | Crashed in the engine's tests (tests `e1_a_crash_before_select_leaves_the_row_pending_and_the_retry_installs_its_own`, `e2_a_crash_after_select_installs_the_selected_result_and_never_encodes_again`, `e3_and_e4_resume_from_the_row`), and the scenario `r2.encode-crash` |
| A1, A2 | Crashed in the engine's tests at every point of an archived pause (test `a_crash_at_every_point_of_an_archived_pause_and_its_archive`) |
| H2 | Crashed in the engine's tests (test `a_crash_in_a_round_ends_the_delivery_and_recovery_runs_the_guest_on`) |
| H3b | The engine's tests `a_node_that_dies_once_a_held_guest_runs_keeps_the_guest_and_not_the_checkpoint` and `a_held_guest_that_ran_and_died_with_its_node_is_quarantined` |
| H3, H4 | Crashed in the engine's tests at every point of a handoff (tests `a_crash_at_every_point_of_a_committed_handoff`, `a_crash_at_every_point_of_an_abandoned_handoff`), and the scenario `r3.migration.interrupted-source` |
| RP1 | Crashed in the engine's tests (test `a_crash_at_every_point_of_a_round_commits_it_once_or_not_at_all`) |
| C1, C2, F1 | A model of the disk chain that ends the node before and after the update and during a fold (test `the_visible_disk_equals_the_model_on_several_queues`) |
| DV1, DV2, DV3 | Crashed in the engine's tests at every point of a take of both disks (test `a_crash_at_every_point_of_a_take_leaves_the_version_or_nothing_of_it`), and the loop of kills under takes in the scenario `further.20-disk-versions`, at no chosen point |
| CF1, CF2 | Crashed in the tests of the version store (test `a_crash_beside_the_placement_of_a_fold_loses_no_version_and_leaves_no_file`) |
| DU1 | Crashed in the tests of the uploads (test `a_crash_between_the_last_two_writes_ends_durable_after_the_next_start`) |
| L1 | A scenario of partial writes that ends the VMM at the header write, on a KVM host |
| P8 | A scenario of the record of first reads, whose double fails `FlushMemory` |
| K3 | Crashed in the API server's tests: each call of a kill is once the last that its replica makes, and another replica repeats the kill (test `whatever_call_goes_wrong_a_repeat_ends_the_sandbox`), and scenario `r2.killed-replica.kill` over a real store |
| SL1, SL2, SL3, SL4, SL5, SL6 | Crashed in the control process's tests after each change that its network's work makes, one after the other, over a hub kernel that is a double: a first process, a second one over what the first left, and one over the record of a stop (tests `a_process_killed_at_any_step_leaves_what_the_next_one_puts_in_order`, `a_process_killed_over_what_a_killed_one_left_leaves_no_less`, `a_process_killed_over_the_record_of_a_stop_loses_no_run`). A few of the same kills meet a real hub, its TAPs and its tables, in a network namespace of the test's own (`on_a_hub_of_its_own_a_killed_process_leaves_what_the_next_one_puts_in_order`, `on_a_hub_of_its_own_a_start_that_is_killed_loses_no_run`, as root); some half-built hubs also stand in the tests over the real kernel, which wrote them by hand |
| W1 | The holder among real admin workers over the real store is stopped until its lease is over, and goes on (test `a_holder_that_hangs_or_dies_loses_the_tenure_with_its_lease`). A write it still sends is refused by its fence (test `an_old_holder_s_tombstone_is_refused_by_its_fence`) |
| W3 | A tombstone is stopped between the admin worker and the store until its evidence is older than 5 s, and ends nothing (test `a_tombstone_that_arrives_after_its_evidence_is_old_ends_nothing`); the store judges the evidence in its transaction (test `the_lost_node_reap_carries_its_evidence_into_the_tombstone_transaction`) |
| W2 | Crashed in the admin worker's tests: each call of a fork is once the last that its worker makes, and another replica goes on (test `a_worker_may_die_at_any_call_of_a_fork`). The passes of builds and publications are ended in the same way |
| AR1 | Crashed in the API server's tests: each call of a resume is once the last that its replica makes, and another replica repeats the resume (test `whatever_call_goes_wrong_a_repeat_has_the_sandbox_run`); the settler's tests start from an anchor whose restore was never sent (test `pending_resumes_settle_by_their_target_s_answer`), and scenarios `r2.killed-replica.resume` and `r2.killed-replica.resume-settled` over a real store |
| CL1, CL2, CL3 | Crashed in the collector's tests, or stopped at the read before a batch until its lease was over (tests `the_next_collector_finishes_a_condemnation_that_was_half_delivered`, `the_delayed_old_collector_deletes_nothing_it_should_not`, `a_republication_during_a_delete_keeps_its_new_copy`) |
| AP1 | The scenario `r2.killed-replica.create`: the replica is a process of its own, killed while a node makes the sandbox |
| RS3 | The scenario `further.35-held-at-a-device-start`: the remote process stands there while the control process is killed and started again, and goes on. Nothing kills it there |
| RS4 | The scenario `named.shared-device-failure`: another program of the host stops the memory device that several guests read through, while they read and write |
| A3 | The scenario `r2.killed-replica.archive`: as above, killed while the store's answer to the commit is held on its link |
| S0 | Crashed in the engine's tests with every other point of a snapshot (test `an_application_that_prepared_is_told_that_it_runs_on_wherever_the_process_died`) |
| P6, P7, S3, S4, C3, C4, C5, L2, L3, L4, F2, F3, R1, R2, M1, M2, RD1, RD2, E5, B1, B2, B3, B4, B5, B6, A4, A5 | Nothing stops at the point: it needs the VMM, the guest agent, the remote process or a fault device of a KVM host, and no scenario names it |
| AR2, AR3, AR4, H1, H5, H6, H7, H8, H9, RP2, RS1, K2, K4, N1, N2, N3, G1, G2, V1 | Nothing, as above |
