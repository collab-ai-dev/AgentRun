# Archive and archived resume

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The state machines of an archived pause, the archive commit, the kept copy, an archived resume, the settling of a pending restore, the cleanup of obsolete runs, and the exact replay of an archived resume |
| Owner area | lifecycle |
| Depends on | [lifecycle/README.md](README.md), [lifecycle/pause-resume.md](pause-resume.md), [control-plane/anchors.md](../control-plane/anchors.md), [control-plane/store.md](../control-plane/store.md), [artifacts/publication.md](../artifacts/publication.md) |

## Summary

An archive makes a paused sandbox's checkpoint durable in a durable origin and records it as the
sandbox's archive in one control-store transaction. An archived resume writes the anchor's final
owner before any node restores. Any node can then restore the sandbox from the origin.

## Archived pause

Cluster side:

1. The API server reads the `pause` operation that the idempotency key names. One that has ended is the
answer: the archive may have committed since the caller first asked, and the sandbox then has no
owner to answer a repeat. One that is open is sent again, under the same operation.

2. Without one it finds the owner first. A sandbox that is absent, over or archived already is
refused, and nothing is written. So is one whose guest's profile takes no archive, where the request
asks for the archive; where only the tenant's policy does, the pause becomes a local one with no
archive to come. Then it writes the operation with a deadline (`pause_operation_ttl_secs`, 3600).

3. It forwards the pause to the owner node and answers `202` once the node has journaled it. A
refusal that is final (decoded, not retryable) ends the operation with its code. Any other failure
leaves it open, because the node may archive all the same: the caller's repeat sends the pause
again, and past its deadline the operation ends `operation_outcome_ambiguous`.

4. The node seals as a local pause does ([pause-resume.md](pause-resume.md#local-pause-on-the-node)),
publishes the checkpoint through its remote process ([artifacts/publication.md](../artifacts/publication.md)),
and calls `archives:commit` under its node credential.

5. The control store applies **one transaction**: the artifact `ready` with its recovery binding,
its objects and copies bound, the anchor `Archived`, and the operation completed. Where a collector took a copy the commit names, it applies
none of it and answers `stale_copies` with the objects ([artifacts/publication.md](../artifacts/publication.md#readiness)).

6. On a decoded `committed` only, the node commits locally: the row becomes `ended` and the
checkpoint stays as a kept copy.

A commit carries at most 4,096 objects, all of them: a checkpoint has tens.

### Archive stages on the node

The node's `archives` table holds one archive per paused sandbox. Each archive is stepped on a
thread of its own, with one call out at a time; no archive waits for another. Handoffs have 16 threads that nothing else
takes, since the guest is stopped for every wait; the other archives share 4, so a control store that hangs holds no more.

One loop hands the archives out. It sleeps until the next one is due, at most 60 s, and is woken with the sandbox's name by
a seal, the end of a publication, an archive brought forward and the end of the sandbox. A turn goes on while the stage
changes, at most 4 steps, so an answer leads to the next call with no pause. A restart names every archive once. The 60 s are
a fallback: an archive that finds its publication ended at its own look counts as `archive_wakes_total{by="missed"}`.

A step holds the sandbox's lock, but not over a call to the control store: a handoff's commit lasts as long as the target's
import, and a kill does not wait for it. Once the answer is there the step takes the lock again and reads the rows again. An
answer for an archive whose row changed, or whose sandbox ended meanwhile, changes nothing: it is treated as one that was lost,
and the next step ends what is left of the archive.

| Stage | Meaning | Next |
|---|---|---|
| `due` | Waiting for the archive delay | `publishing` at `next_at` |
| `publishing` | The checkpoint's objects go to the origin | `committing` when the publication ends |
| `committing` | `archives:commit` may have been sent; the row is `archiving` | A decoded answer below |
| `abandoning` | The attempt is being settled by `archives:abandon` | A fresh attempt, or the end of the archive |

| Commit answer | The node does |
|---|---|
| `committed` | The row becomes `ended`; the checkpoint becomes a kept copy |
| `superseded` | The archive ends; the row stays `paused` |
| `deleted` | The node kills the sandbox |
| `abandoned` | By the archive's owner (below): an archived pause's archive ends; the node's own archive arms a fresh attempt |
| `expired` | The attempt passed its `commit_not_after`; settled through abandon |
| `stale_copies` | Nothing was written: a collector took copies the commit names. The row stays `committing` under the same attempt, since an earlier copy of the commit may still land. The publication stores new copies ([artifacts/publication.md](../artifacts/publication.md#readiness)), its end wakes the archive, and the same attempt commits again (test `a_commit_refused_for_taken_copies_commits_again_once_new_ones_are_stored`). Where the publication ends without them, or `commit_not_after` passes, the attempt is settled through abandon |
| `refused` (a handoff only) | The target could not hold the checkpoint. Settled through abandon: `committed` ends it as committed; `abandoned` ends the handoff `target_failed`: a running handoff's held VM runs again, a paused handoff's sandbox stays paused |

A transport error is never an answer. The call is sent again with a backoff of 2 s doubling to
300 s while the sandbox stays paused. The node leaves an archive only on a decoded `committed`,
`superseded`, `deleted` or `abandoned`: a credential or version error read as a refusal could
unarchive a checkpoint the store committed. An attempt carries a fixed `commit_not_after`
(`publication_deadline_secs`, 1800, after the attempt starts). **Who owns the archive decides what a failure does:**

| Owner | Who it is | An attempt that cannot commit (`abandoned`, an abandon answering `abandoned` after `expired`, a lost commit or a refusal) |
|---|---|---|
| An operation | An archived pause the API answered `202`, observed through its operation | Ends the archive: the sandbox stays a local pause, and the node tells the operation why ([below](#the-word-of-a-failed-commit)). The store takes the word only of the node that holds the sandbox (of either side for a migration): the check and the end are one transaction, any other node is answered `403`, and an operation that has ended is answered as it ended |
| The node | The node's own archive after the tenant's archive delay; nobody observes it | Arms a fresh attempt, so the checkpoint never stays on the node for good |

### The word of a failed commit

An archived pause and a migration wait for a commit. Where none comes, the node owes the cell the word, a
`POST /internal/v1/archives:fail` naming `publication_failed`, `expired`, `resumed`, `sandbox_ended`, `not_converging` or
`target_failed`. The write that ends the archive's row records it (`failure_reports`,
[node/store.md](../node/store.md)), so a restart forgets none. The archives' loop sends it at once, on a thread of its own and
under no sandbox's lock: a resume that overtakes an archive does not wait for the cell.

| The cell | The node |
|---|---|
| Answers `204`, or `400`, `404` or `409` | Is done: the operation ended, now or before, or nothing waits for the word |
| Answers another refusal: a node that started again is not admitted yet, or the sandbox left it | Sends it again after 60 s; the operation's own end settles it |
| Does not answer, or answers `5xx` | Sends it again after 10 s, and every other one with it |

A word that arrives twice changes nothing. A handoff's also says where the sandbox is
([lifecycle/migration.md](migration.md)), which is known only once it is rolled back: its row waits 120 s for that, and where the
process ended in between, the sandbox's own row answers (test
`a_failure_is_told_until_the_cell_has_taken_it_and_a_restart_forgets_none`).

An expired attempt that is still publishing has its publication cancelled. A publication that does not
start for a reason that may pass (a layer the node must fetch first, a store that is busy) is started again
within the same attempt, after 2 s doubling to 300 s; a refusal that cannot pass, or the attempt's
`commit_not_after`, fails the attempt. The wait goes on doubling over the attempts of the node's own archive
that fail in a row, each of which encodes the closure anew, and starts over once a publication succeeds.

### Authorization of a commit

The control store accepts a commit only from the anchor's owner at its tenancy, or, with no
anchor, from the node bound to the tag in the sandbox ID. A commit is idempotent by its artifact.
Commit and abandon of one attempt exclude each other. Only the archive commit writes a recovery
binding ([artifacts/README.md](../artifacts/README.md#recovery-binding)).

### Disk pressure

On a managed node, under high disk pressure the node's disk guard brings a delayed archive forward. It deletes the
checkpoint of a paused sandbox whose archive target is `none`, which ends the sandbox with
`end_reason: disk_pressure` ([node/disks/roots.md](../node/disks/roots.md#accounting-by-filesystem)). A tenant's read
of such a sandbox answers `410 gone` while the ended row lasts, then `404`, as for any sandbox its node ended ([contracts/errors.md](../contracts/errors.md#rules)).

A sandbox that keeps disk versions pauses with no archive, so on a managed node each of its pauses is one that the
guard may end, and its disk versions end with it. Only a `durable` disk version outlives that.

A standalone node deletes no checkpoint: its tenant lists its checkpoints as snapshots and deletes them itself. At critical
pressure a standalone node evicts refetchable bytes, refuses every admission that adds bytes (`disk_full`), and reports its
pressure; nothing it holds as a paused sandbox goes.

## Kept copy

The node that archived a sandbox keeps the checkpoint as a refetchable copy. A restore uses it only
when the restore names the tenancy that the anchor's resume write gave the target. A kept copy is
never resumed as a local pause: run without the anchor's write, it would be an unassigned second
run. It goes:

- under disk pressure, once an origin holds its publication;

- at `kept_copy_max_age_secs` (300) after the commit;

- on a release notice from the control plane.

The checkpoint of a sandbox handed to another node is different: until the sandbox runs there, it may be the only copy, and the
next target reads it from here. Neither its age nor a full disk ends it. It goes on the release notice, which the store owes the
source in the transaction that confirms the move or deletes the sandbox. A node that heard nothing for `kept_copy_max_age_secs` asks the
cell (`POST /internal/v1/kept-copies:check`), and again every 600 s: it removes the copy only once it is told that the sandbox's
anchor no longer names it. `agentrun_handoff_exports_held` counts them.

A sweep looks at 64 kept copies at most each pass.

## Archived resume

Every replica resumes a sandbox by the same loop: it reads the anchor, does the next step, and reads again. The steps belong to
no caller. One task for each sandbox and replica takes them, up to 1,024 at once, every resume of the sandbox waits for that
task, and a caller that leaves stops nothing. A caller whose wait (`archived_resume_timeout_secs`, 180) runs out receives
`503 restoring`, and the task goes on. A caller that asked for `restart_application` and joined another's resume gets `409`:
the sandbox runs, and its application was not replaced. One that asked for another size has the sandbox resized once it runs.

The anchor is written before any node restores:

1. The task reads the checkpoint's record and checks it against the anchor: its digest, and that it is a recovery checkpoint of
this sandbox at a tenancy the anchor has had. Any other is `409 lifecycle_conflict`, before anything is written. A checkpoint that no origin has, as after a move that
ended without a run, is read from the nodes that hold it, whichever incarnation they have by now: where the registry knows none of
those nodes any more, the checkpoint is lost and the answer is `409 lifecycle_conflict`; while one is only not callable, `503`.

2. It ranks targets: calm host pressure first, then a node that holds a decoded memory image of the
checkpoint or of its base, then the node the sandbox left. A restore of memory goes only to a
node of the checkpoint's CPU template, VMM restore format and guest wire major. A resume of a
filesystem-only pause boots, and goes to any node that holds its template and can realize its
disk. A node that holds a checkpoint which no origin has comes before all others; another one is asked to hold the closure
(`artifacts/{id}:hold`) before the anchor names it, so what cannot be brought there leaves nothing to take back.

3. It writes `Resume` on the anchor: `Active` at tenancy + 1, with `pending` holding the attempt
operation, the lease (`restore_lease_secs`, 900) and `assigned_at`. The write is sent at most
5 times while its answer is lost.

4. It sends `restore` to the target, naming the tenancy, the lease, the target instance, the
request operation with its semantic digest, and what the tenant's policy says **now** of the archive delay, the archive's target
and the replicas. While the answer is out it asks the target how the restore stands, so a target that died is not waited for.

5. On ready it sends `Confirm`, which releases the consumed archive, and answers `200` with the record and the execution once the store took it, or
250 ms after the target's answer: the run stands without the confirm, so a slow store delays the answer by no more. The confirm is sent until
the store answers it; should the replica stop before that, the admin worker confirms. Where the store refuses it because the sandbox was killed or has
moved on, the caller gets what the sandbox has become (`410` for a killed one), not `200`.

At most 3 targets are tried, and none twice. The node that an earlier resume took the sandbox back from is asked last, not never:
it may have been full, and it may be the only one. When every target refused, the caller gets the last refusal, and the sandbox is
archived as before, at a higher tenancy.

What a crash or a lost answer leaves is found by the next resume, at any replica:

| After | Left | The next resume |
|---|---|---|
| The anchor's write | A target that was never asked | Fences it once the attempt is `restore_fence_after_ms` old, and takes the next target |
| The target took the restore on | A restore that ends without a reader | Waits for it |
| The target runs the sandbox | A pending anchor and a run | Answers the run and confirms it |
| The target refused | A pending anchor and no run | Reverts it |
| The revert | The archive, one tenancy higher | Begins anew |

### The target node

| Step | Action | On failure |
|---|---|---|
| 1 | Check the tenant, the tenancy and the target instance | Refused, not applied |
| 2 | Validate the effective network and its DNS servers; enter the restore registry | Refused |
| 3 | **Take the restore on**, in one transaction of the sandbox's shard that reads its row, the last attempt and the restore refusals, and writes the attempt (`restore_attempts`: the tenancy and the request's semantic digest). A refused tenancy, a passed lease or a live run of a lower tenancy is recorded `failed` with no other effect | A failed attempt answers every later delivery at its tenancy with its recorded end |
| 4 | Resolve the checkpoint (a kept copy of this artifact before the origin), fetch its closure, plan the restore. A cancel is seen between objects and ends the remote process's fetch | The attempt is recorded `failed`. One refused as `artifact_unavailable`, retryably (it waits for an image this node builds), is forgotten instead: its caller asks again at the same tenancy |
| 5 | Write a `restoring` row at the given tenancy; the attempt's record goes in the same transaction | — |
| 6 | Restore the VM; wait for the guest, bounded by the request; give it its scratch disks, live mounts, toolkits and environment. A checkpoint of the disks alone is booted: its guest gets all of that, and the hooks of its boot record, before it starts the record's application | After the VM may exist: end the VM and record the attempt `failed`; an unprovable end quarantines the row and the attempt stays in doubt |
| 7 | **Commit `running`**, the network active and an adopted kept copy, in one transaction. The execution is the derived execution of the attempt. | Recovery settles |

**Admission of the restore**, after the journal, in this order:

1. A terminal row an archive's commit left is cleared; a live row is a conflict.

2. An `inherited` expiry already passed (`expires_at <= now`) is a conflict: applying the expiry is the control plane's.

3. A lease already ended is a conflict; so is a lease that ends past `now + 3,600 + 30` s (the longest restore lease plus
the clock allowance a node grants the control plane). A fence keeps its refusal only until that bound, so a longer lease
could outlive the refusal kept for it; the same bound is the `keep_until` of every refusal a fence or a discard writes.

4. The template must be registered on the node already; nothing is pulled (`infeasible`, the template as subject).

5. `restart_application: true` needs a guest profile that allows a template start, and of a checkpoint of the disks alone a
boot record that holds an application (`invalid` otherwise): its boot's own launch is the restart. Every live mount must be a
provider's volume.

6. The restore's own deadline is `now + min(lifecycle.max_create_budget_secs, lease end - now)`.

7. The checkpoint's template must equal the restore's `template_ref`.

8. The start is planned, and refused where the class or memory cannot take it. `activation: pause` starts too, and pauses the run
at once. Admission takes the room a migration held for the sandbox where there is one.

9. After the mounts are armed the lease is checked again. The registry of running restores is checked before and after the
resolve and at the start.

`restore-status` and `fence-restore` take no sandbox lock, so they answer while the restore runs. Both judge the same
records of the shard, the status over one snapshot, the fence in one transaction with the refusal it may write:

| What the shard holds at the asked tenancy | Status | Fence | A refusal is written |
|---|---|---|---|
| A row `running`, `paused`, `pausing`, `snapshotting`, `forking`, `rolling_back` or `archiving` | `running` | `running` | No |
| A row `creating`, `restoring`, `resuming`, `killing`, `quarantined` or `warm`: a VM may live | `restoring` | `restoring` | No |
| An ended row, or an attempt that failed | `failed` | `failed` | Yes |
| An attempt under way with no row yet | `restoring` | `restoring` | No |
| A refusal still kept, and neither of the above | `failed` | `fenced` | Yes |
| Nothing, or a run of another tenancy | `unknown` | `fenced` | Yes |

So no caller hears `fenced` or `failed` while a run of that tenancy lives or can still start. The refusal covers every
restore of the sandbox at that tenancy or below, until the latest lease the node admits.

A kill or a discard that finds an attempt with no row yet refuses its tenancy, records it `failed`, stops the fetch and
answers `not_held` (a discard: `discarded`). An ended row beside it is the record of an earlier run and answers nothing
about this one. A restart of the control process fails every attempt that was under way.

### Settling a pending restore

A resume that finds a pending restore, its own or another's, settles it by what is known of the target. The rule is one pure
function, which a test enumerates:

| What is known | The resume does |
|---|---|
| The registry withdrew the target's incarnation | Pass it over |
| Its roster shows the run at the exact owner and tenancy, or it answers `running` | Confirm |
| `restoring` | Wait, with a pause from 50 ms to 1 s |
| `failed`, or a fence granted | Revert; then the next target, at a higher tenancy |
| `unknown`, the attempt older than `restore_fence_after_ms` (2,000) or its lease over | Fence the target; act on the fence's answer |
| `unknown`, younger | Wait |
| Silent, and nobody was led to the run | Pass it over |
| Silent, and the sandbox was handed out already | `503`: what it did since is only there |
| One failed call, or an answer that says nothing of the restore | Ask again |
| The attempt belongs to a move | Wait: the move's own driver settles it |

A target is **silent** when its stream of facts to this replica went stale and one question to it stayed unanswered, or when it has
no stream here and left at least three questions in a row over `silent_target_after_ms` (10,000) unanswered. One that still speaks on
its stream is never silent, whatever becomes of the calls: they say something of the way to it. To pass a target over is to revert
the exact assignment by compare-and-set on owner, tenancy and operation; the run it may still hold is obsolete, and it is told to
end it.

The admin worker's settler acts on the same evidence, the roster first: a run shown at exactly the pending owner and
tenancy, past its start, is confirmed without a call, also when the node no longer answers. Only an incarnation the
registry withdrew comes before it, since its VMs are gone whatever its roster said last.

A reader that only wants
to reach the sandbox never fences and never writes the anchor; it answers `503 restoring`.
Passing a target over says nothing about its VM: the archive and the tenancy high-water mark stay.

### Obsolete runs

A node that was cut off, or passed over, may come back with a run that its sandbox has left. Every
API server replica looks for such runs in the rosters it reads ([control-plane/facts.md](../control-plane/facts.md)),
and reads the anchor of:

- a restored sandbox that the directory does not yet name at this node and tenancy;

- one that the directory named at another node, when the anchor names a new owner;

- each sandbox of a node that was not heard of for ten minutes, since a node that was given up loses
the sandboxes that never moved too.

An anchor is read after the roster showed the run, eight at a time, and up to 4,096 wait; beyond that
the node's roster is read again later. A sandbox that never moved causes no read. Only positive
evidence counts:

- a higher tenancy on the anchor;

- a tombstone at the run's tenancy or a higher one;

- an `Archived` anchor whose `reverted_owner` is that exact instance.

An absent anchor and a store that does not answer prove nothing. A run that is still being restored
is left to the settling of its attempt. Two owners at one tenancy are a defect: it is logged, and no
run is ended.

The replica then calls `discard-superseded-run` with the exact instance, tenancy and execution, eight
calls at a time and two to one node. After a call that failed it reads the node's roster again, after
a pause of 1 s that doubles up to 60 s. Replicas do this work side by side, since the call can be
repeated. The node checks the tuple before it acts:

1. Another instance: `stale`.

2. It cancels a running restore of exactly that run, then takes the lock with kill access.

3. No row, or an ended row: `already_ended`. Where step 2 cancelled the restore, the end is the discard's own: the
run's tenancy is refused as in step 6, and the answer is `discarded`.

4. The row's run is not the one named: `stale`.

5. A row whose handoff archive runs: `stale`, since the handoff ends the row itself and keeps the checkpoint its target
restores from; the discard is asked again later.

6. Otherwise it records a restore refusal at the run's tenancy until the latest lease it admits, kills the run under an
internal kill operation ([contracts/identity.md](../contracts/identity.md)), and answers `discarded`.

Unreachability never proves that a VM ended, so silence never starts a cleanup.

## Replay of an archived resume

An exact replay of a completed archived resume answers the first outcome: `200` and the same
execution. The mechanism holds no flight state in memory:

1. The API server derives the request operation from the tenant and the idempotency key, and the
semantic digest from the body.

2. It resolves the owner. If the owner holds the sandbox, the API server sends the local resume
with the request operation and digest.

3. The owner node looks up its journal by request operation. A restore journaled under an attempt
of that request operation answers from the journal: the run it restored, if the digest matches;
`idempotency_conflict` if it does not.

4. If the anchor is still pending under that request's attempt, the API server joins the settle
above instead.

Evidence of the defect this removes is in [decisions/register.md](../decisions/register.md#deviations-from-sandbox-lab).

## Transition table

| From, command | Fence | Commitment point | After success | Process death |
|---|---|---|---|---|
| `paused` (archive due), commit | Owner and tenancy, or the birth node's tag binding, checked in the store transaction | The store transaction | Node `ended` + kept copy; anchor `Archived` | Node before the answer: the commit is sent again; the store answers `committed` by artifact. Store unavailable: the sandbox stays paused and the call backs off. |
| `archiving`, local resume | Abandon must answer first | Abandon's answer | `running` (abandoned) or `archived` error | A lost abandon answer is asked again |
| anchor `Archived`, resume | Anchor compare-and-set at the expected artifact and tenancy | The anchor write; then the target's `running` commit | anchor `Active` pending → confirmed; target `running` | API server after the anchor write: the next resume or the admin worker settles the pending anchor. Target before its commit: the journal settles; a VM it cannot end is quarantined. |
| target, fence-restore | The shard's transaction: the row, the attempt and the refusal are read where the refusal is written | The refusal record | `fenced` | The refusal survives a control restart (shard). After a host reboot the target instance changes, and the restore request names its instance, so an old request is refused. |

Release: an archive's checkpoint files on the source go when the kept copy goes. The consumed
archive in the origin is released by the confirm, and collected by the collector
([artifacts/collection.md](../artifacts/collection.md)).
