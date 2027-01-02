# Kill, delete, expiry and quarantine

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The state machines of a kill (node and cluster), a delete of a row, TTL expiry on the node and on a lost node, quarantine, a VMM that exits, and an agent that stops answering |
| Owner area | lifecycle |
| Depends on | [lifecycle/README.md](README.md), [control-plane/anchors.md](../control-plane/anchors.md), [control-plane/workers.md](../control-plane/workers.md#lost-node-reap) |

## Kill

### Node side

A kill ends a sandbox in any state.

| Step | Action | On failure |
|---|---|---|
| 1 | Cancel, without its lock, whatever starts the sandbox: its create, its restore from the archive, and a resume, a rollback, a cold boot or a restore that recovery runs again. Each wait of such a start ends at its next look: for the guest's first answer, its mounts, its hook, its SDK daemon and its application's readiness. The start ends its VM and lets the lock go. A kill that names a run cancels the create and the starts of that run; a start of another run goes on, and the kill is refused once it holds the lock | — |
| 2 | Take the lock with `kill` access. The recovery gate refuses it only while the node does not hold the VM. | `503`, retryable |
| 3 | Answer a replayed operation | — |
| 4 | Stop any archive publication; **commit `killing`** with a `kill` operation | The store refuses the write: stop the VM anyway, and remember the kill first in `<run_dir>/unrecorded-kills/` (the store refused, and its filesystem is usually why; the run directory survives a control-process restart, and a host reset ends every VM with it). The entry `{sandbox_id, request}` is written to `<sandbox>.staged` and renamed to `<sandbox>.json`, with no sync, before the VM is touched; if the entry cannot be written the VM keeps running. If the kill's outcome is neither `gone` nor `applied`, the entry is forgotten and the node keeps the handle. The sweep records each entry once the store takes writes. At open, `.staged` files are removed and an unreadable entry is logged and kept. Restart inventory reads the entries before any evidence rule ([node/restart-and-adoption.md](../node/restart-and-adoption.md#adoption-evidence)), because a `running` row with no VMM would otherwise be quarantined and never give its quota back |
| 5 | Close egress; end the VM. The driver answers once the VMM has the kill signal. | A kill that cannot stop the VM: `running` for a healthy run, otherwise `quarantined`; the operation records the outcome |
| 6 | Release the network with the close of step 5. **Commit `ended`** with no execution. A release worker releases the launch after the VMM exits. | — |

The commitment point is step 6. The node store keeps the run's CPU and memory charged until the
VMM exits; the jail is reset and its addresses go back only after the exit. `launch_release_workers`
(32) release launches at once, and wait for no sandbox: whether an exit was a death that ends a run is asked
under the sandbox's lock, which a capture may hold for seconds, by two threads of their own. A stopping node releases the launches still waiting with as many
threads.

A kill of a row that ended here answers `gone`, and its row tells the caller what the store may still
hold of the run. A row whose sandbox left the node, by an archive, a handoff or a discard, answers
`not_held`: the anchor says where the sandbox is.

The `ended` commit records two facts of the run in its row:

| Fact | When | Read by |
|---|---|---|
| `commit_may_land` (`archive_in_flight` on the wire) | A commit of its archive or its handoff was sent and has no decoded answer, or a replica of it was committed or sent | Whoever kills it: the store may hold an anchor although the run never moved |
| The end is owed (`owed_at`) | The run ended here, and its tenancy is above 0 or a commit may land | [The node's report](#the-nodes-report) |

### Cluster side

A delete names the sandbox, never a run, and needs an idempotency key. The API server resolves the
owner ([control-plane/anchors.md](../control-plane/anchors.md#owner-resolution)) and acts on what it
finds:

| Found | Action |
|---|---|
| A run on its owner | The node kills it and marks its row "ended here". The API server writes the tombstone only when the run may have an anchor: its tenancy is above zero, or the node answers `archive_in_flight` (a commit of its archive, its handoff or a replica was sent, or may have been). A kill of any other run makes no store call. |
| The owner's row says the sandbox ended there | The tombstone, where the run may have an anchor, by the same rule; then `410` |
| No run and no anchor | Cancel the attempt at the tag node (`cancel-create`), then `404`. A run that became ready is killed. A tag node that does not answer is `503`. The node forgets the cancel once no such create can come. |
| `Archived` | Write the tombstone, which releases the archive and owes each node that keeps a copy its release as a node notice; tell the source node once at once |
| A pending restore | Fence the target first; kill a run it holds; then write the tombstone. An unreachable target answers `503`, never a tombstone. |
| `Deleted` by this same operation | Replay: answer the tombstone's record |

Each tombstone states the anchor it replaces, exactly: active at this owner and tenancy, pending under
this attempt, archived with this artifact, or absent. If it meets another anchor, the kill reads that
one and acts on it, at most 3 rounds, and then answers `503`. The kill gives the tenant's quota charge
back once. It answers success only when the run is over and no anchor names it any more: with the store
away after the node's kill it answers `503`, and the repeat writes the tombstone.

A crash, or a lost answer, at any step leaves a state that the next one ends:

| After | Is left | Who ends it |
|---|---|---|
| The node ended the run | An `ended` row; an anchor that still names the run, where it has one | The caller's repeat: the node replays, and the tombstone follows. Else the node's report |
| The target of a pending restore was fenced | A pending anchor whose target answers `failed` | The repeat; else the settling round reverts it |
| The tombstone was written | Nothing | The repeat finds the tombstone of its own operation, and is answered its record |

### The node's report

A run that ends at its node on its own, at its deadline for example, has an anchor too where it once
moved, and nobody else knows that it ended. The node tells the cell of each run whose end it owes:
`runs:ended {sandbox_id, tenancy, kill_operation_id, commit_may_land}`, in its lifecycle sweep, at most
64 of them. A run that ended on its own is told of at once, one that a kill ended 60 s later, for the
case that whoever asked for the kill could not write the tombstone. The API server acts on the anchor:

| Anchor | The run was killed | The run ended on its own |
|---|---|---|
| Active, settled, at this owner and tenancy | Tombstone, `settled` | Tombstone (`expired`), `settled` |
| Pending, any | `pending`: the restore is settled first, and the node asks again after 30 s | The same |
| Archived at this tenancy by this node, and never reverted to | Tombstone, `settled` | Stays, `settled`: a paused sandbox has no deadline |
| None, and a commit may land | Tombstone, `settled`: the late commit is answered `deleted` | `settled` |
| Any other | `settled` | `settled` |

History retention keeps the row of an end that nobody has heard of.

## Delete of a row

`DELETE /internal/v1/sandboxes/{id}` removes a node row that holds no adopted VMM, optionally only
at an exact run. It is cleanup, not a kill. A conditional delete is refused while a VM is held. An
`ended` row also leaves after `lifecycle.terminal_retention_secs` (86,400).

### Checkpoints nothing claims

Each lifecycle sweep, in this order, before history retention deletes the rows that name checkpoints:

1. On a managed node, release each pause checkpoint's `artifacts` row that no live sandbox row names and no operation in flight
uses (a paused sandbox that was killed, or resumed onto a later checkpoint). A standalone node keeps them: it mints its own IDs,
and a tenant may still restore from one.

2. Remove each checkpoint directory that no row claims, and each staging directory (an interrupted capture), once older than
`min(lifecycle.terminal_retention_secs, orphan_age_guard_secs)`: a capture publishes its directory before the commit that
records it, so a new directory is briefly unclaimed. The claims are the live rows, the sealing steps, the `artifacts` rows and the
publication jobs that did not end, read after the directories were listed. A claim that cannot be read ends the step with nothing
removed: a directory whose claim was not read looks unclaimed. A claimed directory is known by its device and inode as well as by
its path, so another spelling of the path claims it too. A row that does not decode is named in the log at each sweep until an
operator deletes it ([operations/runbooks.md](../operations/runbooks.md#unclaimed-checkpoints-are-not-removed)).

3. Release each hold of sealed deltas whose checkpoint directory is gone, whoever removed it
([node/disks/chains.md](../node/disks/chains.md#release)), and what a handoff linked for a checkpoint the node no longer has.

A checkpoint is claimed by a capture that is sealing it, by a sandbox row whose `snapshot` names it, and by its own `artifacts`
row. Each remover frees only the names it linked: a guest's chain directory links the deltas it stands on, so the removal of a
checkpoint directory removes no byte a running guest reads.

## TTL

The TTL bounds **running time**. The node installs it at ready and starts it again at every restore
that runs the sandbox. A paused sandbox has no deadline. `ttl_secs` is 1 to 604800. `on_expiry` is
`kill` (default) or `pause`. A request that names no TTL takes the node's `lifecycle.expire_ttl`
(24 h) on a standalone node, and the API servers' `api_server.default_ttl_secs` (3,600) on a managed cell.

### Expiry on the node

The lifecycle sweep searches the live rows held decoded in memory, not the table, for rows past
their deadline in the states `creating`, `restoring`, `running`, `snapshotting`, `resuming`,
`forking` and `rolling_back`:

1. Skip a sandbox with a create or restore still running.

2. A `running` sandbox whose policy says `on_expiry: pause`: name it to the node's own pauses
([pause-resume.md](pause-resume.md#a-nodes-own-pause)), which run beside the sweep. The kills of a pass come first.

3. A `creating` or `restoring` row past its create deadline: discard the row and release its
reservation.

4. Otherwise close egress and kill the VM; commit `ended` with no end reason (`hook_aborted` where an aborting
hook ended it, `expiry_pause_refused` where its mounts refused the pause), marked "ended here" unless an archive commit may name it.

5. Leave a sandbox whose kill was ambiguous for the next sweep.

The reap writes no operation. The node ends a sandbox at its own deadline unless an archive or a
handoff of it has sent its commit.

### Expiry of a sandbox on a lost node

The control plane writes an `expired` tombstone only for a node it has lost, and only through the
fenced lost-node reap of the admin worker ([control-plane/workers.md](../control-plane/workers.md#lost-node-reap)).
All five criteria must hold: a long silence, a passed deadline, fresh evidence that nothing reaches the
node, a silent share below 30%, and a round bound of 64 tombstones. A paused sandbox and idle warm stock never
pass the deadline criterion. A silent node holds nothing for quota, but its sandboxes are never
declared dead by silence alone.

## Quarantine

A row becomes `quarantined` when the node cannot prove that no VM runs under it:

- a create or restore whose driver call failed with the VM possibly applied;

- a started VM that would not die after its guest failed readiness;

- a kill that failed after committing `killing`;

- a capture whose VM is gone or in doubt ([snapshot-fork.md](snapshot-fork.md#capture-failure));

- recovery evidence ([node/restart-and-adoption.md](../node/restart-and-adoption.md#adoption-evidence)).

A quarantined row keeps its whole charge and its backend ID, so an operator finds the process. The
sweep never reaps it. A kill is the one way out. A quarantined sandbox cannot migrate.

## A VMM that exits

The node watches the process descriptor of every VMM that a row holds: idle stock, a running guest
and a guest captured online. One thread waits on every descriptor in one epoll set. A create, a
restore and an adoption arm the watch when they commit.

The watch follows the VM's handle:

| The handle | The VMM exits |
|---|---|
| Filed, no operation holds it | A death |
| Taken by an operation | The operation's to see; a death if the operation files the handle again |
| Taken, and the launch released | Not a death; the descriptor is closed |

A death is ended on one of 2 chore threads, under the sandbox's lock:

1. Idle stock is destroyed as a failed take destroys it.

2. A `running`, `snapshotting` or `forking` row that names the VMM ends its run. The node closes the
route first, which cancels the sessions on it.

3. The node releases the network, the launch and the charge, and commits `ended` with
`end_reason`: `oom_killed` where the VMM's cgroup leaf counts an `oom_kill` in `memory.events`,
`backing_lost` where a backing that the guest read through had ended
([the keepers](../node/remote-process.md#the-keepers)), `vmm_exited` otherwise.

**A death that the store does not take** (its disk is full) is asked of it again each second, with its reason: the VMM's handle is gone, so
nothing else would end the run. Its end is then the time at which it was written, and its charge stays until then. Behind that, the sweep ends a row that runs with no VMM and
nobody at work on it, found so in two passes in a row (`agentrun_runs_without_vmm_total`).

A guest that reboots or panics resets, and a reset ends its VMM on both backends. A row that names
another VMM, or that an operation has moved on, is left as it is.

## An agent that stops answering

Each running guest's agent is asked for the opening exchange of a connection once per
`agent_probe_period_secs` (60), each ask bounded to 5 s, with no
lock held. The questions are spread over the period: a tick of 1 s asks the share it owes, the longest
unasked first, at most 16 at once, so a node of 4,096 guests wakes 68 or 69 of them each second and never all
at once, and a silent guest delays no other. A guest that a start, a pause or a capture holds is left for a
later tick, and its silence then says nothing. An agent that misses 3 checks in a row (this and the bound are constants) is
reported unresponsive since the first of them:
a log warning, a gauge and `agent_unresponsive_since_ms` in the sandbox's usage. An answer clears
the report. **Nothing ends the sandbox for it**: agent silence never manufactures a terminal state.

## Transition table

| From, command | Fence | Commitment point | After success | Process death |
|---|---|---|---|---|
| any, kill | Lock (`kill` access) | The `ended` commit | `ended`, `200` | Control after `killing`: recovery finds `killing` with its journal and finishes the kill. The kill's record in `unrecorded-kills` survives a control restart. |
| `ended`, report | The row's sequence | The store transaction; then the row's write | Anchor `Deleted` where it named the run | The next sweep tells it again |
| `ended`, delete row | Optional exact run | The row delete | Row gone | Nothing to recover |
| live, expiry | The deadline in the decoded row | The `ended` commit or the own pause's commit | `ended` or `paused` | The next sweep retries |
| anchor, tombstone | The anchor the run implies; for the reap, the tenure fence, the probe freshness (at most 5 s at the transaction's read) and the node's admitted instance | The store transaction | anchor `Deleted` | A lost tombstone answer: the kill replays and reads `Deleted` by its own operation |

Replay of a kill answers the recorded outcome. A kill has no conflicting replay that matters: a
second kill under another key of an ended sandbox answers `410`, or `404` once its row and its tombstone
are gone.
