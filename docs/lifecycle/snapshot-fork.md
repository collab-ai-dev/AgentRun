# Snapshot, fork and rollback

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The state machines of a snapshot, a fork source and its children, a rollback, and what a failed capture leaves |
| Owner area | lifecycle |
| Depends on | [lifecycle/README.md](README.md), [node/memory/capture.md](../node/memory/capture.md), [control-plane/workers.md](../control-plane/workers.md#fork-coordinator) |

## Summary

A snapshot is an online capture: the guest keeps running and keeps its data plane. A fork is one
checkpoint and N ordinary restores of it. A rollback replaces a sandbox's VM with a restore of one
of its own checkpoints.

## Snapshot and fork source

A snapshot is a fork source with no children.

| Step | Action | On failure |
|---|---|---|
| 1 | Journal a `fork_source` operation with the artifact ID and the child plan digest | — |
| 2 | Run the guest's `before_checkpoint` hook | An abort fails the capture `not_applied`, as `invalid_request` for the caller; the parent runs on. A capture that fails later is followed by [`source_resumed`](pause-resume.md#hooks-and-the-application-after-a-restore) too. A control process that dies here leaves the operation in the journal: the next one asks the hook again under its key, which the guest runs once |
| 3 | **Commit `snapshotting`** (no children) or `forking` | — |
| 4 | Capture online: detach filesystem mounts; pause the vCPUs; the VMM writes the VM state and the memory layer; the node cuts the disks ([node/disks/chains.md](../node/disks/chains.md#cut)); resume the vCPUs; reattach | [Capture failure](#capture-failure) |
| 5 | Seal: under the lock, retain the captured disk chain and read the pager's record and the network policy; with no lock, describe the blobs; under the lock again, if the row is still in the state the capture left, the node database records the artifact and a pending memory encode, then the shard **commits** `running` and the operation ([node/store.md](../node/store.md#write-path) rule 5) | A preparation that fails ends the operation `failed`; the sandbox stays `running` |
| 6 | Release the lock; run the guest's `after_restore` hook with reason `source_resumed`, for which nobody waits; encode the memory on the fork's own thread | A child that restores from the artifact waits for the encode and is refused `artifact_unavailable`, retryable, while the encode fails |

A version published with the memory of a running sandbox is captured the same way, hook included.

**In a cell the node takes a fork source and answers `202` before anything waits.** The hook may take minutes, and the
coordinator asks again every few seconds: the capture runs in the lane of captures, where no kill waits behind it and one tenant has a quarter of the places, and a
request for a source that runs or waits starts nothing. What can be told at once (no such sandbox, a state that captures nothing,
a mount that forbids it, no room on the disk) is the answer of the call. While the source waits or its hook runs, its disposition is
`indeterminate` in the phase `prepared`; from the journal on, the journal's. A refusal that no repeat changes (an aborting hook, a late
source) is kept for an hour as `not_applied` with its reason. One that passes, and every source of a process that restarted, is forgotten: the
coordinator is answered `not_found` and asks again under the same operation. A node takes 64 sources at once and refuses the next,
retryable.

The request names `not_after_ms`, up to which its caller waits. A node that has not begun by then asks its guest nothing and captures nothing
(`attempt_expired`); it looks when the source gets its place and again under the sandbox's lock.

The seal commit writes no publication intent. In a cell, the API server accepts a snapshot as a `fork` operation with no
children: it derives the artifact ID from the operation, stages the artifact with the operation, and forwards the fork source
to the owner node. The fork coordinator seals the artifact on the control store from the node's disposition, then ensures the
checkpoint's publication at its node on every pass until the artifact is `ready`; the first ensure writes the intent row, and
every later one finds it ([artifacts/publication.md](../artifacts/publication.md#the-job)). It readies the artifact from the
node's publication status. The operation's `artifact_progress` is `publishing`, then `ready` or `publication_failed`, and the
operation completes at either. A fork with `publish` is driven the same way.

The commitment point is step 5. The answer of a snapshot is final at step 5. The data plane of the
guest is held only while no session may meet it: from the detach of its filesystems to their
attach, and for a capture of memory for publication, from the freeze to the thaw. New sessions are
admitted around the hold.

## Fork

A fork is a durable control-store operation that the admin worker's fork coordinator drives
([control-plane/workers.md](../control-plane/workers.md#fork-coordinator)).

1. The API server checks `count` against the tenant's `fork_max` and the parent's shape against the
sandbox ceiling. It refuses a `spread` that needs a second node when `publish` is false, also under
`relax`: that is about a cell with too few nodes, and a checkpoint that is not published leaves its node nowhere.

2. It ranks candidates for each child and writes the operation with the plan. The plan records the
acceptance time, which every child ID derives from, and until when the parent may be captured: a pause's time for the same hook (180 s
and the hook's `hook_timeout_ms`, 600 s where none is named, and 10 s). The operation's own deadline is that much later.

3. The fork source runs on the parent's node (above).

4. The coordinator sends each child to its candidate, once the operation names the child there. Each child's ID is the fork child ID for the
candidate ([contracts/identity.md](../contracts/identity.md#how-a-sandbox-id-is-born)).

5. A child on the parent's node restores the sealed checkpoint. A child on another node restores
the published checkpoint; its restore names the parent's node as a holder, so the child reads
from the parent's node from its first read ([artifacts/remote-reads.md](../artifacts/remote-reads.md#source-classes)).

6. A child is a `restoring` row with its own ID, a restore from the artifact, then `running`. A
child is refused only by its cancel record.

7. A child has the parent's network: its restrictions, grants, inline policy, DNS servers and mode. The tenant's epoch and
ceiling are the ones that the fork's acceptance read, never the parent's. A plan that names no such authority ends the fork
`invalid_request` before a node is asked.

| Child event | Result |
|---|---|
| No node can take it at acceptance | The child is `rejected` and names no node. The fork is refused `capacity_unavailable` only when no child fits. |
| Refused, and another node may take it | It moves to its next candidate under a new ID; [the code decides](../control-plane/workers.md#fork-coordinator) |
| Unknown outcome | It stays bound to its node and is asked for again there under the same ID: a child that ran answers ready, whatever became of it since, and one that ended there is `gone` and is rejected at once. Else until the fork's child deadline (`fork_child_deadline_secs`, 600, from the seal of the parent's checkpoint). Then a pending child is rejected `attempt_expired`, and an unknown one is cancelled at its instance, which is owed the cancel as a node notice when it does not answer. |
| Its node leaves the cell | Before it was sent, it moves to its next candidate. After that it is `rejected` with `owner_unavailable`. |
| Cancelled | Terminal, `attempt_cancelled` |

The fork completes when every child is settled and, with `publish`, when its artifact is `ready` or its publication has
failed. When the publication fails, each child not yet sent goes to the parent's node where that is one of its candidates, since the
sealed copy lies there, and every other one is rejected with `publication_failed`. An artifact that is not ready at the operation's deadline counts
as a failed publication. Without `publish`, the coordinator releases the checkpoint at the parent's node once every child is settled, before it records the
completion; where the node does not answer, the release is owed to it as a node notice, and the fork completes. The control store completes a fork with an unknown
child only once that child's cancel is owed to its node. A retry with the same idempotency key
replays the operation and places nothing more. A pass sends at most `fork_child_concurrency` (32) children at once, at most 8 of
them to one node, and checks the child deadline and its lease before each. It records the children as they settle, one write at a
time, and the pass after it finds a child whose result was not recorded by its ID.

Fork idempotency has two layers: the fork operation (tenant and key) in the control store, and each
child's attempt (derived ID) on its node.

### Fork on a standalone node

A standalone node has no control store and no admin worker. Its control process drives the fork inside the request, in a
place of the starts lane:

1. It checks `count` against the tenant's `fork_max`, and refuses `publish: true` and every `spread` with
`unsupported_combination`.

2. It derives the fork's operation from the tenant and the idempotency key, and runs the fork source under that operation
(above).

3. It restores each child on this node from the sealed checkpoint, in slot order. Each child's ID derives from the tenant,
the idempotency key and the slot, and each child's restore is journaled under an operation derived the same way.

4. A child this node refuses ends the fork `failed` with the child's own code and retryability; the children already
restored stay, and the answer lists them.

There is no child deadline and no second node. A retry with the same key replays the fork source, answers every child
already restored from its journal, and restores the rest. A control process restart ends the request: the fork source and
each child recover as the transition table says, and the caller's retry with its key finishes the fork. The answer is
sandbox-lab's: `201` with `{operation_id, sandboxes}` once every child settled. A standalone node serves no operations route;
its journal keeps the fork source's operation for `lifecycle.terminal_retention_secs` (86,400), and a retry within it replays.

## Rollback

| Step | Action | On failure |
|---|---|---|
| 1 | Resolve the named checkpoint against the sandbox's compatibility; plan the restore | `not_restorable` or `capacity_unavailable`, not applied |
| 2 | Journal a `rollback` operation; **commit `rolling_back`** | — |
| 3 | Close egress; kill the running VM | A kill that leaves the VM stops the rollback; the row returns to `running` |
| 4 | Release the launch and the network; restore the checkpoint as a resume does | As resume ([pause-resume.md](pause-resume.md#local-resume)) |
| 5 | **Commit `running`** with a new execution | Recovery settles |

## Capture failure

One table settles every capture that fails at the VMM call: a pause, a fork source and a
publication that captures its source's memory. The driver classifies its failure as one of five
side-effect dispositions ([vmm/README.md](../vmm/README.md#driver-errors)):

| Driver disposition | Row | Backend ID | Operation | Checkpoint | Parent |
|---|---|---|---|---|---|
| `not_applied` | `running` | kept | ends `not_applied` with the cause's own code and retryability | not created | running |
| `still_running`, a capture that pauses and resumes (online capture), retryable cause | `running` | kept | stays `indeterminate`, reconciled within its own budget | indeterminate | running |
| `still_running`, any other case | `running` | kept | ends `not_applied` with the cause's code | not created | running |
| `gone` | `quarantined` | cleared | `indeterminate`, `operation_outcome_ambiguous`, retryable | indeterminate | stopped |
| `applied` or `indeterminate` | `quarantined` | kept | `indeterminate`, `operation_outcome_ambiguous`, retryable | indeterminate | indeterminate |

A failure with a known outcome carries its cause's code, so a refusal that can never succeed is not
reported as worth asking again. Any other failure is ambiguous, and retryable because only a retry
can settle it.

A seal whose preparation fails after the capture succeeded: an online capture's sandbox runs on and
the operation ends `failed`; a pause and a running handoff's stop take their checkpoint back, and the guest
runs on, because the VMM is ended only after the checkpoint is recorded. A guest that cannot be given back
stays paused with its files and its row is `quarantined`.

A capture that succeeded is settled by what failed after it. A failure to read the pager's record of what the guest read
costs only the hint: the checkpoint is sealed without it. A failure of the source's `after_restore` hook is reported, and the
checkpoint stands. A failure to read the pager's record of the pages the guest gave back, or of any other step that plans or
prepares the seal, settles the seal as a failed preparation (above): the operation ends `failed`, and the capture's files are
named by no row. The node's sweep removes them once they are older than `orphan_age_guard_secs` (600). Every failure after
the VMM's write settles through this path, so no row is left in a capturing state
([D-55](../decisions/register.md#deviations-from-sandbox-lab)).

## Transition table

| From, command | Fence | Commitment point | After success | Process death |
|---|---|---|---|---|
| `running`, snapshot or fork source | Lock; row state and run at the seal commit | The seal commit | `running`; artifact `sealed` | Control during capture: recovery finds `snapshotting`/`forking` with its journal; an adopted guest whose capture was in flight is gated until its launch is held again, then the capture is taken again. A fork source whose snapshot was published: with no VMM, the operation fails; with an adopted VMM, recovery resumes its vCPUs and reattaches its filesystems, then seals; a guest whose memory a pager serves fails `artifact_unavailable`, because the record of the pages it gave back at the stop went with the process that took the snapshot |
| fork operation, child | Child's derived ID; the child's cancel record | The child's `running` commit | child `running` | Coordinator: the next lease holder resumes from the recorded children |
| `running`, rollback | Lock; the checkpoint's compatibility | The `running` commit | `running` with a new execution | Control after step 3: recovery finds `rolling_back`; with no VM it restores again under the journaled operation or ends the run |

Replay: a replay of a fork source with the same digest answers the sealed artifact; another digest
answers `idempotency_conflict`. A second delivery that arrives while the capture runs finds the
operation entered and waits for its outcome.
