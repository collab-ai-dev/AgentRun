# Protection and host loss

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | Periodic protection of a running sandbox by replicas; the evidence that permits recovery after a host loss; the recovery round; recovery-point and recovery-time assumptions |
| Owner area | lifecycle |
| Depends on | [lifecycle/snapshot-fork.md](snapshot-fork.md), [control-plane/anchors.md](../control-plane/anchors.md#replica-transitions), [control-plane/workers.md](../control-plane/workers.md#replica-restores) |

## Summary

A tenant may ask for its running sandboxes to be protected. The owner node then takes an online
snapshot of each busy sandbox once a period, publishes it, and records it on the anchor as the
sandbox's replica. A replica is restored only on **positive evidence** that the old run is dead: a
newer incarnation of its node, or an operator's declaration that the node is lost. There is no node
lease, no keeper and no freeze.

## Eligibility

| Condition | Rule |
|---|---|
| Tenant policy | `replica_period_secs` set, at least 30, with archive target `object_storage` |
| Start | The API server resolves the period into every start: a create, a take, a fork child, an archived resume and a handoff's restore. A local pause and resume keep it on the row. |
| Guest profile | One whose runtime admits an archive |
| Sandbox | A sandbox with no period has no replica, and a host loss loses it |

## Rounds on the owner node

The replica loop does these steps for each protected sandbox:

1. When the node first sees the run, it writes the run's replica row, with its first round one
period later.

2. At each period it reads the CPU time of the VMM's cgroup. A guest that used less CPU since its
last capture than `replica.busy_cpu_permille` (10) thousandths of one CPU over one period costs
no round, and its next look is one period on. The use adds up over skipped periods, so a little
work in each period is captured once it reaches one period's budget. The guest's own kernel counts too.
An idle guest used 2 to 3 thousandths on a nested host, a round about every fourth period. After its work a guest reclaims
file pages for some minutes ([node/memory](../node/memory/README.md)), which on that host alone used 36 to 47 thousandths, a round
each period until the reclaim stopped ([M-376](../provenance.md)).

3. For a busy guest it counts the round in the row, then snapshots the guest as a snapshot with no
children does ([snapshot-fork.md](snapshot-fork.md#snapshot-and-fork-source)), under an
operation derived from the sandbox, its tenancy and the round ([contracts/identity.md](../contracts/identity.md#operations)). Its artifact ID is
the recovery checkpoint's derivation over the sandbox, the tenancy and that operation, which the store recomputes at the replica commit.
The capture runs no hook. Each round that is begun has a number of its own: one that a crash cut off
is finished under it, and one whose capture or publication failed is followed by the next number, since
its operation would answer the same failure again. The store takes any round later than the anchor's.

4. It marks the CPU time the VMM used when the capture ended, holds the new checkpoint, and drops
the one the round before held. It asks for the checkpoint's publication.

5. Once the publication is in the origin, it sends `replicas:commit`, object batches first. A
commit that is not answered is sent again after a backoff. `superseded` or `deleted` stops the
rounds of this tenancy.

6. When the run ends on the node (its row is `ended` or gone), it drops the checkpoints the row
holds and records the release as owed. Where a round's commit was sent and has no decoded answer,
the node sends that commit again, the same request, until it has one; only then does it send
`replicas:release`, until that is answered. A round whose commit was never sent is dropped with
its publication ([D-53](../decisions/register.md#deviations-from-sandbox-lab)).

Every due row is looked at once a second, and at once when its publication or its run ends. What the row owes decides its
bound:

| The row owes | At once |
|---|---|
| A look: an idle or paused guest, a publication under way | Any number; a pass records them in one transaction |
| A round | `replica.rounds_at_once` (2); a round holds its place until what it captured is encoded, not while its objects are sent |
| A commit or a release | 8 |

So a store that answers slowly holds no round. Among the due rounds, the one whose replica is oldest measured in its own
periods goes first. A due round waits at most `replica.start_deferral_secs` (30) while a create or a restore runs.

**What the tenant sees.** The sandbox's record carries `replicated_at_ms`, the time of its last committed replica. The node
holds these times in memory, reads them from its replica rows once at its start, and forgets one where the cell refuses a
round because the anchor went on. While the node is silent nobody can answer a record: the `503 owner_unavailable` then
carries the time that the anchor holds, from the read that looked for the owner. An idle guest takes a replica seldom, so an old
time alone does not say that something would be lost.

**The limit.** Two rounds at once that each capture and encode for 5 s are 0.4 rounds a second: 120 busy sandboxes at a
period of 300 s, or 24 at 60 s. The schedule itself adds next to nothing: 100 busy sandboxes of simulated guests at a period of
300 s had 1,100 replicas in an hour, none older than 306.5 s, and no round began a period late ([M-372](../provenance.md)). How
long a capture of real guests takes is their memory's and the store's. A node with more falls behind: nothing refuses the
protection of one more sandbox. `agentrun_replica_age_seconds` shows the oldest replica of a guest that did something since, and
`agentrun_replica_rounds_late_total` counts the rounds that began more than a period after they were due. Alert on both, and
raise `rounds_at_once` where they rise: each round stops its guest for a moment and writes its memory.

A failed snapshot or publication keeps
the last replica, and the sandbox runs on. A guest that is paused, or runs another execution, lets
the held checkpoint go. A sandbox that comes back at another tenancy counts its rounds again.

## Replica transitions on the anchor

The replica lives on the anchor, beside the owner and the tenancy. Two transitions add to the anchor
machine of [control-plane/anchors.md](../control-plane/anchors.md#replica-transitions):

| Transition | From | To | Written by |
|---|---|---|---|
| Replicate | no anchor at tenancy 0, or `Active` at the caller's owner and tenancy with nothing pending | `Active` with the round's replica; the replica before is released | The owner's replica commit |
| Release | `Active` at the caller's owner and tenancy | no anchor at tenancy 0, else `Active` without a replica | The owner, for a run it ended on its own |

A replica commit of an earlier round than the anchor holds answers `stale`; one while a resume is
pending answers `pending`; one from a withdrawn incarnation, of another owner or tenancy, or of an
archived sandbox answers `superseded`. A kill, an archive commit and a handoff settle the anchor
and release the replica's artifact.

## Evidence that permits recovery

| Evidence | Source | Permits |
|---|---|---|
| A newer incarnation of the node registered | The node's own registration after its host booted: a new instance ID | Restore of the old incarnation's replicas |
| An operator declared the node lost | An operator retires the incarnation in the control store | Restore of its replicas |
| The node is silent | Missing fact frames, failed probes | **Nothing.** A silent node's replicas wait for its return or its retirement; the lost-node reap may end its unprotected sandboxes only while it is admitted and unreachable now ([the evidence](../control-plane/workers.md#lost-node-reap)). |

The control store admits a replica restore only while the owner's incarnation is withdrawn. So the
recovery can never give a run that may still live a second owner.

## Recovery round

The admin worker's tenure holder restores the replicated sandboxes of withdrawn incarnations
([control-plane/workers.md](../control-plane/workers.md#replica-restores)):

1. Take each incarnation the registry withdrew, but for those whose list was empty a moment ago.

2. Read its replicated anchors through the store's owner index, a page of 256, after the last
sandbox the round before asked for.

3. Ask an API server to restore each (`:recover`, under the migrator credential), 16 at once and
at most 64 in a round. One that is refused (no node has room, its replica cannot be read) waits 10 s,
doubling to 600 s, and the others go on without it. One that takes longer than 5 s goes on without the call.

4. An incarnation whose read from the start finds nothing is read again after a minute while a
restore may still come back as an archive, and after 10 to 20 minutes else.

The API server runs each restore as an archived resume whose source is the replica
([archive.md](archive.md)): one task for each sandbox and replica, which a repeat and a tenant's resume join. It reads the
replica's artifact first, so a replica that cannot be read leaves the anchor as it was. Then the anchor goes to the next tenancy on
the target, pending, with the replica as what a revert puts back; at most 3 targets are asked.

A restore that no target took leaves the replica as the archive, marked `resume_wanted`: nobody paused the sandbox, so its restore
is still owed. The store lists such an archive with the replicas of the lost incarnation, and the round asks for it again. The
mark goes along with every later attempt, a tenant's resume among them, until one is confirmed or the sandbox is deleted.

## Recovery point and recovery time

| Quantity | Assumption |
|---|---|
| Recovery point | The last committed replica. A recovered sandbox loses what it did after its last committed round and its open connections. A guest busy enough for a round every period loses at most one period plus the round's capture, publication and commit time. An idle guest loses nothing it wrote, because it wrote next to nothing. |
| Intent | The sandbox's ID, policy, labels and tickets survive. Its TTL starts again at the restore. Its pending operations on the lost node do not survive: a caller's retry with its key settles them on the restored run. |
| Recovery time | The time from the evidence to the restore: the new incarnation's registration, or the operator's declaration, then at most one round of the moves (5 s), then the restore. Evidence (sandbox-lab): 2 s from the retirement of the lost incarnation to the sandbox running elsewhere at tenancy 1, the admin worker's round included (M-32). |
| Paused and replicated | A local pause drops only the node's local hold of the replica; the anchor keeps the replica. A host loss restores such a sandbox **running**, from its last replica before the pause: what it did between that round and its pause is lost. A run that ended on its own just before the host was lost, its release not yet answered, is restored from its replica too. Both are accepted: the replica is the only evidence a lost host leaves |
| Not protected | A running sandbox whose tenant names no period; a paused sandbox that was neither archived nor replicated. A host loss loses them. A lost running sandbox gets its tombstone only after its TTL passes, through the lost-node reap ([delete-expiry.md](delete-expiry.md#expiry-of-a-sandbox-on-a-lost-node)). |

Until recovery, owner resolution finds an `Active` owner that is not in the view and answers
`503 owner_unavailable`. The restored sandbox answers under its ID, with no `410`.

## Process restart, host reboot and permanent loss

| Event | Sandboxes | Node state | Recovery |
|---|---|---|---|
| Control process restart | Every sandbox survives; running guests are adopted | Committed node store rows survive | [node/restart-and-adoption.md](../node/restart-and-adoption.md) |
| Remote or network process restart | Every sandbox survives; I/O or traffic stalls until the process is back | Nothing is lost | The process's own recovery |
| Host reboot | Every sandbox on the host is dead | Sandbox state is discarded, and so is every checkpoint the node held: no file it wrote is trusted ([node/disks/roots.md](../node/disks/roots.md#data-directories)). A checkpoint whose publication is stored at the origin starts from there; one with none is lost, and a start from it answers that the artifact is unavailable. The registrations of templates, the node tag and an operator drain survive; a template's images are decoded or pulled again before its next start | The new incarnation registers; its replicas are restored elsewhere |
| Permanent host loss | Every sandbox on the host is dead | Gone | An operator retires the incarnation; its replicas are restored; archives restore on the next resume; its other anchored sandboxes get tombstones (`host_lost`) |
