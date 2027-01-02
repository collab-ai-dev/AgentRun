# The admin worker

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | `agentrun-admin`: its loops, the cell tenure, operation reconciliation and the coordinators (the fork coordinator among them), the holder's rounds (contacts and deadlines; the lost-node reap, the pending-resume settler, template targets, quota, tombstone pruning, node notices; replica restores, the handoff round, the evacuation sweep), the warm controller, invariants, failures and settings |
| Owner area | control-plane |
| Depends on | [control-plane/store.md](store.md), [control-plane/facts.md](facts.md), [lifecycle/protection-and-host-loss.md](../lifecycle/protection-and-host-loss.md), [lifecycle/migration.md](../lifecycle/migration.md) |

## Loops

| Loop | Runs on | Period | Work |
|---|---|---|---|
| Tenure renewal | Every replica | `lease_ttl_secs` / 3 (5 s) | Claims or renews the cell's reap lease; its only call is the claim |
| Operation reconciliation | Every replica | `interval_secs` (5) | Ends the operations past their deadline and refreshes the set of open ones |
| Passes | Every replica | When one is due | Looks each second for operations accepted meanwhile, and runs a pass of each coordinated operation that is due, 32 at a time, each under its own lease |
| Contacts | The tenure holder only | `interval_secs` (5); a pass each `snapshot_interval_secs` (30) | The nodes' last contacts and the deadline mirror |
| Judgement | The tenure holder only | `interval_secs` (5) | The reap, the settler, template targets, quota, pruning, the end of disk versions, notices |
| Moves | The tenure holder only | `interval_secs` (5) | Replica restores, handoffs, evacuations |
| Warm controller | The tenure holder only | `warm_interval_secs` (10) | Plans and acts on warm stock through the API server |

No loop waits on another. Every store call and every node call that reads or dispatches has a deadline of `call_timeout_secs` (10); a node call that waits
on a VM start (a fork child's materialize) has `start_timeout_secs` (120). A call that runs out of time is a transport failure; the next pass asks again.

## Cell tenure

The tenure is a lease in the control store (the `tenures` row `cell`). Each replica claims it every third of its lifetime; the store answers the holder, a monotonic
**fence**, `lease_until` and `observer_resumed_at`. A replica refuses a lease whose remaining time at the claim's send differs from the asked TTL by more than 2 s, beside the time the
answer took: a store that answers late is slow, not skewed. The held lease counts from the send, so it ends before the store's; a failed claim
keeps the held tenure only until its lease runs out; the holder's rounds act only while `lease_until` is in the future; a takeover with a higher fence rebuilds
the fact plane. **The fence travels on every write the tenure makes**: the store checks it in the tombstone transaction, Redis in the quota script and the
deadline mirror, so an old holder that wakes from a pause is refused by comparison.

The claim waits for nothing but the store. Once a replica loses the tenure, its holder's rounds are dropped where they wait, its fact streams close and no new one opens; what a round remembered
belongs to the fence it was learned under, and the first round of another fence begins with nothing. A stop drops the rounds at once and gives the passes that run 10 s.
A second after the rounds the holder gives the tenure back (`release` in its claim): the store ends the lease, and the next replica holds the tenure at its next claim, within a third of the
lifetime, instead of at the lease's end. The fence is spent all the same. Without an answer within 2 s the lease runs out as after a crash.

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
| `template_prepare` | Coordinator | Asks the node to build a startup checkpoint, then seals, publishes, readies and records it. A coordinator-driven publication runs so: the API server staged the artifact with the operation; the worker asks the node `PUT /internal/v1/artifacts/{id}/publication {operation_id, fence}` and reads its status until the node answers its manifest, chains, object digests and durable location; it then seals and readies the artifact on the store itself. A version that was deleted meanwhile, or does not fit the checkpoint, fails the build. A build whose checkpoint is recorded has completed, [whatever ends its operation](store.md#operations) |
| `template_publish` | Coordinator | Has the node publish the version, readies its startup checkpoint, checks that the node's answer is one whole version, and registers it. What the node or the store refuses for good ends the operation at once with that refusal; a busy one is asked again. A publication whose version is registered has completed, [whatever ends its operation](store.md#operations) |
| `toolkit_build` | Coordinator | Reads the build's result from the node its plan names and settles the toolkit and its operation in **one** store write: `ready` completes the operation under its lease, and an operation that fails fails its toolkit. A node that keeps no result of a build whose source the plan keeps sealed under a key the worker holds is sent the build again, until the build's deadline; otherwise a node that keeps no result 30 s past the start fails it |
| `pause` | Node | None |
| `migrate` | Node | None; the store refuses to fail one whose handoff has committed; the handoff round steps it |

**Nothing re-sends an accepted node-driven operation.** An archived pause's operation is written before the API server forwards the pause, and
answered `202` once the node journals it; if that API server dies before the node received it, the operation stays open until its deadline. **The
only re-drive is the client's retry with the same idempotency key**: the operation ID derives from the key, a terminal operation answers at once, and
a non-terminal one forwards the pause again, which the node journals once however often it comes. A migration's same-key repeat starts its driver
again while the handoff has not committed and no driver runs; after the commit only `advance` steps it. Every mutation carries a key: the E2B
facade mints one for each native mutation it makes ([D-11](../decisions/register.md#deviations-from-sandbox-lab)). The evacuation keys each start per 60 s window, and another try after the failure that it follows, and does not start again a migration still running. A sandbox whose migration failed waits 60 s, then twice as long each time up to 600 s, and never longer than half of the time that its evacuation had left at the failure, though 5 s at least.

An **operation lease** fences every side effect of one pass: the pass renews it every third of `lease_ttl_secs` beside its work, and after a renewal without an answer again
after 0.5, 1 and 2 s. The holder counts its TTL from the send, on its monotonic clock, and compares no clock with the store's. While a renewal is unanswered, or once the TTL ran out, the pass sends
nothing new, but it still writes down the result of what it sent: the store checks the holder and the fence, and refuses the write after the lease passed. Once the store names another holder or
fence, the pass sends and writes nothing more. **A pass never repeats a side effect only because time
passed**: each node call is idempotent under the operation's ID or fence.

### Fork coordinator

The API server that accepts a fork asks the parent's node for the capture as soon as the store holds the operation, so the guest's checkpoint does not wait for a worker's round. The worker asks for
the same capture under the same operation, which is what stands when the API server's call was lost.

The pass that asks the parent's node for the capture looks again for its seal for about two seconds. It then sends the children still owed, at most `fork_child_concurrency` (32) at once and
at most 8 of them to one node, and the next one as soon as one ends. **No child is sent before the store names it at that node**: one write names every child that a node can be asked for, before the
first is sent, and a child that goes on to its next node waits for the write that names it there. A worker that takes the fork over so asks the node that may run the child, and not the one that
refused it, which remembers nothing of it and may have room by now. One write runs at a time and
takes along what settled while the last one ran, so the writes of a fork follow its duration and not its children. A store that does not answer is asked again, and no running call is dropped for it.

A child carries the nodes the placement owner ranked for it, best first; candidates that left the cell are dropped before it is sent. The parent's
node is last on every list that lacks it, for the checkpoint lies there and the child can start from it unpublished; a `spread` that says `reject` keeps to the planned nodes. **The code of a refusal says what follows**, not its `retryable` flag:

| The refusal | The child |
|---|---|
| No room, a class or format the node does not serve, a copy or a token it does not have | Spends the head of its list and takes another child ID ([contracts/identity.md](../contracts/identity.md#operations)) on the next node, or is rejected with none left |
| `lifecycle_conflict`, `owner_unavailable`, `restoring`, an ambiguous outcome, `internal`, or no structured answer | Stays bound to its node and is asked for again there, under the same ID, after 1, 2, then 5 s: the node answers the first result. Its record says `operation_outcome_ambiguous` and, for the operator, which node and incarnation it waits for and the first cause; asking again without an answer writes nothing |
| The request, the tenant or the attempt is refused | Is rejected |

A child that was sent before, or that failed instead of being refused, is cancelled at its node before it moves, so no slot gets two sandboxes. A child with an unknown outcome ends `owner_unavailable` once its node's
incarnation is withdrawn, whose guests are gone with it; a node that is only silent keeps it. The deadlines are looked at first in every pass, whatever the parent's node answers. **There are two,
one after the other.** Until the seal the parent has the time that its request names (`not_after_ms`, which allows for its guest's hook); a fork whose parent was not captured by
then ends with every child `attempt_expired`. The children have theirs (`fork_child_deadline_secs`, 600, never shorter than `start_timeout_secs`) from `sealed_at`, which
the coordinator records in the operation's `artifact_progress` with the seal, so a hook of minutes takes nothing from them. Past it a child that was never sent is rejected `attempt_expired`, and an
unknown one is cancelled at its node (an ended child is rejected, a ready one counts as ready, a node that does not answer is owed the cancel as a node notice). The
fork then completes. [lifecycle/snapshot-fork.md](../lifecycle/snapshot-fork.md#fork) holds the states.

## The holder's rounds

Three loops share the tenure, so that what is slow in one delays nothing in another: a Redis that hangs delays the deadline mirror and not the settler, and a restore that takes
half a minute delays no reap. **Each step has a time budget.** A step that needs more ends where it is, keeps where it stopped, and the next round goes on there; a step that
fails holds up no other. Inside a step the calls run side by side, and one that is slow holds one place. A node that left one question of a step unanswered is not asked another in the same round.

| Loop | Step | Budget | Sent at once |
|---|---|---|---|
| Contacts | The nodes' last contacts to the store, up to 1,024 in one transaction | 5 s | 1 |
| | The expiry rows of each node whose roster changed since they were written, to the Redis deadline mirror; two calls that fail end it until the next pass | 5 s | 16 |
| Judgement | [Reap](#lost-node-reap) | The probe's timeout and 5 s | 16 |
| | [Settle](#pending-resume-settler): a pending resume has a user who waits, so it goes before what no user waits for | 10 s | 16, and 64 that are silent |
| | [Template targets](#template-targets) | 5 s | 32 |
| | Quota, every `quota_reconcile_interval_secs` ([control-plane/facts.md](facts.md#quota-reconciliation)) | 5 s | 4 |
| | [Prune](#pruning) | 2 s | 1 |
| | [The end of disk versions](#the-end-of-disk-versions) | 5 s | 1 |
| | [Retired hosts](#retired-hosts) | 5 s | 1 |
| | [Notices](#node-notices) | 10 s | 16 |
| Moves | [Replica restores](#replica-restores) | 15 s | 16 |
| | [Handoffs](#handoff-round) | 15 s | 16 |
| | [Evacuations](#evacuation-sweep) | 15 s | 8 nodes, 16 moves of each |

The budgets are design goals, not measured. The judgement round begins by dialling the fact stream of each node admitted since ([control-plane/facts.md](facts.md)). A node's contact is written before its deadlines, so the
mirror never holds what the contact does not back.

### Template targets

Read the store's template generation; read the distributed set again when it moved and at least every 30 s; read the pushed toolkits every round. The set, the toolkits and the tools images go to each admitted node that
speaks and whose accepted set differs: a node that joins or comes back is told in the round after its first frame, and one that does not speak costs no connection. A node that did not take a push
is told again after 5 s, doubling to 60 s. A push whose answer was lost is sent again as it was, and the node answers it as the first time ([contracts/node-control.md](../contracts/node-control.md#template-targets)).

### Pruning

Every `tombstone_prune_interval_secs` (600), ask the store to drop what it kept long enough
([control-plane/store.md](store.md#retention)): the tombstones written more than `tombstone_retention_secs` (3 days) ago, and every other kind of
row past its own retention. A pass drops at most 1,024 rows of a kind; while one leaves more, another follows, at most 16. A request for a
dropped sandbox answers `404`.

### The end of disk versions

Every 60 s, end the durable disk versions whose end time is 600 s past, the earliest first
([control-plane/store.md](store.md#disk-versions)). From its end time on no list and no create is told of a version; the 600 s are for clocks that disagree. The store
ends each of a page of 256 in a transaction of its own, and names one that it cannot end in its log; the next page begins behind it. A pass goes on
until a page comes back short. One that its budget cuts goes on in the next round where it stopped.

### Lost-node reap

**A node that stops answering is suspected, never declared dead.** A sandbox on it gets an `expired` tombstone only when all five hold:

| # | Criterion |
|---|---|
| 1 | The node has been silent for `evict_after_secs` since the later of its last contact and `observer_resumed_at` |
| 2 | The sandbox's bucketed expiry plus the snapshot interval has passed. A sandbox with no expiry never passes: a paused sandbox, idle warm stock, and a sandbox its node may pause on its own (its node states no expiry for it) |
| 3 | The node is unreachable now, by the evidence below; a missing stream alone is none |
| 4 | Fewer than 30 % of admitted nodes gave no answer, to a probe or to a dial, once at least 4 gave none |
| 5 | This round has written fewer than 64 tombstones |

A node is a suspect when this worker heard nothing from it and the store, asked once for all of them, knows no later contact another worker wrote.
**The evidence.** A host that is gone holds no stream for long: the pool closes a connection whose ping gets no answer within 10 s. So the worker asks in one of two ways:

| Stream to the node | Asked | Unreachable |
|---|---|---|
| Held | A probe: the node, on the stream | No frame within `probe_timeout_secs` |
| None | A dial: a new TLS connection to the node's fact address, and to its control address where that is TLS | Nothing answered in two rounds in a row, and in the second one no API server had heard the node within `evict_after_secs`, by the word of at least half of those the worker is configured with |

Whatever answers at an address counts for the node, a process with another certificate too. A refused or unanswered connection is silence; a name that does not resolve, or an address that the worker
has no identity to dial, is neither. The API servers hold streams of their own, so a cut between the worker and a node ends nothing (`POST /internal/v1/nodes:heard`, migrator token): without that token, no
node without a stream is found unreachable. An address that stands for several API servers gives the word of one of them, so name each of them where that is possible.

Every suspect is asked before the first tombstone (the ratio check is a barrier). The evidence is of the moment the last question ended, and no tombstone is sent more than 4 s later. A node that answers its probe
gets a fenced contact write; one of which any frame arrives after the questions began gets no further tombstone. A deadline row that cannot be read is no authority to reap; the tombstone expects no anchor, or a
confirmed `Active` anchor at the node and the row's tenancy. The store checks again, inside its transaction: the tenure is current, the evidence at most 5 s old at the time the transaction reads, the
incarnation still admitted, and `last_contact_at` the value the decision saw. `agentrun_admin_probes_total{outcome}` counts what was found.

The rows of the sandboxes that ended, whoever ended them, then leave the node's hash in the mirror: the node that would take them out is dead, and each round would read them again. A round makes at most 256 calls
about sandboxes, so a dead node with nothing left to reap costs its dial and one question to each API server.

### Pending-resume settler

A pending anchor whose resume nobody finished: read pending anchors 256 at a time; skip an attempt younger than 10 s, and one of a move whose handoff is not finished: its
[handoff round](#handoff-round) settles it. While that list cannot be read, no attempt is settled. Ask each target's `restore-status` for 2 s at most, 16 at a time of the targets that speak and, beside them, 64 at a time of those that are silent
to this worker, so that no caller whose node answers waits behind a lost one. Decide by the rule that a resume uses ([lifecycle/archive.md](../lifecycle/archive.md#settling-a-pending-restore)): confirm a run that the target reports restored, or that a roster or the
mirrored deadlines showed past its start; revert a failed attempt; fence one that the target does not know, and revert once it is fenced; pass over a target that is lost.

A target is lost when the registry withdrew it, when this round's probe found it unreachable, or when it is silent to this worker: its stream went stale and a question
stayed unanswered, or it has no stream here and left three questions in a row over 10 s unanswered. A lost target to whose run the [directory](anchors.md#the-directory) already led callers is waited for: what the run did since is only there. Where so many nodes are silent that the reap would stop (criterion 4),
the worker itself is taken for cut off and passes nobody over for silence. Confirm and revert are exact compare-and-sets on owner, tenancy and operation.

### Retired hosts

An operator who [retires an incarnation](facts.md#retirement) says that its host is gone. The store lists the retired incarnations at which an anchor may still be active; the round reads that list every
30 s and has each settled, a page of 64 anchors in one transaction and 4 pages a round. The store ends the sandboxes that nothing is left of (tombstone `host_lost`). It checks, in that transaction, the tenure and that the
incarnation was retired, not only replaced. A sandbox with a replica that can be restored, or with a restore there that was not confirmed, waits for the step that restores or reverts it, and
its incarnation is asked for again every 60 s. Once no anchor is active there the store takes it from the list, so a new holder goes on where the last one stopped. A sandbox that ends owes the release of its copies to
nodes that still have an admitted incarnation, and to no other.

### Node notices

What the store holds owed to nodes (the release of a kept copy; the cancel of a fork child): read 256 at a time in the order of their numbers; send 16 at a time (a release to the newest admitted
incarnation of its node, a cancel to the exact incarnation it names); forget each one answered, and each cancel whose incarnation is no longer admitted; keep the rest. A node whose
stream does not speak is not called, and one that needs more than 5 s is told again later. A round goes on behind the last notice it came to and starts over after the last page, since a notice may commit after one with a higher number: notices that nobody
answers delay the others by a round and hide none. The worker forgets what it delivered, not only a number, so an answer that arrives late removes no other notice. Both answers are idempotent on the node.

### Replica restores

A replicated sandbox's anchor holds its latest replica. The holder restores the replicated sandboxes whose owner's incarnation is **withdrawn**: it reads them through the
store's owner index (pages of 256), asks an API server to restore each (`POST /internal/v1/sandboxes/{id}:recover`, migrator token), 16 at once and 64 a round; the store
admits such an archived resume only while the owner's incarnation is withdrawn, so this round can never give a run a second owner. A node that is only silent is not withdrawn.

One that cannot be restored holds up nobody: a round goes on behind the last sandbox that was asked for, the owners take turns, and a refused one waits 10 s, doubling to 600 s (at most 4,096 of them are
remembered). An API server answers `restoring` after 5 s and goes on without the call: such a restore counts as accepted, and waits in the same way before it is asked for again.
The list also names an archive that a restore left behind, because every target refused it (`resume_wanted`); an archive that a tenant paused is not on it. The store takes no replica of a withdrawn
incarnation, so an owner with an empty list gets nothing but those: it is read again each minute for 20 minutes after a restore of its was asked for, and every 10 to 20 minutes else. The refusals are counted by reason, and
`agentrun_admin_replicas_waiting` says how many sandboxes still wait.

### Handoff round

For each handoff whose recovery is unfinished and whose current attempt has waited 10 s, ask an API server to `advance` the migration
(`POST /internal/v1/migrations/{id}:advance`): the API server holds what placing a restore needs, so the admin worker decides nothing about where a sandbox goes.
The 10 s count from when the store assigned the attempt, or from when this worker last had it advanced. A recovery with no attempt under way is advanced at once: its guest
is stopped everywhere. Those asked for longest ago go first.

A migration that is open for 30 s without a committed handoff is advanced too, every 30 s: the API server that accepted it may be gone, and the one that is asked starts it again, or
joins the start that goes on.

### Evacuation sweep

What is on its way is read from the store (the open migrations, and the unfinished handoffs, every page of both) and from the
node's roster, never from the memory of the process: a new tenure holder goes on where the last one stopped. For each running
evacuation, eight nodes at a time, with the node's complete and fresh roster and its drain flag:

1. A row whose incarnation is not the node's admitted one ends `cancelled`.

2. A draining node that holds nothing but idle warm stock ends the row `completed`, also as its deadline passes, unless an
unfinished handoff left there: the node still serves its checkpoint. A page of handoffs that was not read counts as one.

3. A row past its deadline ends `incomplete`, and names each sandbox that is left: with the reason its last move failed for, else `deadline`, and with the migration that still runs, where there is one.

4. With no complete, fresh look at the node, or with its open migrations unread, nothing starts.

5. A node that shows open admission has nothing started, and the row says since when, until the admission is closed again.

6. Each sandbox has one rule by state: running or paused is moved; pausing or archiving is in flight; another operation waits; quarantined is a failure with no call; idle stock
stays.

7. A move that failed for a final reason (unmovable, ended, aborted, deadline, and not converging where the evacuation asks for
`abort`) is not tried again; another is tried again after a pause that doubles from 60 s to 600 s, and so is one that an API server
refused to begin. The row holds one failure, the last, for each sandbox that the node still holds, at most 1,024, and the number of those it has no room for.

8. At most 16 sandboxes of the node are on their way; the rest start in ID order, each request's idempotency key naming the incarnation, the sandbox and the 60 s window.

The row is written when it changes, and else every 30 s as a sign of life. Its count of what is left takes in the sandboxes whose
handoff is not finished. What a write that failed would have said, the next one says.

The row only goes forward: the store takes no look older than the one it holds, never lowers the count of migrations
started, and refuses a write to a row that ended.

## Warm controller

While this process holds the tenure, each round plans every tenant with a warm profile or with stock on a live node, and creates, ends or renews stock through the API servers' warm-stock routes
([control-plane/templates.md](templates.md#building-and-retiring-stock)). It is the slow path: a take refills its own stock at once in the API server that served it, and this loop catches what that
missed (a new profile, a failed refill, a lost node, a source that moved). It reads a state and corrects it. Nothing it remembers is needed to be right.

A round has four parts:

1. **Resolve.** It asks the API servers, which own what a source means, which key each profile's source names now.

2. **Plan.** It plans every tenant from memory, with no call, against one table of the stock that live nodes report.

3. **Act.** It lists, kills and creates. What a call answers is remembered as the answer comes, so a round that is cut off forgets nothing.

4. **Record.** It writes the failures of the profiles that changed.

**What it asks.** A tenant is resolved whole or not at all, by one API server a round and another in the next: its keys are judged against each other, and half of them from memory could show a
move that is none. What the sources named is remembered for `warm_resolve_ttl_secs`, and a fixed jitter per tenant of up to half as long again, while every profile is as it was, none moved at the
last question and each key holds its count. A refusal and a silence are not remembered: such a profile names no key this round.

**What it does with a key.** The target is the sum of the counts of every profile that names the key.

- **A shortfall** is created only once two consecutive rounds found the same total, or the backoff's probe is due. A total that moves is a refill at work.

- **A surplus** counts ready stock alone. It asks for a list of the key, and the list says how many go. Where a list does not name all of the key's stock, the reports of two rounds say it.

- **A key at its full count whose oldest idle sandbox passed `warm_max_idle_age_secs`** is renewed make-before-break: one replacement at a time, or as many as a large stock needs to be renewed
within its age; the surplus rule then ends the oldest. At a quota limit, and where no node has room, the renewal waits for `warm_replay_window_secs`. Stock is never ended to be renewed.

- **Stock under a key no profile names** (a removed profile, the tenant's last included, a moved source, or any profile of a revoked tenant) is ended after two consecutive rounds, at most 64 of a
key a round. While a profile of the tenant names no key, nothing of that tenant is unwanted, and no surplus of it goes below that profile's count.

- **Stock on a node that drains** serves nobody. It is not counted, so it is built elsewhere first and then ended there. Where the tenant's quota is used up, it is ended first.

**Which stock goes.** Stock is killed by ID, only from a fresh list: never one an offer holds; those past the renewal age first, the oldest first, over all nodes; then from the node that holds most
of the key, counted again after each; what this controller made lately last. The node ends each only while it is still unclaimed idle stock.

**What it learns from a create.** What this controller made counts as stock until its own node reports after the answer, for at most `warm_replay_window_secs`. A create in doubt is no stock: the
next create of its profile asks about it, under its own operation.

| Answer | The key's backoff | The profile's failure | The round's other creates |
|---|---|---|---|
| Made | Forgotten | Cleared | Go on |
| None, or that nobody knows | As it was | As it was | Go on |
| The source names another key now | As it was | As it was | The profile's are dropped |
| The quota is used up, or there is no room | As it was | Written if it changed | The profile's are dropped |
| Any other refusal | One step a round: from 10 s, doubling to 600 s, with one probe a window | Written if it changed | The key's are dropped |

A failure (its message at most 512 bytes) is written only if its reason or its words changed, IDs and numbers aside, because each write makes every reader of the policies read the cell's again. A
refused renewal writes none: the profile's stock is full.

**When it does nothing.** With no node to be heard, or fewer than half of the admitted ones for less than 10 minutes, every key would look empty, and the controller neither makes nor ends stock
(`agentrun_admin_warm_blind`). A worker with no TLS identity hears no node, so it builds no warm stock. The routes carry no fence, so no call goes out in the last 2 s of the lease as it was renewed
last; what a round did not reach, the next plans again.

**What it shows.** Before its calls and after them, a round states each profile's target, the stock that serves it and its key's backoff as
`agentrun_admin_warm_target`, `agentrun_admin_warm_stock` and `agentrun_admin_warm_backoff_seconds` ([operations/metrics.md](../operations/metrics.md)). The series of a profile that was removed end with
the next round, and all of them with the tenure. Where profiles share a key, its stock is dealt out among them in the order of their IDs, each up to its count: the profiles' stock adds up to the cell's.

**Order and shares.** At most `warm_max_in_flight` calls run, `warm_max_lists_in_flight` of them lists. A tenant's kills and creates do not wait for each other, and a tenant's slow call holds its
own place alone. Deficit round robin with quantum 1 and cost 1 shares the places among the tenants with work, evenly, and goes on behind the tenant served last. A call that one API server does not
answer goes to the next, within the call's own time.

**Ages** are the node's own, grown by the time since its report on the controller's clock; no two clocks are compared. A node not heard from recently holds nothing. **Operation IDs** come from the
tenure's fence, the incarnation (its start time) and a counter, never from a clock.

## Settings

The admin worker's flags, with their defaults (design goals, not measured):

| Flag | Default | Meaning |
|---|---|---|
| `interval_secs` | 5 | The period of the reconciliation and of the holder's rounds |
| `lease_ttl_secs` | 15 | The cell tenure's lease ([Cell tenure](#cell-tenure)) |
| `call_timeout_secs`, `start_timeout_secs` | 10, 120 | The deadline of a store call and of a node call that reads or dispatches, and of a node call that waits on a VM start |
| `fork_child_concurrency`, `fork_child_deadline_secs` | 32, 600 | Fork children a pass sends at once, and how long one stays bound to its node ([lifecycle/snapshot-fork.md](../lifecycle/snapshot-fork.md#fork)) |
| `evict_after_secs` | 3,600 | Node silence after which its expired sandboxes may be recorded terminal; must equal the API servers' value, or the two disagree on whether the node's sandboxes still count ([control-plane/api-servers.md](api-servers.md)) |
| `snapshot_interval_secs` | 30 | The deadline snapshot interval S: the lag compensation of reap criterion 2, the extra reap delay of a dead node, and the write volume of the deadline mirror (a sandbox that lives less than S is never written). The first setting to turn at scale |
| `probe_timeout_secs` | 5 | How long the reap waits for a node's answer, on the fact stream the worker holds or to a dial, and for an API server's word about it |
| `probe_failure_fraction_limit`, `probe_failure_floor` | 0.30, 4 | Above this share of nodes that give no answer, once at least the floor give none, the cell stops judging and raises an alarm: many machines dying at once is less likely than the observer's network failing, and the floor keeps a small cell able to reap one dead node |
| `tombstone_rate_limit` | 64 | Tombstones a round writes at most, bounding the reach of a wrong decision before a person sees it |
| `tombstone_retention_secs`, `tombstone_prune_interval_secs` | 259,200, 600 | How long a tombstone is kept, and the time between two prunes ([control-plane/anchors.md](anchors.md#the-anchor)) |
| `quota_reconcile_interval_secs` | 30 | Between two absolute overwrites of the approximate quota |
| `warm_resolve_spread_secs` | 5 | Over how long a new holder spreads the resolutions of its first round, which asks about every source of the cell; at most the interval, 0 for no pacing |
| `warm_interval_secs`, `warm_max_in_flight` | 10, 8 | The warm round's period and its calls in flight cell-wide |
| `warm_max_lists_in_flight`, `warm_max_resolves_in_flight` | 2, 4 | Places listings and resolutions may take |
| `warm_max_creates_per_profile` | 32 | Creates of one profile a round |
| `warm_replay_window_secs` | 120 | How long an unsettled create counts as stock; at least twice the interval |
| `warm_max_idle_age_secs` | 3,600 | The renewal age; 0 never renews, otherwise at least the replay window |
| `warm_resolve_ttl_secs` | 60 | How long a resolution is remembered; 0 or at least the interval |
| `worker_id`, `cell_id` | required, `default` | The worker and the cell its tenure is of |
| `store_url` | `http://127.0.0.1:2671` | The control store |
| `store_transport`, `api_server_transport` | by the URL's scheme | How each is reached: `tls`, `loopback-cleartext`, or `trusted-proxy` for cleartext off the host |
| `tls_cert`, `tls_key`, `tls_ca` | none, all three or none | The worker's certificate and the cell's CA: without them no fact stream is dialled, and no warm stock is built |
| `api_server_url` | none, repeatable (at most 16) | The API servers the warm controller and the migrator call |
| `node_require_tls`, `node_allowed_cidr`, `node_require_name` | by the transport to the store and the API servers, none (repeatable), off | Where a node may be, asked at each dial of one: a call, its fact stream, and the question whether a silent node is there ([security/isolation.md](../security/isolation.md#transport-between-processes)). To a node outside nothing is sent, and it is never judged silent |
| `redis_url`, `redis_key_prefix`, `redis_deadline_ms` | none, `cp`, 500 | The deadline mirror; without a URL it lives in memory; the prefix must equal the API servers' |
| `check`, `install_secrets` with `into` | none | Check the settings and exit; copy the files of a mounted Secret where this process may read them, and exit |
| `metrics_listen`, `metrics_exit_file`, `metrics_file`, `metrics_file_interval_secs` | `127.0.0.1:2672`, none, none, 60 | Metrics, served and written |
| `metrics_token_file`, `metrics_open` (a flag) | none | One of them is needed where other hosts reach `metrics_listen` ([operations/metrics.md](../operations/metrics.md#where-metrics-are-served)) |

The admin worker takes flags alone, with no configuration file; its unit keeps them in one variable of an environment file. Its secrets are [secret files](../security/keys-and-credentials.md#rules) that
flags name:

| Flag | The file holds | Without it |
|---|---|---|
| `--store-token-file` | The token of the store's admin worker role | No start |
| `--node-control-token-file` | Each node's control token, a `node_id=token` line for each | No start |
| `--warm-controller-token-file` | The warm controller's token for the API servers | No start with an API server URL, unless `--no-warm-controller` says that the cell keeps no warm stock |
| `--migrator-token-file` | The migrator's token for the API servers: under it the handoff round, the evacuation sweep and the replica restores run, and a node the worker has no stream to is found unreachable | No start with an API server URL |
| `--toolkit-seal-key-file` | The API servers' toolkit seal keys, each 32 bytes as unpadded base64url | No toolkit build is sent again |

The worker reads the files again on `SIGHUP`, and within 5 s when one of them changed. It takes all of them or none: a file it refuses is logged and counted (`agentrun_admin_secret_reloads_total`), and
the secrets in use stay. A node that joins needs its line here, and no restart. `--check` checks the flags; `--check=full` also reads the secret files and the certificate. The metrics listener also
serves `/livez`, which fails when a loop ended no round within six of its periods and the start timeout (a replica without the tenure ends the holder's rounds at once), and `/readyz`: ready while the store answered a claim of the tenure within the last lease, whoever holds it.

Checks: `interval_secs` above 0 and below the lease; the call timeout 1 to below the lease; the start timeout at least the call timeout; the quota interval above 0;
at most 16 API servers, each an `http` or `https` URL with a host, and with any of them both roles' tokens;
tombstone retention at least a day; the warm bounds above.

The collector's settings are in [artifacts/collection.md](../artifacts/collection.md).

## Invariants

1. Every side effect of the tenure carries its fence, checked where it lands.

2. A pass never repeats a side effect because time passed; every node call is idempotent under its operation.

3. Silence never ends a sandbox: a tombstone needs a question that got no answer, a deadline and the round's gates.

4. A replica is restored only for a withdrawn owner.

## Failures

| Failure | Behavior |
|---|---|
| The admin worker down | No coordinated operation advances; no template push, no quota reconciliation, no reap, no warm round; nodes and creates go on |
| The tenure lost mid-round | The next write is refused by its fence; the new holder starts its own round |
| A node does not answer a pass | The pass asks again after 5 s, doubling to a minute; the deadlines of the operation and of its children hold all the same |
| The API server unreachable for a migrator call | The handoff, evacuation, replica and warm rounds wait for the next round |
