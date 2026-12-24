# The admin worker

| Field | Value |
|---|---|
| Status | Normative. Proposed target design; no implementation exists. |
| Scope | `agentrun-admin`: its loops, the cell tenure, operation reconciliation and the coordinators (the fork coordinator among them), the master round (contact and deadlines, template targets, tombstone pruning, quota, the lost-node reap, the pending-resume settler, node notices, replica restores, the handoff round, the evacuation sweep), the warm controller, invariants, failures and settings |
| Owner area | control-plane |
| Depends on | [control-plane/store.md](store.md), [control-plane/facts.md](facts.md), [lifecycle/protection-and-host-loss.md](../lifecycle/protection-and-host-loss.md), [lifecycle/migration.md](../lifecycle/migration.md) |

## Loops

| Loop | Runs on | Period | Work |
|---|---|---|---|
| Tenure renewal | Every replica | `lease_ttl_secs` / 3 (5 s) | Claims or renews the cell's reap lease; its only call is the claim |
| Operation reconciliation | Every replica | `interval_secs` (5) | Ends the operations past their deadline and refreshes the set of open ones |
| Passes | Every replica | When one is due | Looks each second for operations accepted meanwhile, and runs a pass of each coordinated operation that is due, 32 at a time, each under its own lease |
| Master round | The tenure holder only | `interval_secs` (5) | Below |
| Warm controller | The tenure holder only | `warm_interval_secs` (10) | Plans and acts on warm stock through the API server |

No loop waits on another. Every store call and every node call that reads or dispatches has a deadline of `call_timeout_secs` (10); a node call that waits
on a VM start (a fork child's materialize) has `start_timeout_secs` (120). A call that runs out of time is a transport failure; the next pass asks again.

## Cell tenure

The tenure is a lease in the control store (the `tenures` row `cell`). Each replica claims it every third of its lifetime; the store answers the holder, a monotonic
**fence**, `lease_until` and `observer_resumed_at`. A replica refuses a lease whose remaining time at the claim's send differs from the asked TTL by more than 2 s, beside the time the
answer took: a store that answers late is slow, not skewed. The held lease counts from the send, so it ends before the store's; a failed claim
keeps the held tenure only until its lease runs out; the master round acts only while `lease_until` is in the future; a takeover with a higher fence rebuilds
the fact plane. **The fence travels on every write the tenure makes**: the store checks it in the tombstone transaction, Redis in the quota script and the
deadline mirror, so an old holder that wakes from a pause is refused by comparison.

## Operation reconciliation

Each round first ends the operations past their deadline, read by their deadline (at most 4 pages of 256, 16 ended at once). It then reads what changed in the node registry since the last round (the node watch; all of it once, at the start) and goes on with
its sweep of the open operations of the four coordinated kinds, at most 16 pages of 1,024. A part of the round that fails holds up no other part. Beside
the rounds, each process reads the operations accepted since it last looked, once a second and only behind the horizon that the last read answered,
which is an empty index scan where nothing was accepted.

**Which operation is due is apart from how many run.** A process keeps the open operations in memory with the time of their next pass:

| The last pass | The next one |
|---|---|
| None yet, or it moved the operation on | At once |
| A node works on it | After 1, 2, 4, then 5 s |
| A peer did not answer, or the pass failed | After 5 s, doubling to 60 s, and up to a quarter more |
| Another worker holds the lease | When that lease runs out |

No wait goes past the operation's deadline or its children's. At most 32 passes run at once, and a place that a pass gives back is taken at once, so an operation
that waits for its node takes no place. The kinds take turns, one kind leaves 8 places to the others, and inside a kind the tenants take turns: neither a crowd of
publications nor one tenant's thousand builds keeps a fork from its pass. Each process orders equal operations its own way, so two replicas start at different ends.

**Every operation has a deadline**, which the API server writes at acceptance. The round ends what nobody coordinates; a pass ends what it coordinates, under its lease, and
the round is the last resort a minute later. The end of a fork owes the cancel of each child with an unknown outcome first.

| Kind | Deadline after its acceptance | Ends it | Code |
|---|---|---|---|
| `pause` | `pause_operation_ttl_secs` | The round | `operation_outcome_ambiguous` |
| `migrate` | The migration's own | The round | `operation_outcome_ambiguous` |
| `fork` | The child deadline and a publication's time | The pass | Each child's own, or `attempt_expired` |
| `template_prepare` | The start's time and a publication's time | The pass | `attempt_expired` |
| `template_publish` | A publication's time | The pass | `operation_outcome_ambiguous`: the node may have finished |
| `toolkit_build` | The build's deadline and a publication's time | The pass | `attempt_expired`; the store fails the toolkit in the same write |

| Kind | Driver | What a pass does |
|---|---|---|
| `fork` | Coordinator | [The fork coordinator](#fork-coordinator) |
| `template_prepare` | Coordinator | Asks the node to build a startup checkpoint, then seals, publishes, readies and records it. A coordinator-driven publication runs so: the API server staged the artifact with the operation; the worker asks the node `PUT /internal/v1/artifacts/{id}/publication {operation_id, fence}` and reads its status until the node answers its manifest, chains, object digests and durable location; it then seals and readies the artifact on the store itself (indexing object lists over 4,096 first) |
| `template_publish` | Coordinator | Records a published version and, if asked, its source's memory |
| `toolkit_build` | Coordinator | Reads the build's result from the node its plan names and settles the toolkit and its operation in **one** store write: `ready` completes the operation under its lease, and an operation that fails fails its toolkit. A node that keeps no result of a build whose source the plan keeps sealed under a key the worker holds is sent the build again, until the build's deadline; otherwise a node that keeps no result 30 s past the start fails it |
| `pause` | Node | None |
| `migrate` | Node | None; the store refuses to fail one whose handoff has committed; the handoff round steps it |

**Nothing re-sends an accepted node-driven operation.** An archived pause's operation is written before the API server forwards the pause, and
answered `202` once the node journals it; if that API server dies before the node received it, the operation stays open until its deadline. **The
only re-drive is the client's retry with the same idempotency key**: the operation ID derives from the key, a terminal operation answers at once, and
a non-terminal one forwards the pause again, which the node journals once however often it comes. A migration's same-key repeat starts its driver
again while the handoff has not committed and no driver runs; after the commit only `advance` steps it. Every mutation carries a key: the E2B
facade mints one for each native mutation it makes ([D-11](../decisions/register.md#deviations-from-sandbox-lab)). The evacuation keys each start per 60 s window and does not start again a migration still running.

An **operation lease** fences every side effect of one pass: the pass renews it every third of `lease_ttl_secs` beside its work, and after a renewal without an answer again
after 0.5, 1 and 2 s. The holder counts its TTL from the send, on its monotonic clock, and compares no clock with the store's. While a renewal is unanswered, or once the TTL ran out, the pass sends
nothing new, but it still writes down the result of what it sent: the store checks the holder and the fence, and refuses the write after the lease passed. Once the store names another holder or
fence, the pass sends and writes nothing more. **A pass never repeats a side effect only because time
passed**: each node call is idempotent under the operation's ID or fence.

### Fork coordinator

The API server that accepts a fork asks the parent's node for the capture as soon as the store holds the operation, so the guest's checkpoint does not wait for a worker's round. The worker asks for
the same capture under the same operation, which is what stands when the API server's call was lost.

The pass that asks the parent's node for the capture looks again for its seal for about two seconds. It then sends the children still owed, at most `fork_child_concurrency` (32) at once and
at most 8 of them to one node, and the next one as soon as one ends. The first ones are named in the store in one write before any is sent; after that one write runs at a time and
takes along what settled while the last one ran, so the writes of a fork follow its duration and not its children. A store that does not answer is asked again, and no running call is dropped for it.

A child carries the nodes the placement owner ranked for it, best first; candidates that left the cell are dropped before it is sent. The parent's
node is last on every list that lacks it, for the checkpoint lies there and the child can start from it unpublished; a `spread` that says `reject` keeps to the planned nodes. **The code of a refusal says what follows**, not its `retryable` flag:

| The refusal | The child |
|---|---|
| No room, a class or format the node does not serve, a copy or a token it does not have | Spends the head of its list and takes another child ID ([contracts/identity.md](../contracts/identity.md#operations)) on the next node, or is rejected with none left |
| `lifecycle_conflict`, `owner_unavailable`, `restoring`, an ambiguous outcome, `internal`, or no structured answer | Stays bound to its node and is asked for again there, under the same ID, after 1, 2, then 5 s: the node answers the first result |
| The request, the tenant or the attempt is refused | Is rejected |

A child that was sent before, or that failed instead of being refused, is cancelled at its node before it moves, so no slot gets two sandboxes. A child with an unknown outcome ends `owner_unavailable` once its node's
incarnation is withdrawn, whose guests are gone with it; a node that is only silent keeps it. The deadlines are looked at first in every pass, whatever the parent's node answers: past the
fork's child deadline (`fork_child_deadline_secs`, 600, never shorter than `start_timeout_secs`) a child that was never sent is rejected `attempt_expired`, and an
unknown one is cancelled at its node (an ended child is rejected, a ready one counts as ready, a node that does not answer is owed the cancel as a node notice). The
fork then completes. [lifecycle/snapshot-fork.md](../lifecycle/snapshot-fork.md#fork) holds the states.

## Master round

The tenure holder, each round, in order:

1. **Adopt.** On takeover, dial every admitted node's fact stream ([control-plane/facts.md](facts.md)).

2. **Contact and deadlines.** Write the nodes' last contacts to the store, up to 1,024 in one transaction, and each node's sandbox expiry rows to the Redis deadline
mirror, at most once per snapshot interval (30 s).

3. **Template targets.** Read the store's template generation; read the distributed set again when it moved and at least every 30 s; read the pushed toolkits
every round; push the set, the toolkits and the tools images to each node in view whose accepted set differs. A node that joins is told in the round that sees it.

4. **Prune.** Every `tombstone_prune_interval_secs` (600), ask the store to drop what it kept long enough
([control-plane/store.md](store.md#retention)): the tombstones written more than `tombstone_retention_secs` (3 days) ago, and every other kind of
row past its own retention. A pass drops at most 1,024 rows of a kind; while one leaves more, another follows, at most 16. A request for a
dropped sandbox answers `404`.

5. **Quota.** Every 30 s ([control-plane/facts.md](facts.md#quota-reconciliation)).

6. **Reap** ([Lost-node reap](#lost-node-reap)).

7. **Settle** pending archived resumes ([Pending-resume settler](#pending-resume-settler)).

8. **Notices** ([Node notices](#node-notices)). A round goes on where the last one stopped: notices that nobody answers delay the others by a round and hide none.

9. **Replicas** ([Replica restores](#replica-restores)).

10. **Handoffs** and **evacuations** ([Handoff round](#handoff-round), [Evacuation sweep](#evacuation-sweep)).

### Lost-node reap

**A node that stops answering is suspected, never declared dead.** A sandbox on it gets an `expired` tombstone only when all five hold:

| # | Criterion |
|---|---|
| 1 | The node has been silent for `evict_after_secs` since the later of its last contact and `observer_resumed_at` |
| 2 | The sandbox's bucketed expiry plus the snapshot interval has passed. A sandbox with no expiry never passes: a paused sandbox, idle warm stock, and a sandbox its node may pause on its own (its node states no expiry for it) |
| 3 | A fresh probe on the held stream found the node unreachable; no stream is not evidence |
| 4 | Fewer than 30 % of admitted nodes failed their probes, once at least 4 failed |
| 5 | This round has written fewer than 64 tombstones |

A node is a suspect when this worker heard nothing from it and the store, asked once for all of them, knows no later contact another worker wrote.
Every suspect is probed before the first tombstone (the ratio check is a barrier); a node that answers gets a fenced contact write and its reap stops for the round; a
deadline row that cannot be read is no authority to reap; the tombstone expects no anchor, or a confirmed `Active` anchor at the node and the row's tenancy. The store
checks again, inside its transaction: the tenure is current, the probe at most 5 s old at the time the transaction reads, the incarnation still admitted, and
`last_contact_at` the value the decision saw.

### Pending-resume settler

A pending anchor whose resume nobody finished: read pending anchors 256 at a time; skip an attempt younger than 10 s, and one of a move whose handoff is not finished: its
[handoff round](#handoff-round) settles it. While that list cannot be read, no attempt is settled. Ask each target's `restore-status`, 16 at a time, and decide by the rule
that a resume uses ([lifecycle/archive.md](../lifecycle/archive.md#settling-a-pending-restore)): confirm a run that the target reports restored, or that a roster or the
mirrored deadlines showed past its start; revert a failed attempt; fence one that the target does not know, and revert once it is fenced; pass over a target that is lost.

A target is lost when the registry withdrew it, when this round's probe found it unreachable, or when it is silent to this worker: its stream went stale and a question
stayed unanswered, or it has no stream here and left three questions in a row over 10 s unanswered. A lost target to whose run the [directory](anchors.md#the-directory) already led callers is waited for: what the run did since is only there. Where so many nodes are silent that the reap would stop (criterion 4),
the worker itself is taken for cut off and passes nobody over for silence. Confirm and revert are exact compare-and-sets on owner, tenancy and operation.

### Node notices

What the store holds owed to nodes (the release of a kept copy; the cancel of a fork child): read 256 at a time in the order of their numbers, each round from the first (a notice may commit after one with a higher number); send 16 at a time (a release to the newest admitted
incarnation of its node, a cancel to the exact incarnation it names); forget each one answered, and each cancel whose incarnation is no longer admitted; keep the rest for the
next round. The worker forgets what it delivered, not only a number, so an answer that arrives late removes no other notice. Both answers are idempotent on the node.

### Replica restores

A replicated sandbox's anchor holds its latest replica. The holder restores the replicated sandboxes whose owner's incarnation is **withdrawn**: it reads them through the
store's owner index (pages of 256), asks an API server to restore each (`POST /internal/v1/sandboxes/{id}:recover`, migrator token), 16 at once and 64 a round; the store
admits such an archived resume only while the owner's incarnation is withdrawn, so this round can never give a run a second owner. A node that is only silent is not withdrawn.

### Handoff round

For each handoff whose recovery is unfinished and whose current attempt has waited 10 s, ask an API server to `advance` the migration
(`POST /internal/v1/migrations/{id}:advance`): the API server holds what placing a restore needs, so the admin worker decides nothing about where a sandbox goes.
The 10 s count from when the store assigned the attempt, or from when this worker last had it advanced. A recovery with no attempt under way is advanced at once: its guest
is stopped everywhere.

### Evacuation sweep

What is on its way is read from the store (the open migrations, and the unfinished handoffs, every page of both) and from the
node's roster, never from the memory of the process: a new tenure holder goes on where the last one stopped. For each running
evacuation, eight nodes at a time, with the node's complete and fresh roster and its drain flag:

1. A row whose incarnation is not the node's admitted one ends `cancelled`.

2. A draining node that holds nothing but idle warm stock ends the row `completed`, also as its deadline passes, unless an
unfinished handoff left there: the node still serves its checkpoint. A page of handoffs that was not read counts as one.

3. A row past its deadline ends `incomplete`, and names each sandbox that is left: with the reason its last move failed for, else `deadline`.

4. With no complete, fresh look at the node, or with its open migrations unread, nothing starts.

5. A node that shows open admission has nothing started, and the row says since when, until the admission is closed again.

6. Each sandbox has one rule by state: running or paused is moved; pausing or archiving is in flight; another operation waits; quarantined is a failure with no call; idle stock
stays.

7. A move that failed for a final reason (unmovable, ended, aborted, deadline, and not converging where the evacuation asks for
`abort`) is not tried again; another is tried again after a pause that doubles from 60 s to 600 s. The row keeps one failure for
each sandbox, the last.

8. At most 16 sandboxes of the node are on their way; the rest start in ID order, each request's idempotency key naming the incarnation, the sandbox and the 60 s window.

The row is written when it changes, and else every 30 s as a sign of life.

The row only goes forward: the store takes no look older than the one it holds, never lowers the count of migrations
started, and refuses a write to a row that ended.

The row only goes forward: the store takes no look older than the one it holds, never lowers the count of migrations
started, and refuses a write to a row that ended.

## Warm controller

While this process holds the tenure, each round plans every tenant with a warm profile or with stock on a live node and creates, retires or renews stock through the API server's warm-stock routes,
at most `warm_max_in_flight` (8) calls cell-wide, shared by deficit round robin ([control-plane/templates.md](templates.md#building-and-retiring-stock)).

It is the slow path: a take refills its own stock at once in the API server that served it, and this loop catches what that
missed (a new profile, a failed refill, a lost node, a source that moved). Each round reads the profiles, the idle stock live
nodes report per tenant and key, and which key each profile's source resolves to now (asked of the API server, which owns what a
source means), plans every tenant from memory, and acts on the difference:

- **A shortfall** is created only once two consecutive rounds saw it, so a refill under way has time to show.

- **A surplus** is trimmed at once: it only ever means a duplicate.

- **Stock under a key no resolution names** (a removed profile, the tenant's last included, a moved source, or any profile of a revoked tenant) is retired after
two consecutive rounds.

- **A key at its full count whose oldest idle sandbox passed `warm_max_idle_age_secs`** is renewed make-before-break: a
replacement first, then the surplus rule trims the oldest once it is ready. At a quota limit the renewal is skipped; stock is
never destroyed to be renewed.

- **Stock is killed by ID, only from a fresh listing**, ranked: never one an offer holds; from the node holding most of the
key first; within a node the oldest first; one this controller just created last. The node ends each only while it is still
unclaimed idle stock, and nothing is remembered of a kill.

- **A failing create** is recorded on its profile (its message at most 512 bytes) and backed off per key from 10 s, doubling to
600 s, with one probe create a window, so a broken template costs one guest a window.

- **Ages** are the node's own, grown by the time since its report on the controller's clock; no two clocks are compared. A node
not heard from recently holds nothing. What the controller created counts as stock until its node reports again, for at most
`warm_replay_window_secs`; an attempt in doubt is asked about for that long.

- Operation IDs come from the tenure fence, the incarnation (its start time) and a counter, never from a clock.

Calls go in stages (list, then kill, then create); a tenant's later stage waits for its earlier ones. Deficit round robin with
quantum 1 and cost 1 shares the places among tenants with work, evenly, resuming after the tenant served last; listings take
at most 2 places and resolutions 4. A resolution is remembered for `warm_resolve_ttl_secs` (60, plus a fixed jitter per tenant
of up to half as long again) while its record is unchanged, its profile records no failure and its key holds its count; new,
edited, failing, short or moved profiles are asked every round, and resolutions are spread over `warm_resolve_spread_secs`. A
round is cut off before its tenure lapses; what it did not reach, the next plans again. Each profile reports desired, ready,
creating and backoff, and counts creates, create failures, retires, renewals and source moves; the controller counts rounds and
stale retires.

## Settings

The admin worker's flags, with their defaults (design goals, not measured):

| Flag | Default | Meaning |
|---|---|---|
| `interval_secs` | 5 | The master round's period |
| `lease_ttl_secs` | 15 | The cell tenure's lease ([Cell tenure](#cell-tenure)) |
| `evict_after_secs` | 3,600 | Node silence after which its expired sandboxes may be recorded terminal; must equal the API servers' value, or the two disagree on whether the node's sandboxes still count ([control-plane/api-servers.md](api-servers.md)) |
| `snapshot_interval_secs` | 30 | The deadline snapshot interval S: the lag compensation of reap criterion 2, the extra reap delay of a dead node, and the write volume of the deadline mirror (a sandbox that lives less than S is never written). The first setting to turn at scale |
| `probe_timeout_secs` | 5 | How long a probe waits for the fact stream the worker already holds to answer |
| `probe_failure_fraction_limit`, `probe_failure_floor` | 0.30, 4 | Above this share of probe failures, once at least the floor have failed, the cell stops judging and raises an alarm: many machines dying at once is less likely than the observer's network failing, and the floor keeps a small cell able to reap one dead node |
| `tombstone_rate_limit` | 64 | Tombstones a round writes at most, bounding the reach of a wrong decision before a person sees it |
| `quota_reconcile_interval_secs` | 30 | Between two absolute overwrites of the approximate quota |
| `warm_resolve_spread_secs` | 5 | Over how long a round spreads the warm controller's resolutions; at most the interval, 0 for no pacing |
| `warm_interval_secs`, `warm_max_in_flight` | 10, 8 | The warm round's period and its calls in flight cell-wide |
| `warm_max_lists_in_flight`, `warm_max_resolves_in_flight` | 2, 4 | Places listings and resolutions may take |
| `warm_max_creates_per_profile` | 32 | Creates of one profile a round |
| `warm_replay_window_secs` | 120 | How long an unsettled create counts as stock; at least twice the interval |
| `warm_max_idle_age_secs` | 3,600 | The renewal age; 0 never renews, otherwise at least the replay window |
| `warm_resolve_ttl_secs` | 60 | How long a resolution is remembered; 0 or at least the interval |
| `worker_id`, `cell_id` | required, `default` | The worker and the cell its tenure is of |
| `store_url` | `http://127.0.0.1:2671` | The control store |
| `api_server_url` | none, repeatable (at most 16 used) | The API servers the warm controller and the migrator call |
| `redis_url`, `redis_key_prefix`, `redis_deadline_ms` | none, `cp`, 500 | The deadline mirror; without a URL it lives in memory; the prefix must equal the API servers' |
| `metrics_listen`, `metrics_exit_file`, `metrics_file`, `metrics_file_interval_secs` | `127.0.0.1:2672`, none, none, 60 | Metrics, served and written |

The admin worker takes flags and environment only, with no file. `SANDBOX_STORE_TOKEN` and `SANDBOX_NODE_CONTROL_TOKEN` are
required; `SANDBOX_TOOLKIT_SEAL_KEYS` holds the API servers' toolkit seal keys (each 32 bytes as unpadded base64url, separated by
whitespace), and without it no toolkit build is sent again; the warm controller's token is required with an API server URL (without one no warm stock is built, and the worker
logs it); without the migrator's token or an API server URL the handoff round, the evacuation sweep and the replica restores do
not run. Checks: `interval_secs` above 0 and below the lease; the call timeout 1 to below the lease; the quota interval above 0;
tombstone retention at least a day; the warm bounds above.

The collector's settings are in [artifacts/collection.md](../artifacts/collection.md).

## Invariants

1. Every side effect of the tenure carries its fence, checked where it lands.

2. A pass never repeats a side effect because time passed; every node call is idempotent under its operation.

3. Silence never ends a sandbox: a tombstone needs a probe, a deadline and the round's gates.

4. A replica is restored only for a withdrawn owner.

## Failures

| Failure | Behavior |
|---|---|
| The admin worker down | No coordinated operation advances; no template push, no quota reconciliation, no reap, no warm round; nodes and creates go on |
| The tenure lost mid-round | The next write is refused by its fence; the new holder starts its own round |
| A node does not answer a pass | The pass asks again after 5 s, doubling to a minute; the deadlines of the operation and of its children hold all the same |
| The API server unreachable for a migrator call | The handoff, evacuation, replica and warm rounds wait for the next round |
