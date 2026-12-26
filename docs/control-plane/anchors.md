# Anchors, the directory and owner resolution

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The anchor and its state machine, the tombstone, the handoff recovery, the replica transitions, the directory of hints and its ordering rule, and the order in which an API server or the public ingress finds a sandbox's owner |
| Owner area | control-plane |
| Depends on | [contracts/identity.md](../contracts/identity.md), [control-plane/store.md](store.md), [lifecycle/archive.md](../lifecycle/archive.md), [lifecycle/migration.md](../lifecycle/migration.md), [control-plane/facts.md](facts.md) |

## The anchor

A sandbox that never left its birth node has **no anchor**: its tenancy is 0 and its birth node's
row is the only authority. The anchor is the control-store record of a sandbox that left its birth
node, or is archived, or is deleted. Its states:

| State | Holds |
|---|---|
| `Active` | The owner instance, the tenancy, the restore specification, an optional `pending` restore (attempt operation, request operation, lease, `assigned_at`, candidate history), an optional `replica` |
| `Archived` | The ready recovery checkpoint, the node it left (`source`), and `reverted_owner` after a revert; `resume_wanted` where nobody paused the sandbox: a restore of its replica after a lost host was reverted, and is owed |
| `Deleted` | The tombstone: tenancy, reason (`killed`, `expired` or `host_lost`), the deleting operation, `written_at`. The admin worker drops it 3 days after its write. |

## Transitions

Seven transitions change an anchor, and no others. The control store runs each inside the
transaction of the call that names it, after it locks the anchor row. Each transition is a pure
function of the anchor and the command; every store backend runs the same function.

| Transition | From | To | Written by |
|---|---|---|---|
| Archive | no anchor at tenancy 0, or `Active` at the caller's owner and tenancy | `Archived` | The archive commit transaction |
| Resume | `Archived` at the expected artifact and tenancy; for a replica restore, `Active` with a replica and nothing pending, while the owner's incarnation is withdrawn | `Active` at tenancy + 1 with `pending` (for a replica restore the pending artifact is the replica, `replica_of` names the old owner, and the replica is cleared) | An archived resume; a handoff commit's assignment; a replica restore |
| Revert | `Active` with the exact pending owner, tenancy and operation | `Archived` at the same tenancy with the pending artifact (a replica restore's replica becomes the archive, with `resume_wanted`), `reverted_owner` set | A resume, a kill, or the admin worker's settler |
| Confirm | The same exact pending assignment | `Active` without `pending` | A resume (best effort), `advance`, or the settler |
| Delete | Any state the expectation names. `active` names an owner and a tenancy, whether their resume is confirmed or not; `pending` names the resume as well | `Deleted` | A kill, or the lost-node reap |
| Replicate | no anchor at tenancy 0, or `Active` at the caller's owner and tenancy with nothing pending | `Active` with the round's replica | The owner's replica commit |
| Release | `Active` at the caller's owner and tenancy | no anchor at tenancy 0, else `Active` without a replica | The owner, for a run it ended on its own |

Rules:

1. **No command is stored.** The store locks the anchor, computes the transition's result from the anchor it holds, and a result equal to it is a
replay: it writes nothing and answers the anchor with nothing replaced. The fences are checked after that test. What a replay is, from the anchor
alone: a Delete whose tombstone carries the command's non-null operation (a null operation answers `410 gone`); a Revert of an `Archived` anchor at
the same tenancy whose `reverted_owner` is the command's owner; a Confirm of an `Active` anchor at that owner and tenancy with nothing pending; a
Resume of an `Active` anchor whose owner is the target, whose tenancy is the expected one plus one, and whose pending operation and artifact match
(the lease is not compared). While a handoff recovery exists, a Resume and a Confirm conflict and a Revert is the recovery's.
A replica commit whose artifact the store already holds as this sandbox's recovery checkpoint is a replay too: it answers `committed`
and writes nothing, whatever the anchor is now. The store keeps a released recovery checkpoint's artifact record, so a late copy of a
commit settled before a release finds it.

2. The tenancy rises only on Resume, by one, and is never given twice. Overflow refuses the
transition. A revert never lowers it.

3. Confirm and revert are exact compare-and-sets on owner, tenancy and operation. They carry no
tenure fence: only the exact pending assignment can be settled.

4. A replica Resume is admitted only while the old owner's incarnation is withdrawn
([lifecycle/protection-and-host-loss.md](../lifecycle/protection-and-host-loss.md#evidence-that-permits-recovery)).

5. A transition that lets a recovery checkpoint go owes its release to every node that keeps a copy
of it, except its new owner, as a node notice in the same transaction.

6. A Delete by the lost-node reap carries the reap tenure fence, the probe freshness (at most 5 s
old at the transaction's read) and the node's admitted instance and contact time, all checked in
the transaction. The store itself runs the Delete of a sandbox that ended with a
[retired host](workers.md#retired-hosts).

### Replica transitions

Replicate and Release are the protection transitions. Their answers: a commit of an earlier round
than the anchor holds is `stale`; one while a resume is pending is `pending`; one from a withdrawn
incarnation, of another owner or tenancy, or of an archived sandbox is `superseded`. A kill, an
archive commit and a handoff settle the anchor and release the replica's artifact.

### Handoff recovery

A handoff commit writes, in the transaction of its archive and its Resume, a **handoff recovery**
row: the commit, the attempts given, the candidate list, the plan every attempt replays, and the
source's stop time. The row changes only in a transaction that changes its anchor. A revert keeps
it; a confirmation, an exhaustion and a delete remove it and end the migration's operation with
where the sandbox is. **A confirmation on the source is a failed migration**: `target_failed`, with `running_on_source` or `paused_on_source` and no target.

The store holds every driver to the same rules, so two that act at once give no node a second attempt:

| Rule | Detail |
|---|---|
| Attempts | At most `retry_attempts`, within `retry_window_secs` of the commit |
| A node | Gets one attempt; an operation ID names one attempt |
| The last attempt | Is the source's while the source's incarnation is admitted: it holds the files. A driver that knows that the source takes nothing says so (`source_closed`), and then another node may have it |
| Exhaustion | Is refused `409 lifecycle_conflict` while attempts and time are left |

## The directory

The directory says where a sandbox runs. It holds **hints only**: `running`, `paused` and
`restoring` entries. A sandbox that ends or moves away is a **removal**, never a terminal entry.
An idle warm sandbox has an entry that routing, listing and reading skip.

### Ordering

Every copy of an owner is ordered by one rule over `(tenancy, owner, seq)`:

1. A higher tenancy is newer.

2. At equal tenancy, a different owner is a conflict: a defect; the reader goes to the anchor.

3. At equal tenancy and owner, a higher `seq` (roster sequence) is newer.

A publish replaces only an older copy. A removal also wins a tie, so it is never lost to the publish
it undoes. Sequences of two nodes are never compared.

### Writers

| Writer | What it writes |
|---|---|
| The replica that served a request | Its local view at once, then the directory writer |
| The directory writer | Redis, from a queue that keeps the newest change per sandbox ([below](#the-directory-writer)). No request waits for it. |
| Each replica's fact plane | Roster changes of every node it follows, removals first: its local view in one batch, then the directory writer |
| Each replica's directory keeper | The renewal of what the rosters hold, and the removal of what they do not |

A node's credential proves its node ID, not its claims. So a consumer publishes a tenancy-zero
entry only when the ID bears the node's bound tag; it counts every other one in
`agentrun_directory_foreign_tag_total`. It publishes a restored entry when the local view already
holds that run, or after the anchor names that node at that tenancy. Runs that wait for their anchor
are queued once each, at most 4,096; a node with more is read again from its roster later. At most
8 anchors are read at a time, and the pause between attempts grows from 1 s to 60 s while the store
gives no answer. `agentrun_roster_claims_total` counts what the anchors said.

A removal names the sequence `u64::MAX`, so it also removes a copy that another replica wrote later
from an answer of the same run.

**The keeper** walks the 256 top tables of the local view in one third of `directory_ttl_secs`, a
quarter of a step to either side. It judges each row by the live roster of the row's owner:

- the roster holds the run at that tenancy: the row is published to Redis again, which renews its
  life there;
- the roster does not hold it, and stands at or after the row's sequence: the row is removed;
- the owner is no node of the node table: the row leaves the local view only, because another
  replica may still call that node;
- the roster is not known or its stream is lost: the row stays as it is.

So a sandbox that nobody asks for stays in Redis, and an emptied Redis is full again after one
walk. A node's first roster in a process goes to the local view only; the keeper spreads its rows
over the walk.

The same read finds the runs that their sandboxes have left ([Obsolete runs](#obsolete-runs)). It is
one read of one anchor, never a batch and never a cached answer, made after the roster showed the run.

### The directory writer

The writer sends what waits as soon as something waits: at most `directory_batch_max` (512) changes,
oldest first, in rounds of 256. A round is one round trip, and each change in it has its own answer.

- A change that Redis refuses, for example because its key holds another type, is counted and given
  up. It holds up no other change.
- Where Redis does not answer, the rounds without an answer wait again at the age they had, and the
  writer tries again after 10 ms, doubling to 1 s. A change that came meanwhile for the same sandbox
  stays, unless the returned one is newer.
- Past `directory_pending_max` (16384) the oldest change is dropped.
- A process that stops goes on sending for at most 2 s.

`agentrun_directory_changes_total` counts what came of each change, and `agentrun_directory_pending`
says how many wait.

### Redis form

A key per sandbox, `{prefix}:sandbox:{sandbox_id}`, holds the owner instance, the data-plane
address, the state, `warm` (`idle` or `taken`) and the version `(tenancy, owner instance, seq)`.
One Lua script publishes and one removes, each on one key. The scripts compare tenancy and sequence
as 20-digit zero-padded strings, because a Lua number is exact only to 2^53. A script answers `1`
for a write, `0` for none and `-1` for another owner at the same tenancy. Every key expires
`directory_ttl_secs` (3600) after the publish that last wrote or matched it; an expired key costs
one owner question per replica.

### Local view

Each replica keeps the directory in a tree two levels deep of 256-pointer tables, each node behind
a reference count. The last two bytes of the ID's number are the path: they are random in every ID,
so nothing is hashed. A leaf is an array sorted by the whole sandbox ID and found by binary search.
A row takes 56 bytes: the ID, the tenancy, the sequence, the state, and the place of its owner in a
table of owners, where the node, its incarnation and its address are kept once for all its rows.

A batch of changes is sorted by path and published once. It copies the top table, and each table and
leaf it changes once. A change that loses by the version rule copies nothing. Readers take a
snapshot without a lock, and a lookup allocates nothing. An incarnation that ends takes all its rows
in one pass, and its place is used again. `agentrun_directory_entries` and
`agentrun_directory_owners` count both.

A replica without Redis has no second copy: its view is its whole directory.

## Owner resolution

An API server turns a sandbox ID into an owner in this order:

1. Check the tenant in the ID against the caller. A mismatch answers `404`.

2. Look in the local view. A routable entry whose node is in the node table is the candidate. An
entry whose node is not leaves the local view, and only that, because this replica may be behind.

3. Look in the Redis directory. A routable entry whose node is in the node table is the candidate and
enters the local view. One whose node is not is not kept. A Redis error falls through.

The candidate of step 2 or 3 is a hint, and it is not checked first: its node gets the verb itself,
with the verb's own deadline, and judges whether it holds the run. A verb with a good hint is one
call. Only a verb whose body is built from the owner's record reads that record before it. Where the
node disowns the run, or received nothing, resolution goes on past the hints, once, and the second
answer stands. Every other refusal of the hinted node is the answer: the verb may have run there, so
no second node may get it.

4. Ask the node that the tag names: `GET /internal/v1/sandboxes/{id}`, bounded by
`tag_question_timeout_ms` (200), because this is a guess. A run that the node holds is the owner and
is published. A node that a hint named is not asked again: its word stands.
A tag of a registered node that this replica's configuration does not admit counts as a node that is
unavailable. For a tag that no registered node bears, the ID's time hint is compared with the start
of the newest read of [the node table](api-servers.md#the-node-table), less
`placement.clock_skew_allowance_ms`. An older ID reads no registry: a node registers before it mints
an ID, so the node of that ID has left. A younger ID asks for a registry read, at most one a second
for the whole replica, and is answered `503` where the table is still older than the ID. An ID with
no time hint is older than a table that was read in the last 10 s, and younger than any other. A
sandbox found absent this way is remembered for 1 s (4,096 of them).

5. Read the anchor. Where there is none, only the node of step 4 can hold the run, so its answer is no
guess any more: one that it still owes is waited for, up to 1 s from the question. Where that late
answer disowns the run, the anchor is read once more, since a run is anchored before it leaves its node.

Steps 4 and 5 run once at a time per replica, per sandbox and node tried before them (singleflight).

| Outcome | Answer |
|---|---|
| The tag node holds the run | The owner |
| The tag node's ended row says the sandbox ended there, whichever incarnation answers | `410 gone`; no anchor is read |
| A node answers as a later incarnation than the table names: the table is behind | `503 owner_unavailable` |
| No anchor; the tag node said "not held", or the tag names no node and the ID is older than the node table | `404 not_found` |
| No anchor; the tag node is unavailable or not admitted by this replica | `503 owner_unavailable` |
| The tag names no node and the ID is younger than the node table; no anchor is read | `503 owner_unavailable` |
| The node table is not loaded | `503 owner_unavailable` |
| `Active`, owner not in the table, or silent | `503 owner_unavailable` |
| `Active`, and that very incarnation of the owner says "not held" after the anchor was read | `404 not_found`: the run is over and its tombstone was not written |
| `Active` with a pending restore | `503 restoring`; the reader changes nothing |
| `Archived` | The archived record; an operation that needs a running guest answers `409 explicit_resume_required` |
| `Deleted` | `410 gone` |

"The ID is older than the node table" reads the ID's time hint: this is the one place a decision
reads a time hint, and it chooses only between `404` and `503`, never a terminal state.

`404` and `410` tell a client to forget its sandbox, so they need a proof: a decoded answer of a
node, or the anchor. Each `503 owner_unavailable` is counted by its reason
(`agentrun_api_owner_unavailable_total`).

If the owner says "not held", the API server drops the hint from the view and from Redis by
version. Only a node's control API can say "not held": a decoded `not_found`, the `ended` row of a
run that moved away, or a record of another node or of an earlier incarnation. A body that does not
decode is an unavailable node. An owner
ingress `not_here` is a data-plane hint: it makes resolution ask the control API, and a control API
that still holds the sandbox answers `503`.

### The public ingress

The public ingress asks in this order: its route cache, the node that the tag names in its node
table, then an API server's owner lookup. It keeps an API refusal for a short time: 60 s for `gone`,
2 s for absent or archived ([control-plane/ingress.md](ingress.md)).

## Obsolete runs

A run that a node holds at a tenancy the anchor has passed is **obsolete**. Its cleanup needs
positive evidence and the exact run ([lifecycle/archive.md](../lifecycle/archive.md#obsolete-runs)).

## Invariants

1. A tag is a hint; it never decides an owner.

2. A sandbox that is not on its tag's node has an anchor: every birth mints the ID for its node, and
the only move writes the anchor first.

3. A tenancy rises only on a Resume write, by one, and is never given twice.

4. The anchor names a sandbox's next owner before any node restores it.

5. The directory holds hints only, never a terminal state; a removal wins a tie.

6. A reader of a pending restore never fences and never writes the anchor.

7. Only a node's control API, by a decoded answer, or the anchor can make a sandbox absent.
