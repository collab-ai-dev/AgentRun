# Sandbox lifecycle

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The node states of a sandbox, the run, the rules every transition keeps, the transition template, and the map of the state machines |
| Owner area | lifecycle |
| Depends on | [contracts/identity.md](../contracts/identity.md), [node/control-process.md](../node/control-process.md), [node/store.md](../node/store.md), [control-plane/anchors.md](../control-plane/anchors.md) |

## Two authorities

A sandbox has two records, and each has one writer:

| Record | Writer | Says |
|---|---|---|
| The **sandbox row** in the node store | The control process of the node that holds the sandbox | What the sandbox is on this node: its state, its run, its checkpoint, its charge |
| The **anchor** in the control store | The control store, inside the transaction of the call that changes it | Who owns the sandbox once it has left its birth node, or that it is archived or deleted |

A sandbox that never left its birth node has no anchor. Its node row is the only authority. The
anchor's state machine is on [control-plane/anchors.md](../control-plane/anchors.md). This
directory holds the node row's state machine and every operation that changes either record.

## Node states

| State | Meaning | Holds a VM | Charge held |
|---|---|---|---|
| `creating` | A boot is starting | Maybe | Full |
| `restoring` | A start from an artifact: a create by restore, an archived restore, a fork child, a handoff target | Maybe | Full |
| `warm` | Idle warm stock: ready, isolated, waiting for a take. Never listed, routed or expired. | Yes | Full |
| `running` | A guest the node vouches for | Yes | Full |
| `snapshotting` | An online capture with no children | Yes | Full |
| `forking` | An online capture with children | Yes | Full |
| `pausing` | A pause capture | Yes, until the VMM has the kill signal | Full |
| `paused` | A sealed checkpoint on this node. No VM, except the held VM of a running handoff. | No (held VM excepted) | Disk only |
| `archiving` | An archive commit may have been sent | No | Disk only |
| `resuming` | A restore of this sandbox's own checkpoint: a local resume or a rollback's restore | Maybe | Full |
| `rolling_back` | A rollback is replacing the VM | Yes | Full |
| `killing` | A kill is ending the run | Yes, until the VMM has the kill signal | Full |
| `quarantined` | The node cannot prove that no VM runs under the row | Unknown | Full |
| `ended` | No run is here. The row keeps the end reason. | No | None |

**Stored and wire names.** The pages say the short names; the node store's `state` column and the node-control schema
(`NodeSandboxLifecycle`) carry the wire names. They differ in three states only: `restoring` is `creating_from_artifact`,
`paused` is `paused_local_ready`, `ended` is `terminal_local`. Every other state has one name. A partial index or a query
names the wire literal.

"Charge held" is what the row costs the capacity ledger ([node/admission-and-capacity.md](../node/admission-and-capacity.md#the-capacity-ledger)).
A row that gives up charge while its VMM still exits keeps that charge on the VMM until the exit
([Physical release](#logical-completion-and-physical-release)).

A paused row has no deadline: the TTL bounds running time only ([delete-expiry.md](delete-expiry.md#ttl)).

### Commands each state accepts

| State | Accepts | Every other command answers |
|---|---|---|
| `creating`, `restoring` | kill (cancels the attempt), cancel-create, get | `409 lifecycle_conflict` |
| `warm` | take, warm-kill, kill, probe; a frozen build's pause | `409` |
| `running` | resume (answers the record; `409` where it asks to restart the application), pause, snapshot, fork, rollback, kill, touch, patch, resize, environment update, application restart, publication, protection round | `409` while a configuration or application delivery is unfinished |
| `snapshotting`, `forking`, `pausing`, `resuming`, `rolling_back` | kill | `409` |
| `paused` | local resume, kill, patch, pause (answers the record; an archived pause starts the archive), handoff | `409` |
| `archiving` | local resume (settles the commit first), kill | `409` |
| `killing` | kill (finishes it) | `409` |
| `quarantined` | kill, get | `409` |
| `ended` | delete of the row, get | `404` for a command on a run |

## The run

A run is one VM life of a sandbox, named by its tenancy and its execution
([contracts/identity.md](../contracts/identity.md#identity-table)). The execution changes on create,
local resume, rollback and restore. The tenancy changes only on an archived resume's anchor write.
A command that names a run (an internal call) and finds another run is refused `stale_run`. A
public request never names a run.

The **execution generation** is a node-local count of starts of a row. It fences the owner lease
of the VMM, the guest agent connection and device memberships. It never leaves the node.

## Rules every transition keeps

1. **Journal before effect.** A mutation writes its operation record, with its semantic digest and
the state it moves to, in one transaction of the sandbox's shard, before its first side effect.
A crash then leaves a record that recovery finishes or fails ([node/restart-and-adoption.md](../node/restart-and-adoption.md)).

2. **Nothing durable before admission.** A start writes no row, no network record and no
reservation before it is planned and admitted. A refusal before admission leaves nothing to
unwind.

3. **One lock per sandbox.** Every mutation takes the sandbox's one exclusive lock. Its access (`mutate`, `beside`, `kill` or `recovery`) decides
what the recovery gate refuses: `recovery` always passes, `kill` passes once the node holds the VM, and `mutate` and `beside` are also refused while a kill is
unrecorded. A kill cancels a running create or restore before it takes the lock; it **waits** for a pause or a capture, which hold the lock
across the VMM's checkpoint and release it after the seal (so a kill may land between the seal and the commit, which then finds the row gone).
It waits for none of what such an operation itself waits for before its guest stops, which can take from seconds to 600 s: the guest's
hook, and of a move the fetch of the chains it lies over, the encode of each round and the target's fetch of it. A kill cuts these waits
short, the operation ends with its guest running, and the kill goes on. The exit of the VMM cuts a move's waits short in the same way,
so the run ends at once and not after the rounds. The owner's other verbs wait, with one exception: a move **lends** its lock
while its rounds run, and a touch, a patch and an update of the network policy (`beside`), which change the row alone and never the
VM, run then, one at a time. The move takes the lock back whole after the rounds and reads the row again, so what they changed is in
the row of the stop.

4. **RAII guards.** A reservation, an admitted row, a launch plan, a network slot, a pager and a
worker are each a guard. A guard that drops gives back what it holds. A start keeps them only
by one consuming handover when a VM may exist.

5. **Keep a VM that may exist.** Once a VM may exist, the node keeps it by default. It unwinds the
VM only by a proven kill, and quarantines the row when the kill cannot be proven.

6. **Only a sandbox's own evidence quarantines it.** Quarantine has one exit, a kill. A condition
that a retry or an operator can change never causes it.

7. **Final answers.** A request's answer is final when it is given. No success answers while its
work still runs, except an operation that answers `202` and is observed as an operation.

8. **Idempotency.** A mutation with an operation answers a replay with the same digest from its
record, and a replay with another digest with `idempotency_conflict`. The record is the node's,
so no replay needs a store read on a hot path.

9. **No storage on a hot path.** A create, a take, a restore, a local pause and a local resume
commit only to the node store. The control store is written only off these paths: an archive, a handoff, an archived
resume, a fork (a durable operation), a protection round's replica commit, a template or toolkit operation, and a tombstone.

## The transition template

Each operation page states each transition with these fields:

| Field | Content |
|---|---|
| From, command | The current state and the accepted command |
| Preconditions | Authorization and identity checks, in order |
| Fence | The fence compared, and where |
| Side effects | Ordered |
| Commitment point | The write after which the outcome is decided |
| After success | The state, the answer |
| After a partial failure | The state for each failing step |
| Cancellation | Before and after the commitment point |
| Replay | Exact replay and conflicting replay answers |
| Process death | The recovery of a death of each involved process |
| Release | When each resource goes back |

## Logical completion and physical release

An operation completes logically at its commitment point. Physical release follows later and never
changes the answer:

| Resource | Released when |
|---|---|
| CPU and memory charge of an ended run | The VMM process has exited (its process descriptor reports the exit) |
| The launch (devices, cgroup leaf, run directory) | A release worker, after the exit |
| The network slot | After the VMM exit; the slot then cools ([node/network/topology.md](../node/network/topology.md#slots)) |
| A checkpoint's files | When no row, hold, pin, publication or device names them |
| An origin object | When the collector's fenced delete lands ([artifacts/collection.md](../artifacts/collection.md)) |

## State machines

| Page | Operations |
|---|---|
| [create.md](create.md) | Create by boot, create by restore, warm stock build, take, cancel of a create, dedup across a restart |
| [pause-resume.md](pause-resume.md) | Local pause, own pause, local resume, traffic resume, touch, idle pause |
| [archive.md](archive.md) | Archived pause, archive commit, kept copy, archived resume, pending restores, obsolete runs |
| [snapshot-fork.md](snapshot-fork.md) | Snapshot, fork source, fork children, rollback, publication of a template from a sandbox |
| [delete-expiry.md](delete-expiry.md) | Kill, delete, TTL expiry, quarantine, a VMM that exits |
| [resize.md](resize.md) | Resize of vCPUs and memory, and of the writable disk |
| [migration.md](migration.md) | Archive drain, paused transfer, running migration, evacuation |
| [protection-and-host-loss.md](protection-and-host-loss.md) | Periodic protection (replicas), host-loss recovery |
| [failure-matrix.md](failure-matrix.md) | Every process failure, a host reboot and partitions, against every state |
