# Migration and evacuation

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The three ways a sandbox's state leaves a node (archive drain, paused transfer, running migration), the handoff protocol end to end, and the evacuation of a node |
| Owner area | lifecycle |
| Depends on | [lifecycle/archive.md](archive.md), [node/memory/capture.md](../node/memory/capture.md#rounds), [node/disks/chains.md](../node/disks/chains.md#cut), [artifacts/remote-reads.md](../artifacts/remote-reads.md#peer-discovery), [control-plane/workers.md](../control-plane/workers.md) |

## Three operations

| Operation | Source state | Moves through | Stop the user feels | Target ends | Started by |
|---|---|---|---|---|---|
| **Archive drain** | `paused` | The durable origin: an archive commit, then an archived resume on any node | None while paused; a resume restores from the origin | `running` at the next resume | A tenant's pause policy, the disk guard, an operator who archives paused sandboxes |
| **Paused transfer** | `paused` | The peers: the target imports the closure from the source | None; the guest is not running | `paused` (adopted, no VM) | The migrator: a migration or an evacuation |
| **Running migration** | `running` | The peers, with memory rounds while the guest runs | The stop: from the VMM pause until the target's restore runs the guest. The part after the commit is about two thirds of it (M-31) | `running` | The migrator |

A paused transfer and a running migration are **handoffs**: a pause that names the next owner, whose
commit archives the checkpoint and assigns the target in one control-store transaction. A handoff
moves no byte through the durable origin. The tenant API has no verb for a handoff; the migrator, a
service principal, starts it. The archive drain is the archive of [archive.md](archive.md) and is
not described again here.

## Settings

The cell states each migration setting; none has a built-in default. The values below are the
starting values the operations guide uses ([operations/configuration.md](../operations/configuration.md#migration)).
A value that contradicts another refuses the API server's start.

| Setting | Start value | Meaning |
|---|---|---|
| `migration.deadline_secs` | 600 | How long a migration is observed before the admin worker looks at it |
| `migration.stop_timeout_secs` | 120 | How long after the source stops its commit may still be sent |
| `migration.restore_lease_secs` | 120 | How long a restore stays admissible at its target |
| `migration.retry_attempts` | 3 | Attempts in all, the source's own included |
| `migration.retry_window_secs` | 600 | How long after the commit a recovery may go on giving attempts |
| `migration.rounds` | 8 | The most memory rounds before the stop, 0 to 32; 0 takes none |
| `migration.round_residual_mib`, `round_residual_ms` | 32, 200 | A round of at most this many MiB that took at most this long is the last |
| `migration.rounds_secs` | 30 | How long the rounds may run in all; `rounds_secs + stop_timeout_secs < deadline_secs` |
| `migration.hold_margin_secs` | 180 | How much longer than `deadline_secs` the target's hold of room lives; at least `restore_lease_secs` |

## Running migration

### 1. Request and plan

1. The migrator calls `POST /internal/v1/migrations` with the sandbox, an idempotency key, an
optional target node, an optional source node and an optional `on_timeout`: `abort` (default)
or `force_complete`. A repeat of the key answers the operation it started, and starts it again where nothing committed yet: the
replica that accepted it may have stopped. A source node that does not own the sandbox fails the call `409` and writes nothing.

2. A source that states no peer range endpoint makes a migration that fails at once with
`no_target`. Placement takes only a target that states one.

3. The API server resolves the owner, places the target (never the source), writes a `migrate`
operation that records both nodes, answers `202` and starts a task. The artifact planner places it
([control-plane/scheduling.md](../control-plane/scheduling.md#what-each-replica-keeps)): a node with no
room for the guest is passed over, so an evacuation goes to the nodes that have some. A target the
migrator names is asked whatever its facts say, because its own ledger decides.

4. The start lives in one replica, and what it does is written down in the operation. A repeat of the key starts it again at any
replica, and so does an `advance` of a migration that was accepted 30 s ago and did not commit. A second start does no more than
the first: the target knows the hold by the migration, the source the pause by an operation derived from it, and the store the
end by the operation. A migration whose sandbox ended, was archived or moved meanwhile ends with that reason.

### 2. The target holds room before the first stop

The task first reads all that may fail (the tenant's network authority among it), then asks the target to hold the room the
guest takes (`:hold-inbound`) for `deadline_secs + hold_margin_secs`. The target charges the guest's size, its disk
and a network slot to its ledger as a placement offer under the migration's ID, takes a place at the server of each of the
guest's live mounts, and begins to fetch the toolkit images that it lacks, so that the stopped guest waits for none. It refuses,
as unavailable, when it is draining, its disk is full, the guest does not fit or a mount's provider has no place left, and as
infeasible where it does not have the provider, or no open native network for a toolkit mount. A refusal or no
answer fails the migration `no_target` with `running_on_source`, and no pause is sent. The hold
lives in memory on the target's monotonic clock and is never renewed; the sweep ends it at its
ceiling, a drain gives back every hold, and `:release-inbound` gives back one, each with its places. The API server that
records a migration's failure sends that release, whoever ended the migration (its own task, the
source's report of a rollback, the migrator's abort): a room kept until its ceiling would refuse the
moves that come next.

The restore names the hold (`inbound_hold`), and the target turns that room into the guest's in one step of its ledger: no other
start comes in between, a node that is full but for the hold takes the guest, and the pressure of a full ledger is read without
the held room. A restore that is refused leaves the room as it was. The places of the mounts are the restore's own from its admission
on, and go back with it where it fails.

### 3. The handoff plan

The task sends the source a pause that carries the **handoff plan**: the target, the restore lease,
the attempt bounds, the stop timeout, the rounds' budget and `on_timeout`, and the restore plan
(tenant, backend sets, network authority). The plan is fixed here and never rebuilt; the source
carries it unchanged into its commit.

A source that was not reached, or that answers that it recovers, began nothing of the pause: its control process
restarts and its guests run on. The task sends the same pause, under the same operation, every 500 ms for at most 30 s,
and no more once the migration ended; an evacuation then goes on across a restart of the drained node, and does not wait
60 s for its next try. So is a pause that was sent and got no answer: the source knows it by its operation, and answers how it
stands. The end of a migration that did not move is sent to the store up to 5 times, 200 ms apart at first and twice as long
each time; the source's own report and the admin worker's look at its deadline end it otherwise.

### 4. Rounds while the guest runs

Before the stop, the source copies the guest's memory in rounds while the vCPUs run
([node/memory/capture.md](../node/memory/capture.md#rounds)). The rounds may last for minutes, and the sandbox is an ordinary
running one all that time: the node keeps its VM filed, so it is measured and probed; its deadline, labels and network policy
may change ([README.md](README.md), rule 3); and its application works, for the guest's `before_checkpoint` hook runs only after the
last round, when nothing that takes long is left before the stop. A move that ends in its rounds never asked the guest for
anything, so it does not run `after_restore` either. A hook that aborts gives the rounds back and ends the move
`source_failed`, `running_on_source`.

1. Each round harvests the pages the guest wrote since the round before, with the vCPUs running,
and encodes them as one more generation of a chain named for the handoff's checkpoint.

2. Each round also cuts the guest's disk while the guest runs: the local writer is sealed and the
guest moves to a new writer over it, with no freeze and no stop ([node/disks/chains.md](../node/disks/chains.md#cut)).
The chain the disk is at the cut is encoded in the form the stop's has: over the same base, with layers named by their
content and stored the same way. Each sealed file is therefore encoded once, by the round that cut it, and the stop encodes
only what the guest wrote since the last round. A guest over a served disk has its chain extended the same way.

3. After each round the source calls `archives:handoff-round`. The API server checks that the
caller is the plan's source and the migration has not ended, and asks the target to fetch the
round (`artifacts/{id}:prefetch`) with the source's range endpoint as the holder. The target
fills the objects it lacks into its hydration store. Of the disk it asks for the layers above the registered template's: the
source does not hold those, and the round says how many they are and which image they make (`rootfs_base`). A round whose
lowest layers are not that image is refused, and a layer that has no content name is left for the restore, with a warning.
Where the target holds that image, the round's call also imports the layers into one delta over it, which the restore
completes with the stop's layer and takes as the guest's disk
([node/disks/roots.md](../node/disks/roots.md#handoff-assembly)).
At most 2 rounds are fetched at once on the target, on blocking threads of their own; a round's
call waits at most 20 s within the budget (it is not bounded by `node.control_request_timeout_secs`), and the source first waits up to 500 ms for its remote process. The target
refuses a chain not named for the checkpoint, takes only memory generations above a pushed template, and asks for disk
layers in a request of their own. A holder that sends a part of what it was asked for has failed: what came stays in the
store, the next holder brings the rest, and with no other holder the round was not taken.
**A round that the target did not take is not lost.** The target fetches each round once, and it may refuse one: it restarted
seconds before ([decisions/open-questions.md](../decisions/open-questions.md#round-fetch-after-a-target-restart)), or it is
busy. The round stays on the source, and the chain that the next round names has it, so the next fetch brings both. After a
refusal the source waits 250 ms before it takes the next round. Only the last round decides the move. Such a round never
counts as converged or stalled, and the time that the target was waited for is no estimate of the next round's: the rounds end
after it only at `rounds`, at a root's chain with no more room, or where the budget has no time left for another copy.
**The part.** Placement passes the source's `memory_base`, so a target that holds that base decoded (a template
image, or the empty base) maps it under the rounds' part, and any other target restores over a device (after the
commit, 36 ms against 65 ms at the median, M-31). The first round makes an empty layer in the part store's staging and
has the remote process flatten into it; each later round places what it adds, then copies the base pages that the run
cap's merges need and merges runs of up to 4 pages below it; the hold places the stop's generation with no join and
seals the filled part. The round's call waits for its placement until 1 s before its deadline, so the source stops the
guest by how long a round takes whole, and answers then with the placement still running. The hold waits at most 1 s for a round still being placed. A placement that fails, finds no room
under `evict_above`, or goes unheard removes the part, and the restore takes the device; a part past its deadline is
swept. A target that holds the template at `full` but has not decoded it asks for the decode first.
**Guests that take no rounds** and are captured whole at the stop: a guest with shared RAM (a virtiofs mount), a
layered guest with no lineage (over the empty base, or resumed from a checkpoint no publication carries), a guest
not running, and a backend without rounds.

4. A round of at most `round_residual_mib` that took at most `round_residual_ms` is the last. A round is as large as the pages
that it copied and the blocks of the root that its cut sealed: a guest that writes little memory and much to its disk does not
converge. The rounds end at `rounds` or `rounds_secs`.

5. Rounds that do not converge: with `on_timeout: abort`, the source gives every round back before
any stop and reports `not_converging`, `running_on_source`. With `force_complete`, the guest stops
all the same. The evacuation sweep asks for `force_complete`, unless the evacuation's caller said `abort`. A target that was
still at work on the last round when its time was over did not fail: the same policy decides, and a stop that comes lies over
the rounds.

6. A target that refused the last round, or that could not be asked, fails the move before any stop, whatever the policy:
`target_failed`, `running_on_source`. The caller tries another target.

7. A round that the source cannot take or encode gives every round back. With `on_timeout: abort` the move ends there
(`source_failed`, `running_on_source`): its caller did not ask for a stop as long as the whole memory takes. With
`force_complete` the stop captures every page.

8. A memory chain with no room for a round and the stop over it folds its newest 32 generations into
that round's. The fold runs while the guest does; the target fetches the folded pages with the round.

9. The rounds and the disk's preparation run while the row is `running` with the handoff's pause journaled; the `pausing`
commit comes after the last round, just before the stop. The source records where its rounds stand after each round. A
control process restart during the rounds ends that delivery; recovery runs the handoff's pause again, alone, from the
journal; a record of the rounds that disagrees with the VMM refuses the capture and the guest runs on, and the migration
reports `running_on_source`.

**No round slows the guest**: there is no auto-converge and no CPU throttle.

### 5. The stop and hold-before-commit

1. The source unmounts scratch, has the guest stop its workload and write back the live mounts it keeps, has their
servers send the stores all they hold ([node/mounts.md](../node/mounts.md#pause-and-resume)), closes the guest's egress and
detaches its filesystems. A write-back or a store that fails ends the move, `running_on_source`. **After rounds it runs no
reclaim step**: the rounds already copied the page cache as memory, and a `sync` would write it again into the stop's
disk layer. A stop with no rounds asks the guest's reclaim; a reclaim that fails is logged and the capture goes on,
larger.

2. It pauses the VMM and captures only what the guest wrote after the last round, with a final disk
cut. A cut drains in-flight disk requests within its backend's bound (150 ms on Firecracker), then refuses
([node/disks/chains.md](../node/disks/chains.md#bounded-drain)).

3. The VM is **held paused**, not ended: the node keeps the held VM with its launch, network,
filesystems and scratch, and what the row gives up at the seal stays charged to the VMM.

4. The source lays the closure out for the peers in its publication store and keeps the canonical
root where its range provider finds roots. It sends the disk layers it holds whole and references
the template's registered layers; it sends the memory generations above a pushed template's and
the VM state, and references the template's. A layer it can neither send nor reference refuses
the move before the stop.

5. The publication takes one of `handoff_publications` (16) turns of its own, ahead of every
background job, and the remote process encodes it in its own class on its serving runtime.

6. After rounds, the capture's own file is no memory: it holds the last pages alone, and is whole only as the
last generation of the rounds' chain. The source never publishes such a file for itself. Where the encode
over the chain is not to be had, the publication is refused before the commit, and the handoff rolls back.

### 6. The commit

1. The source calls `archives:handoff` with `source_ms`, the time from the call that pauses the VMM to the commit
on its monotonic clock. The rounds before that call are no part of it. A source that started again since holds no
VM and states none. `handoff_phase_seconds` splits this time: the capture with its seal, the encode, the layout and the commit's call.

2. Before the store is asked, the API server has the target **hold the closure**
(`artifacts/{id}:hold`): the target imports it from the source while the source's guest is
stopped. The target refuses a CPU template it has not qualified.

3. The control store applies the archive and the assignment of the target in **one transaction**:
the anchor `Active` at the next tenancy with the restore pending, a handoff recovery row, the
artifact `held` with the root and the holders (the source and the target) and no durable
location. The operation stays unfinished.

4. A target that is at work on the import is waited for as long as the commit may still be sent: the guest stands still
meanwhile, and would stand still for longer if the move began again. If the target refuses the hold for good, or refuses it for now once the
stop has lasted `hold_retry_window` (5 s), or is not reached for as long, the API server asks the store whether an earlier copy
of the commit applied. Where none did, it answers `refused`, and has the target let go of what it holds of the closure.
**The source never runs its guest on a `refused` alone**: an earlier copy of its commit, sent to another replica, may have applied. It asks the
store to abandon the attempt (`archives:abandon`, retried every second with the guest still stopped). `abandoned` lets it run its held VM again
(or resume locally from the checkpoint) and report `target_failed`; `committed` means the earlier copy applied: it ends its held VM, keeps its
copy and commits locally as step 7.3 says.

5. A commit the API server does not answer is sent again every second (the guest is stopped for
every wait). The call holds the target's import, so it may last until the attempt's deadline, not only
`node.control_request_timeout_secs`. Past the attempt's deadline the source asks the store to abandon the attempt and
stops sending the commit.

### 7. Advance and confirm

1. The API server whose commit applied sends the target the restore at once: the store's answer holds the recovery, and the
target was told to hold the closure a moment before, so nothing else is asked while the guest stands still. The restore has
`expiry: inherited` (the deadline is kept, not restarted) and `activation: run`. From here on the handoff belongs to no caller:
one task for each handoff and replica drives it, and whoever calls `advance` waits for that task. It looks at the anchor and does
the next thing; a target that this replica did not ask yet is asked for its status first, and one with no record of the attempt,
no run on its roster and a live lease is sent the restore.

2. The target restores from the closure it holds. The node of a later attempt imports the closure from a holder before the store
names it: a node that cannot get it never becomes the owner.

3. On a run the target proves, `advance` confirms the exact assignment with `after_commit_ms`. The
store settles the recovery, completes the operation `running_on_target`, and owes the release of
the recovery checkpoint to every other node that keeps a copy, as a node notice. The source then
ends its held VM and commits locally: `ended` with a kept copy until its release.

4. A target that fails after the commit is reverted and the next candidate gets the same plan. So is one that falls silent, by
the rule of a resume ([archive.md](archive.md#settling-a-pending-restore)), and one that the registry withdrew: the next candidate
imports the closure from the nodes that hold it. The handoff goes on only at nodes that the registry knows; while it cannot be
asked, `advance` answers `503` and decides nothing. One
`advance` tries at most `top_n` (3) candidates and lasts at most 60 s.

5. Who is next, by what the registry says of the source:

| The source | An attempt before the last | The last attempt |
|---|---|---|
| Open: its node is there, under whichever incarnation | Another node; the source at once where no other has room | The source, which kept the checkpoint and keeps it until the sandbox runs ([archive.md](archive.md#kept-copy)) |
| Drained: the sandbox shall leave it | Another node; the source where no other has room | Another node; the source where no other has room. It takes its own sandbox back though its admission is closed |
| Gone | Another node | Another node |
| Not to be told now | Another node | Waited for |

Where no node has room now, `advance` answers `capacity_unavailable` with a time to come back after, and no attempt is spent: the
sandbox is `Archived` meanwhile, and its tenant's resume may start it. When the attempts or the window are spent, the
checkpoint stays `Archived` and the operation ends `archived`; a resume then reads it from the nodes that hold it.

Any replica, the admin worker (after 10 s) and the migrator may call `advance`. No read path does.
While the restore is pending, a tenant request gets `503 restoring`.

### Rollback on the source

Until the commit is decided, only the handoff's own rollback starts the guest again. A tenant's
resume and a waking request get `409`; every mutation but a kill is refused while a VM is held.

| Event | Result |
|---|---|
| The pause is refused (not running, an operation in flight) | The migration fails with that reason; the sandbox is untouched |
| The source cannot commit before its stop timeout | The source runs its held VM again, or restores the guest where no VM is held, and reports; `stop_timeout`, `running_on_source` |
| The held VM's resume is not answered, or its VMM is gone by then | The guest may have written the disks its checkpoint shares: the sandbox is quarantined with the VM it has, and its checkpoint is never restored |
| The held VM surely did not run | The node ends it and restores the guest from the checkpoint; `running_on_source` |
| The source's store refuses the row of the way back | The guest stays stopped in its VM, over a whole checkpoint. The source tries again every second, and a resume of the sandbox, which the settled handoff lets through, is another try; the migration hears of the outcome once there is one |
| The target did not take the last round before the stop | The source gives the rounds back before any stop; `target_failed`, `running_on_source` |
| The export plans a file the source no longer holds | The publication is terminal and the handoff rolls back at once |
| The encode of the stop's last pages over the rounds' chain is lost or fails | The publication is refused; `source_failed`, `running_on_source` |
| The migrator aborts before the commit | `aborted`; the commit answers `superseded`; the source runs its guest again |
| A tenant kills the sandbox | The anchor is deleted; the operation ends `ended` |
| A control process of the source restarts with a VM held | It ends the held VM; the handoff goes on, or rolls back by a restore of the checkpoint |
| It restarts while the held VM is on its way back (the row is `running` with `runs_again`) | It adopts the VM and finishes the way: the guest runs on with what it wrote meanwhile. With no VMM left the sandbox is quarantined |

A round that nobody waits for any more (its sandbox ends) is not encoded to its end: the node cancels the encode.
A rollback cancels the publication and reclaims what the handoff linked for the peers before the
held VM runs again. The rollback gives the sandbox the deadline it had running, and does not start
a sandbox whose deadline passed while it was stopped.

**The outcome a rollback reports** (`archives:fail`'s `outcome`, sent until the cell has taken it,
[archive.md](archive.md#the-word-of-a-failed-commit)): `running_on_source` where the guest runs again; `ended` where
the row cannot run again; `paused_on_source` for any other start failure (the sandbox stays paused with its checkpoint) and for a
paused handoff that fails, which stopped nothing. Running a held VM again goes in this order:

1. A passed deadline ends the VM.

2. The row is read again: a row `quarantined` (a disk lost writes the guest was told were done) or `ended` (no worker serves its
disk) ends the VM, which never runs.

3. Write the row: `running`, with the running deadline and the mark `runs_again`, still over its checkpoint. It takes the charge
the seal kept for the VM. From here the checkpoint may be older than the guest's disks, so no start of the node goes back to it.

4. Resume the held VM. One that surely did not run gets its row `paused` again, then ends, and the checkpoint is restored; any
other failure quarantines the row and keeps the VM. The VMM takes the
capture's pages back into the guest's written set, so the memory writer the stop sealed is replaced by an empty one over the same
parent: the guest's next capture (a snapshot, a pause or another move) is one layer over the memory it maps. Where no writer can be
made the guest runs on and its captures are refused.

5. Reopen egress, reattach the filesystems, remount scratch, file the handle.

6. Write the row without the mark and without the checkpoint. A store that refuses it leaves the mark, which the next pause or
the next start of the node takes away.

7. Only then remove the checkpoint's artifact row; a failure here is left to the sweep.

### What survives

| Item | Across a running migration |
|---|---|
| Sandbox ID, tickets, TTL deadline, labels, policy | Kept |
| Open data-plane connections and sessions | Ended at the stop; a client reconnects with its ticket ([control-plane/anchors.md](../control-plane/anchors.md#owner-resolution) finds the new owner) |
| Guest processes and memory | Kept |
| Live mounts | A running move is allowed only under `remount_on_resume`: the guest keeps its mounts in the capture, the target's hold asks each provider for room, the target acquires each server at its launch and the guest mounts again at a new generation; the source's servers stay until the commit ([node/mounts.md](../node/mounts.md#eligibility)). A mount that lives on the source node alone, or any other capture policy, refuses the move before the stop |
| Toolkit mounts | Served again on the target from its own copy of the image |
| Scratch disks | A checkpoint that keeps scratch refuses the move |

## Paused transfer

A paused transfer is a handoff with plan mode `paused`. The source archives the checkpoint it
already holds and stops no guest. The target holds the closure and is sent a restore with
`activation: pause`: it restores the guest and pauses it again at once, so that the sandbox lies `paused` on a checkpoint of
its own with its archive delay armed. The move therefore needs the room of a running guest for that time, which the hold keeps
as for a running one; a node that has room only for the disk is no target. Once it is paused the sandbox holds its disk alone. A node refuses a
paused plan on a sandbox that is neither `paused` nor `archiving`.

## Lost replies and late restores

| Case | Mechanism |
|---|---|
| The commit's answer is lost | The source sends it again; the store answers by the attempt. The source runs its guest again only when the store says the commit did not apply. |
| The control store is down at the commit | The source stays stopped and sends the commit again until its deadline, then asks to abandon every second **with the guest still stopped**: the stop lasts as long as the store's outage, because the source never runs again on `refused` alone. This is a deliberate cost to availability: a running copy on each side would be two owners |
| A seal fails after the stop | The checkpoint is taken back and the guest runs on at the source; the migration ends `source_failed`. A guest that cannot be given back stays paused with its files, and its row is quarantined |
| The node crashes between the end of an archive and the guest's restart | The sandbox is left paused with no journal; a tenant's resume starts it |
| The target's restore answer is lost | `advance` reads the target's status; a run it proves is confirmed |
| A late restore reaches a target after a revert | The target's fence refuses every restore at that tenancy or below ([archive.md](archive.md#the-target-node)); a restore names its target instance, so a request for an old instance is refused |
| The source dies after the commit | The target holds the closure; the recovery continues |
| The target dies after the commit | The source keeps its copy until the sandbox runs, however long that takes; the next candidate imports it |
| The source and the target die before the sandbox runs | The checkpoint is lost with them: a handoff publishes to no origin. This is a stated limit |

## Evacuation

An evacuation moves every sandbox off one node instance. The operator closes the node's admission
with the operator drain, then calls `POST /internal/v1/evacuations` with the node, a deadline and,
where a guest that writes faster than it is copied shall rather stay than be stopped for longer, `on_timeout: abort`.

1. The API server refuses the call unless it has migration settings, knows the node, and sees it
drained by its operator. It writes the evacuation row for the instance it holds and answers `202`.

2. The admin worker that holds the tenure reads the running rows each round and the node's held fact
stream: its roster, which must be complete and fresh, and its drain progress (`open`, `draining`,
`empty`). With no complete, fresh look it starts nothing.

3. It classifies each sandbox by its state, with no default rule: `running` or `paused` is moved;
`pausing` or `archiving` is in flight; one in another operation waits; `quarantined` is a failure
with no call; idle warm stock stays.

4. It keeps at most 16 sandboxes of the node on their way, counted from the store's open
migrations and the roster, and starts the rest in ID order, each with
`source_node_id` set and the idempotency key of [contracts/identity.md](../contracts/identity.md#operations) (the instance, the
sandbox and a 60 s window).

5. A failed migration goes into the row with its reason: one entry for each sandbox, the last (at
most 1,024, with a count of those dropped). A final reason (unmovable, ended, aborted, deadline, and
not converging under `abort`) is not tried again; another is tried again after a pause that doubles
from 60 s to 600 s.

6. The row ends `completed` when the node holds only idle warm stock and reports its drain `empty`,
which needs no live placement offer and no unfinished peer handoff sourced at the node, whatever the
time; `incomplete` when every sandbox left failed for good, or at the deadline, when each sandbox
left is named with its reason; `cancelled` when the
node is no longer the instance the row names or the operator cancels it.

## Transition table

| From, command | Fence | Commitment point | After success | Process death |
|---|---|---|---|---|
| `running`, handoff pause | Plan's source; lock | The store's archive-and-assign transaction | Source `ended` + kept copy; anchor `Active` pending at tenancy + 1; target `running` after confirm | Source control during the rounds: the pause runs again from its journal (section 4, item 8). Source control before the commit: the held VM is ended; the handoff rolls back by a restore. API server: the admin worker advances after 10 s. Target: the recovery gives the next attempt. |
| `paused`, handoff pause | As above | As above | Target `paused` | As above |
| evacuation row | The node's admitted instance | Each migration's own | Row `completed` | The admin worker's next tenure holder sweeps the row; a repeated start is the same migration |
