# Pause and local resume

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The state machines of a local pause, a node's own pause (expiry and idle), a local resume, a traffic resume, touch and idle pause; the pause plan; what a pause's answer promises |
| Owner area | lifecycle |
| Depends on | [lifecycle/README.md](README.md), [node/memory/capture.md](../node/memory/capture.md), [node/disks/chains.md](../node/disks/chains.md), [lifecycle/archive.md](archive.md) |

## Summary

A pause is answered by the node that owns the sandbox. A local pause seals a checkpoint on the
node and writes nothing to the control store. A local resume restores that checkpoint on the same
node under a new execution. Resume equals pause: the shape recorded in the checkpoint decides what
the resume runs. The TTL stops while the sandbox is paused and starts again at the resume.

## The pause plan

The API server turns a pause request into a plan from the request's `retention` and
`archive_after_secs` and the tenant's archive policy. One row holds for each request:

| `retention` | `archive_after_secs` | Tenant archive target | Tenant delay | Plan |
|---|---|---|---|---|
| `archived` | absent | `object_storage` | any | Archived pause ([archive.md](archive.md#archived-pause)) |
| `archived` | absent | `none` | any | `409 lifecycle_conflict` |
| `node_local` | absent | any | any | Local pause, no archive |
| absent | absent | `none` | any | Local pause, no archive |
| absent | absent | `object_storage` | 0 | Archived pause |
| absent | absent | `object_storage` | N > 0 | Local pause; the node archives it N seconds after the seal |
| absent | N | `object_storage` | any | Local pause; the node archives it N seconds after the seal |
| absent | N | `none` | any | `409 lifecycle_conflict` |
| `archived` | N | any | any | `400 unsupported_combination` |
| `node_local` | N | any | any | `400 unsupported_combination` |

An archived pause of a sandbox that is paused already archives its checkpoint. Where the node owes
the sandbox an archive of its own (it waits for its delay, or publishes), the pause takes that one
over: it starts now, and its commit ends the pause's operation. Once the node's own commit may have
been sent, the pause is refused `owner_unavailable` until that attempt is settled.

Every pause carries the tenant's archive target as it reads at the pause. A pause, a fork and a
publication may name `hook_timeout_ms` (100 to 600000) and `drop_page_cache` (default `false`).
With `drop_page_cache: true`, the guest drops its clean page cache before the capture
([node/memory/capture.md](../node/memory/capture.md#page-cache-policy)); a request that names none
keeps the cache, a migration's pause included.

## Local pause on the node

| Step | Action | On failure |
|---|---|---|
| 1 | Take the lock; answer a replayed operation from the journal | — |
| 2 | Refuse a filesystem-only pause that is a handoff (a handoff keeps memory) | `invalid_request` |
| 3 | Refuse an archived pause or an archive delay on a standalone node | `unsupported_combination` |
| 4 | Answer a sandbox already paused with its record; an archived pause of it starts its archive | — |
| 5 | Refuse while the node's disk is above its refusal watermark, and refuse a state other than `running` or frozen warm stock | `disk_full`, `409` |
| 6 | Check that its filesystems, disk chain and devices can be captured ([node/mounts.md](../node/mounts.md#eligibility)). Check that the disk is published over the registered chain its image realizes; a node that no longer holds the template holds it again from the saved row, fetching its manifests by digest within 5 s, and otherwise the pause is refused, retryable, with the guest still running (a running handoff reports `publication_failed`) | `409 not_capturable`; a disk base the node cannot hold again: refused, retryable, the guest still running |
| 7 | Journal the pause operation. A local pause continues in the request; an archived pause answers `202` here | — |
| 8 | A running handoff takes its rounds ([migration.md](migration.md#4-rounds-while-the-guest-runs)). Then hold the room for what the pause writes on each filesystem it writes to ([node/disks/roots.md](../node/disks/roots.md#the-pause-reservation)) | `disk_full`, `not_applied`: the guest runs on and was asked nothing; a handoff gives its rounds back |
| 8a | Run the guest's `before_checkpoint` hook where the row says it holds one, bounded by the smaller of `hook_timeout_ms` and the hook's own timeout. It is the last step before the stop: the application stands still from here | An abort fails the pause `not_applied`, as `invalid_request` for the caller: the application says no, and the same call again would ask it again. The guest runs on, and the node runs its `after_restore` hook with the reason `source_resumed`, so a guest that prepared for a checkpoint takes its state back; a handoff gives its rounds back |
| 9 | **Commit `pausing`**, operation phase `checkpointing` | — |
| 10 | Have the guest unmount what the capture drops, and stop its workload and write back the live mounts the capture keeps ([node/mounts.md](../node/mounts.md#pause-and-resume)); close native egress; detach filesystem mounts; ask the guest to shed memory (the drop of its clean page cache where asked). A filesystem-only pause freezes the guest's filesystems instead. | Restore egress and mounts; thaw; let the workload run; the guest runs on; `pausing` is rolled back to `running` |
| 11 | Call the driver's checkpoint: the VMM pauses the guest, writes the VM state and the memory layer and seals each disk's writer. **The VM stays paused.** A filesystem-only pause pauses the guest, seals its disks and writes the node's own manifest, and no memory. A running handoff keeps the VM paused past the answer ([migration.md](migration.md#running-migration)). | `capture failure` table, [snapshot-fork.md](snapshot-fork.md#capture-failure) |
| 12 | Seal under the lock: give the checkpoint directory its final name, retain the captured disk chain and the memory layer in the checkpoint's hold, and record both with the operation. **Only then end the VMM**, and with it the servers of its live mounts. A worker releases the launch after the VMM exits. The network is released behind the answer. | Before the VMM is ended, the checkpoint is taken back: its manifest is removed first, so that no restart takes it for a whole one beside disks the guest wrote after it; each disk moves to a new writer over its seal, the guest gets its pages back and runs on, and the operation ends `failed`. A guest that cannot be given back stays paused with all its files, and the row is `quarantined` |
| 13 | Release the lock. Build the checkpoint artifact (its recovery binding is written only by the archive commit, [artifacts/README.md](../artifacts/README.md#recovery-binding)): name it by the derived recovery artifact ID ([contracts/identity.md](../contracts/identity.md#artifact-id)) and describe its blobs without reading a file | — |
| 14 | Take the lock again. If the row is still `pausing` at the same run and generation, commit in two steps ([node/store.md](../node/store.md#write-path) rule 5): the node database records the artifact, the archive when one is owed and a pending memory encode; then the shard **commits** `paused` with no deadline and the operation. The shard commit decides the step | A retryable preparation error is tried again, up to `seal_attempts` (3) in all, 200 ms apart, retrying only a retryable failure; each attempt rewrites only what the one before wrote. A preparation that still fails leaves the row `pausing` with its checkpoint whole and recorded: a restart commits it. If the row moved on, it keeps what moved it, and the operation ends `failed` |

The commitment point is step 14. A local pause answers `200` with the paused record.

### What the answer promises

| Held at the answer | Where |
|---|---|
| VM state and memory | The checkpoint directory; a layered guest's memory layer under the checkpoint's hold ([node/memory/layers.md](../node/memory/layers.md)) |
| The disk | Sealed local deltas over an immutable base, held by the checkpoint's hold ([node/disks/chains.md](../node/disks/chains.md#holds)) |
| The sandbox, the artifact and the inputs of a pending memory encode | One transaction of the node store |

**The checkpoint directory** is `snapshots/<backend id>-<operation>/` of the VM's data directory on Firecracker (`snapshots/<operation>/` on Cloud
Hypervisor): it is built as `.<name>.tmp` and renamed into place, and holds the VM state (`vmstate.bin`), the memory file (`memory.bin`, or
`memory.diff` over a base), the disks' entries (`drive-<i>.img`) and `manifest.json` (mode 0400; Cloud Hypervisor's is `sandbox-manifest.json`).
**Sealed on disk** means the manifest exists and decodes; recovery tests exactly that.

| Not promised at the answer | What holds instead |
|---|---|
| The memory is encoded as a portable chain | The encode of a checkpoint whose memory is a Diff runs after the answer; a layered checkpoint has no encode until it is published. A resume, a restore from the artifact and a publication wait for a pending encode. A failed encode keeps the sandbox paused with its reason; a kill ends it. |
| The VMM has exited | The launch is released when it has. The CPU and memory the paused row gives up stay charged to the VMM until then. A resume waits up to 5 s (`resume_release_wait`) for the release, and the two releases end that wait differently: a **launch** still held after it lets the resume go on, planned against the capacity that is free (the VMM holds its capacity until it exits; a counter records each such timeout); a **network** release that failed or still runs after it refuses the resume as `network_unavailable`, retryable, while a worker retries the release with a doubling wait. A kill and an archive wait for the network release the same way. |
| The files are on stable storage | Nothing on a node syncs. A host reset loses a paused sandbox that no archive published. |
| Another node can restore it | Only after a publication, which an archive starts |

## A node's own pause

The run carries the tenant's archive delay from its create, its restore or its move, and the node
archives the sandbox that long after a pause of its own: a second after it where the tenant archives
at once, so that traffic which wakes the sandbox at that moment meets no commit. A tenant with no
archive target sends no delay, and the sandbox stays paused on its node.

A node pauses a sandbox itself in two cases:

| Cause | Trigger | Kind |
|---|---|---|
| Expiry | The TTL passes and the lifecycle policy says `on_expiry: pause` | The row's `expiry_pause_kind`: `memory` (default) or `filesystem_only` |
| Idle | No data-plane session was open for the sandbox's `idle_timeout_secs` | `memory` |

An own pause is a local pause under an operation derived from the cause, its anchor (the expiry deadline, or the time the
sandbox went quiet) and the attempt number ([contracts/identity.md](../contracts/identity.md#operations)). It carries the
row's archive target, and its archive delay where the guest profile admits an archive. Rules:

1. A failure that leaves the VM running is tried again after 10 s, doubling to 300 s, without end: the
host's faults never end a sandbox. A sandbox that was used after a failed idle pause (a session, a change of its row) is not
paused by the next attempt: its idle time starts again. After a restart the attempts go on behind those the journal
holds as failed. A failure that loses the VM quarantines the row. **An expiry's pause that the
sandbox's own mounts refuse does end it**, with `end_reason: expiry_pause_refused`, because it would run on past its
time without end: at once where the policy of its live mounts never allows the pause ([node/mounts.md](../node/mounts.md#captures)),
and at the first try 10 minutes after its deadline where a process still holds a mount that the pause leaves out.

2. A pause that the `before_checkpoint` hook aborts is not tried again. At an expiry the hook's
`on_expiry_abort` decides: `kill` (default) ends the sandbox with `end_reason: hook_aborted`;
`filesystem_only` takes a disk-only pause that runs no hook, and a kill follows where it fails.
An idle sandbox whose hook aborts waits a whole idle timeout again.

3. An own pause waits at most 30 s (`own_pause_hook_wait`) for the hook. **No other sandbox's end waits for it**: the sweep only finds what is due,
and goes on with the kills and the disk guard. At most 4 own pauses run at once, the longest due first and one for each sandbox;
`agentrun_own_pause_overdue_seconds` says how long the oldest of them is due.

4. Idle time starts at the latest of the row's last change, its last data-plane session close and
the control process's start. An open data-plane session excludes the sandbox from idle pause. The node asks this once
more under the sandbox's lock, after its guest was trimmed.

    The node hears of sessions once a second, so **the network process is asked once more right before the row says
    `pausing`**, after the guest's hook, and that one answers and holds the sandbox's new sessions in one step
    ([node/network/ingress.md](../node/network/ingress.md#sessions-of-a-sandbox-that-is-to-pause)). A session either is seen
    and the guest runs on, its idle time starting again, or it waits for the end of the pause, and then wakes the sandbox.
    While the network process does not serve, no idle sandbox pauses. One that serves and does not answer within 1 s fails
    the pause as in rule 1. A pause that a caller asked for, and an expiry's, ask nobody.

5. `idle_timeout_secs` of 0 disables idle pause. Absent disables it on a managed node; a
standalone node uses `lifecycle.idle_pause_ttl` (30 min). The maximum is 604800.

A managed node measures idleness for every sandbox and acts only where the sandbox's policy names
an idle timeout.

## Touch

`touch` extends a `running` sandbox: it sets the row's last-change time to now, which restarts the
idle timer, and its running deadline to now plus its TTL. Any other state answers `409`: a paused
sandbox has no deadline to extend, and a sandbox in another state is moving or ending. It takes an
idempotency key and replays from the operation record.

## Local resume

| Step | Action | On failure |
|---|---|---|
| 1 | Take the lock; answer a replayed operation (also a replay whose run the node holds under an attempt of this request; see [archive.md](archive.md#replay-of-an-archived-resume)) | — |
| 2 | For `paused` or `archiving`: settle the archive first, **on the node**, in at most two passes. A handoff's archive refuses a resume unless it is the handoff's own rollback; a `due` archive is cleared by the resume's own step; a `publishing` one is cleared and reported overtaken (`archives:fail`, `resumed`, owed from that write on and sent in the background), its publication stopped once the resume is past its own refusals; a `committing` or `abandoning` one is settled first: the node asks the control store's `archives:abandon` itself, in the mutations lane. `committed` commits locally and the resume answers `409 explicit_resume_required` (the API server takes the archived path); `abandoned` by an operation unarchives, tells the operation `resumed`, and the resume goes on; `abandoned` by the node re-arms a fresh attempt, which the resume ends with its own step. A node with no archive authority, a transport error, or two passes without an answer answer `archive_settling` (`503 owner_unavailable`, retryable). A resume that then fails re-arms: a `publishing` archive starts a fresh attempt | — |
| 3 | Answer a sandbox that runs already as it is: another's resume was faster, or this one's answer was lost after it joined another's. A resume that asks to restart the application, or that names another run, is refused. Refuse any other state than `paused`, and a checkpoint whose files are gone | `409` |
| 4 | Settle the checkpoint's pending memory encode, if it has one: run it, or wait for the run in progress ([artifacts/encode.md](../artifacts/encode.md#who-runs-the-encode)); a layered checkpoint has none. Then bind the network again where the tenant's ceiling or epoch changed since the start ([node/network/enforcement.md](../node/network/enforcement.md#a-policy-that-is-revoked-under-a-sandbox)), and plan the restore, before anything is written | `artifact_unavailable`, retryable, while the encode fails; `network_unavailable`, retryable, where the ceiling does not bind; `capacity_unavailable`, not applied |
| 5 | Stop the archive's publication | — |
| 6 | Reserve host memory and admit the launch; **commit `resuming`** with the growth of the charge and the operation, in the shard; then end the paused row's archive, and any pending encode the settle of step 4 left, in the node database | A refusal before the commit writes nothing, so the same request is judged again when it comes back. Only a cold boot at another size is recorded as `not_applied`, with the row at the size it named |
| 7 | Start the servers of the live mounts and open the network admission, whose gates are open before the VM exists ([create.md](create.md#node-side-create-by-restore)); restore the VM ([node/memory/layers.md](../node/memory/layers.md#mapping)); wait for the guest; give the guest its live filesystems, scratch disks and, once the admission is served, its live mounts ([node/mounts.md](../node/mounts.md#pause-and-resume)); then run `after_restore`, which finds all of that, and restart the application where the resume asks for it. A cold boot runs no hook: it gives the guest its mounts, and its toolkits and exports again, before it starts the application | Kill the VM, close the admission and release the mounts, all before the row changes. Where the node proves that no VM of the resume runs (the driver answers `not_applied` or `gone`, or the kill is proven), the row returns to `paused` on the same checkpoint and the operation ends with its cause; the next resume restores the checkpoint as a new execution. Where the node cannot prove the VM ended, the row is quarantined. A failed resume never deletes its checkpoint ([D-54](../decisions/register.md#deviations-from-sandbox-lab)) |
| 8 | **Commit `running`** with a new execution, the network active and an adopted kept copy, in one transaction | Recovery settles the row |
| 9 | On a failure after step 5, arm the archive again | — |

A crash before step 6 leaves the sandbox paused and no operation: a copy of the request resumes
it. A local resume writes nothing to the control store.

The caller of a resume or a rollback names no deadline for the guest, so the restore has one of its own: 60 s, the bound of
its `after_restore` hook where it has one, and the readiness time of the application where a cold boot starts it, at most
`lifecycle.max_create_budget_secs`. The guest's first answer has a shorter one inside it
(`lifecycle.guest_answer_timeout_secs`, [guest/linux-agent.md](../guest/linux-agent.md)). Two things end the restore before:

- A kill of the sandbox. The VM ends, the row returns to `paused`, and the kill, which waits for the lock, ends it.
- A stop of the control process. The VM ends and the row stays `resuming` or `rolling_back`, so the next process restores
the checkpoint again ([node/restart-and-adoption.md](../node/restart-and-adoption.md#interrupted-resumes)). A guest that recovery adopted runs on instead, and is adopted again.

A checkpoint sealed with `resume_mode = cold_boot` (a filesystem-only pause) is booted, not
restored: the launch is a boot whose disk is a new local writer over the checkpoint's sealed chain.
The node checks the checkpoint's boot fingerprint against its own boot of the template. The
fingerprint covers what the disks depend on: the backend, the template's content, the guest's system
and architecture, how the root is attached, and the data disks. The kernel, the command line, the
agent and the network profile are those the node boots with now, so a pause of the disks resumes
after each of them changed, and on a node of another kind (hardware KVM or PVM). The node starts
the application from the row's boot record. Where that chain lies over a device of the remote
process, as it does after a move or a restore of a published checkpoint, the boot opens the device
again as a restore does; it opens no memory device, and its run's record names none.

**Every connection of the guest ends with a resume**, those to other hosts and those from the ingress alike: the run has a new
network slot. The guest is not told as it wakes. Its first write to an old connection still succeeds, because its kernel only
queues the data; a moment later the connection is reset, and the next call fails with `ECONNRESET`. An application opens it again,
as after any reset. A connection the guest only reads from gets no reset, since it sends nothing: it needs a keepalive or
a timeout of its own.

### Hooks and the application after a restore

The node asks a hook only where the guest holds one for that point (the boot tells it so, and after a restore the guest's ready
does), so a guest with no hooks costs no exchange. What the ready says is written into the row, so the next capture asks what this guest holds and not
what its template declared. Keys are `<op>:before_checkpoint`, `<op>:after_restore` and
`<op>:source_resumed`. No answer is recorded as a failure and the operation proceeds, even where the hook says `abort`; `none`,
`passed` and `started` mean it ran; `failed` and `timed_out` abort only where the hook declares `on_failure: abort`. A capture
waits at most the lesser of `hook_timeout_ms` and 600 s (600 s where none is named); `after_restore` 60 s; a `source_resumed`
failure is only recorded. **The guest measures that time, and the node listens 10 s longer**, so a hook that used all of it is heard to
have timed out, and to abort where it declares so; it is not taken for no answer. A start gives its hook what is left of its own budget
but the time the guest needs to answer in (10 s, or half of what is left where that is less), and ends `budget_exhausted` where less
than 100 ms remain.

**A guest that prepared is told when it runs on.** After a `before_checkpoint` that ran, `source_resumed` follows wherever the same VM
goes on: behind the seal of an online capture, after a pause or a snapshot whose capture failed or whose checkpoint was taken back, and
at the end of a move that went back, also where a restarted control process is the one that finds it: the operation is in the journal before
the guest is asked, a snapshot's too. It is told once for each
operation, and not where the VM ended or another generation runs. **Nobody waits for it but the next capture**: the caller has its answer, and
other calls have the sandbox, while the application takes its state back. A capture that comes meanwhile waits for it as long as for its own
hook, and goes on without its hook where that time is over. A guest that is never told ends its hold by itself, 600 s after its hook. A fork's parent hears it only while it is `running`, `snapshotting` or
`forking` and holds a `before_checkpoint`. No hook runs for a replica round, a startup build's capture or the
restore that records first reads; a startup build runs `before_checkpoint` after readiness and the start's `prime`, where an abort fails the build.

Where the stored resume or restore sets `restart_application`, the node restarts the application after `after_restore` passes,
under the key `<op>:application` and the row's environment epoch and revision, within the attempt's bound capped at the lesser
of the create budget and the longest application restart (1,860,000 ms); under 100 ms left is refused. It does so **before the row is
`running`**. The result must be `ready`: otherwise the VM ends, the row returns to `paused` and the resume answers `start_failed`. The answer's `application_start` is `started`, otherwise
`restored`. A cold boot asked to restart with no declared start is `invalid`. **Recovery** of a memory restore runs
`after_restore` and the restart again, each under the key it had: a guest that did either answers what it came to.

**A restart that a caller asks of a running sandbox** ([contracts/api/sandboxes.md](../contracts/api/sandboxes.md)) is written into the row
before the guest is asked. Until its outcome is known, a pause, a snapshot, a resize and another restart answer `409`: a checkpoint of an
application that starts would be restored in the middle of it. The same call again reads the outcome. A caller that never comes back holds
nothing for long: the note ends 10 s after the restart's own limit.

## Traffic resume

A traffic resume is a local resume that the network process asks for when a data-plane request
reaches a paused sandbox ([node/network/ingress.md](../node/network/ingress.md#wake)). Its operation
is derived from the paused run, so repeated asks join one resume. An API caller's operation is
answered what it came to; a traffic resume that ended `not_applied` left the sandbox paused, so the
next ask begins it again under the same operation and the same execution, which no route ever named.
An ask that finds the sandbox running is answered with the run there is. A sandbox whose policy has
`auto_resume: false`, or whose pause kept its disk only, refuses it with `409 explicit_resume_required`: the
owner by its copy of the route, and the engine by the row, under the sandbox's lock. Owner ingress is
the only place that wakes a paused sandbox.

## Transition table

| From, command | Fence | Commitment point | After success | Process death before the commitment point |
|---|---|---|---|---|
| `running`, pause | The lock; run and generation compared at the seal commit | The seal commit (step 14) | `paused`, `200` | Control during steps 7 to 8: the row is `running` with the pause journaled; recovery runs the pause again under the same operation where it adopts the VMM (the guest answers the hook once for each operation), and with no VMM it quarantines the row and ends the operation `indeterminate`. Control during steps 9 to 14: recovery finds `pausing` with its journal; a sealed checkpoint on disk (its manifest exists and decodes) is retained in its hold and recorded, then an adopted VMM is ended and the row is committed; the chain directory of a VMM that is gone stays until the hold has its files. Where no whole checkpoint is there, an adopted VMM that the capture stopped is given back its disks and pages and runs again and the pause is run again under the |
| recovery access, and with no VMM the row is quarantined and the operation ends `indeterminate`. VMM: capture failure table. Remote: a paged guest's pager loss ends the run. |  |  |  |  |
| `running`, own pause | As pause, plus the derived operation | As pause | `paused` | As pause; the next sweep retries |
| `paused`, resume | The lock; archive settled; the paused row's run | The `running` commit | `running`, `200` | Control before step 6: nothing written. After step 6: recovery finds `resuming`, adopts the VM of a memory restore if its lease verifies (the VM of a cold boot over a disk-only checkpoint is not adopted: the row is quarantined and the operation ambiguous, [lifecycle/resize.md](resize.md#a-resume-that-names-a-size)); with no VM a resume or rollback restores again from the row's |
| checkpoint at the next generation, a restore of another node's artifact is unwound, and a row with no journal is quarantined. |  |  |  |  |
| `archiving`, resume | The archive's commit settled by abandon | As resume | `running`, or `archived` | As resume |
| `running`, touch | None | The row write | `running` | Nothing to recover |

Replay: an exact replay answers the recorded result; a conflicting replay answers
`idempotency_conflict`. Cancellation: a pause that answered `200` cannot be cancelled; a client
that disconnects before step 9 leaves the pause to finish in the request.

A resume whose guest ran before it failed may have acted outside the sandbox; the next resume runs from the checkpoint again,
as a restore from a replica does ([protection-and-host-loss.md](protection-and-host-loss.md#recovery-point-and-recovery-time)).
