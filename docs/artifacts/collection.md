# Collection

| Field | Value |
|---|---|
| Status | Normative. Proposed target design; no implementation exists. |
| Scope | How durable origin objects are deleted: the collector and its tenure, roots and claims from every referrer, the condemnation protocol, node acknowledgments, deletion authority, the fenced delete by physical copy, the delayed old collector, modes and the rollout of destructive collection, and node-side collection |
| Owner area | artifacts |
| Depends on | [artifacts/README.md](README.md), [artifacts/publication.md](publication.md), [control-plane/store.md](../control-plane/store.md#artifacts), [contracts/node-control.md](../contracts/node-control.md) |

## The collector

`agentrun-collector` is the only process that holds credentials that may delete from a durable
origin. It never reads an object body. It is stateless: its state is its tenure, its condemnations and
the copy rows in the control store.

| Setting | Default | Meaning |
|---|---|---|
| `collector.mode` | `dry_run` | `dry_run`, `observe` or `enforce` ([Modes](#modes-and-rollout)) |
| `collector.interval_secs` | 600 | The round period |
| `collector.lease_ttl_secs` | 60 | The origin tenure's lease; renewed every third of it |
| `collector.min_object_age_secs` | 86400 | A backstop: a copy whose upload (the origin's last-modified time) is younger than this is never a candidate. The release of a record does not restart it: a copy older than this whose last record was released is a candidate in the next round |
| `collector.max_candidates` | 10000 | Copies a round condemns at most |
| `collector.call_timeout_secs` | 10 | Every store and node call |
| `collector.delete_concurrency` | 16 | Deletes in flight |

## Physical copies

**Every upload of an object writes a physical copy under a key no other upload uses**:
`objects/<name>.<copy>`, where `<name>` is the object's content or assigned name and `<copy>` is a
UUIDv7 the uploader mints. The control store records each copy in `artifact_copies` (origin, copy
key, object, state). A record that reaches an object names the copy it reaches. The copies a ready
artifact's record names are exactly the `copies` of its root, so a reader that holds the root needs no store call to find them.

| Copy state | Meaning | Who moves it |
|---|---|---|
| `present` | Uploaded and named by a record | The ready transition, which inserts a `present` row for each copy its request names as new |
| `condemned` | No record reaches it; a condemnation took it (a key the origin lists and the store has no row for, an upload never made ready, is recorded `condemned` by the condemnation that takes it) | The collector's condemnation, in a store transaction |
| `deleted` | Its delete landed | The collector, after the delete |

A publication of an object the origin already holds reuses a `present` copy: the ready transition,
in the store transaction that writes the record, checks that the copy is still `present` and adds the
reference. **A reference is never added to a `condemned` or `deleted` copy**: the transaction refuses,
and the publishing node uploads a new copy under a new key. Condemnation and reference are serialized
per copy by the copy row's lock.

## Roots and claims

A copy is reached when any of these names it:

| Referrer | Where the claim lives |
|---|---|
| A record in `ready`, `sealed` or `held` | The control store |
| A template version's layers and startup checkpoints | The control store |
| Every image of every tools release, a retired release's too | The control store |
| A replica on an anchor; an archive | The control store |
| A pending or selected memory encode's parent chain | The node that holds it (its answer) |
| A device a node's remote process serves, a hold's device record, a kept copy, a checkpoint's lineage chain | The node that holds it (its answer) |
| A restore or a fill in flight | The node that runs it (its answer) |

The collector computes its roots from **every** referrer, devices included: a node's answer to a
condemnation names every candidate it may still read for any of its own referrers.

## The condemnation protocol

One round, while the collector holds the origin's tenure:

1. **Tenure.** Claim or renew the origin's tenure (`collector:<origin>`); the store answers the holder,
a monotonic fence and `lease_until`. A holder is one process: its name is the worker's ID and the
process's start, so a restarted collector, a `--once` run included, is another holder and waits for the
lease of the one before. No collector gives its tenure back. As the admin worker does
([control-plane/workers.md](../control-plane/workers.md#cell-tenure)), a collector refuses a lease whose
remaining time at the claim's send differs from the asked TTL by more than 2 s, beside the time the
answer took: that round collects nothing. The held lease ends no later than the TTL after the send.

2. **Condemn.** Finish the origin's unfinished condemnation, or record a new one: list the origin's
copies, keep those older than `min_object_age_secs` (measured from each copy's upload to the time the round lists the origin), drop what a store record reaches, take at most
`max_candidates`, and move them to `condemned` in one store transaction under the tenure fence.

3. **Deliver.** Send the condemnation to every admitted node incarnation, at most `node_concurrency` (16) at once; an answer
from another incarnation than the one asked counts as none. Each node **records it before
it answers**, with the candidates it may still read ([On the node](#on-the-node)). From the record on, a node reads no condemned
copy from the origin: a restore that would read one asks the control plane for the artifact's
current copy.

4. **Decide.** Ask the store to decide, with answers from **exactly** the admitted incarnations: the
doomed copies are the candidates that no node may still read. A copy a node may still read goes back
to `present`.

5. **Delete** (in `enforce`): delete the doomed copies ([Fenced delete](#fenced-delete)), then mark the
condemnation purged.

6. **Tell.** At the end of every round, tell every admitted node the latest purged condemnation, so it
forgets its record of that one and of every earlier one of the origin: the store records a condemnation
only once the ones before it are purged, so a node that missed a telling is caught up by the next.

A node that does not answer delays its origin's collection and nothing else. **No elapsed time
authorizes a delete**; the minimum age is a backstop. A switch to a lower mode gives up an unfinished
condemnation of a higher mode without deleting. The state of the artifact records follows: a released
record goes `deleting`; a condemnation that takes its copies moves it `purging`; a purge that deleted
them moves it `purged`; a collector that gives up a condemnation moves `purging` back to `deleting`.

### On the node

A node claims every candidate, by its key and whatever its copies, that any of its holders names. One list of holders serves the
claims and every reclaim of the node's own stores ([Node-side collection](#node-side-collection)):

| Holder | What it names |
|---|---|
| `run` | The closure a VM's devices are served from: every copy its root grants, and what each chain document of its memory, its disks and its images names. The VM's directory keeps it, so a guest keeps its claim when its checkpoint is released and when the daemon restarts |
| `checkpoint` | The same closure of every checkpoint the node keeps |
| `cut` | The chain a root-disk cut's hold stands on, until its head is installed |
| `head` | A rootfs head's objects and the layers below them |
| `image` | The layers of the chain a decoded image is the realization of, which a capture over it references by name |
| `publication` | The copies a publication's root binds, its root, and the chains an encode wrote that a send still owes |
| `custody`, `import` | What an import from a peer installed |
| `read` | Everything a read of an origin asks for, while it runs: a fetch, a fill, a decode; a start's whole closure, from before its first read until its checkpoint is on record |
| `file` | An object, a root or a decoded image among the files of the node's own stores |

`agentrun_condemnation_claims_total{holder}` counts the claims by the first holder that names each. A case in the node's tests gives
the node one of each and nothing else.

The node gathers the claims **without holding its gate or a sandbox's lock**, so a large node does not stall its restores while it
walks. The condemnation is *pending* for the whole walk: the reads under way when it began and every read admitted since are
remembered in it, also those that end meanwhile, and all of them are claimed when the answer is fixed. The walk reads the holders in
an order in which nothing is missed when a name passes from one to the next (a run before the checkpoint its capture leaves).

**A holder whose record does not read ends the answer with an error that names it.** It is never taken for "no claim": the node
holds no condemnation then, the collector waits, and `agentrun_condemnation_holders_unreadable` is 1 until the record is mended.

From the answer on, the copies of a candidate the node did not claim are **untrusted**. Every read the node makes of an origin passes
one check, whoever asks it, and is judged by the copies it names, those only a device would read included: a start that names a
condemned copy is refused, retryably, and asks for the artifact's current copies; a start that names another copy of the same object
runs. Candidates of an `enforce` condemnation are refused; those of an `observe` one only counted. With no condemnation a read costs one
lock and one insert, and the restore of a checkpoint the node holds reads no document for it.

A condemnation that was **decided before the node had it**, which a registration's answer carries, is held with no claims: the copies
are being deleted, and a claim would only make the node trust one. A condemnation the node holds that does not read trusts no copy at
all until it is purged.

The node reports condemnations held, condemned reads refused and condemned copies touched; enforcement waits for the last to stay at
zero.

## Fenced delete

A delete is fenced **where it lands**:

| Rule | Mechanism |
|---|---|
| A delete names one physical copy | The origin's key holds the copy ID: a delete of `objects/<name>.<c1>` can never remove `objects/<name>.<c2>` |
| A deleted copy never comes back under its key | A republication writes a new copy key; the store never references a condemned copy |
| A stale collector stops | Before each batch of at most `delete_concurrency` deletes, the collector reads its tenure; it sends no batch once its lease has less than a third of its TTL left, or once another holder's fence is higher |
| A delete of an absent key | Answers success: the copy is gone either way |

Where the origin supports a conditional delete (an entity tag or version), the collector also sends the
copy's recorded tag; a mismatch answers "not deleted" and the copy stays `condemned` for the next round.

### The delayed old collector

| Step | What happens | Why no data is lost |
|---|---|---|
| 1 | Collector C1 condemns copies, including `K.c1`, and starts deleting | `K.c1` is `condemned`: no record reaches it, and no new reference can be added to it |
| 2 | C1 stalls past its 60 s lease | — |
| 3 | C2 takes the tenure with a higher fence, deletes, purges and releases the nodes | `K.c1` is `deleted` |
| 4 | A node publishes `K` again; the store refuses to reference `K.c1`, so the node uploads `K.c2`; its record becomes ready | `K.c2` is a new key |
| 5 | C1's late delete of `K.c1` lands | It deletes nothing (the key is already gone), and it cannot reach `K.c2` |

The ready record names `K.c2`, which exists. An acceptance scenario drives this sequence
([implementation/acceptance.md](../implementation/acceptance.md#delayed-collector-delete)).

## Modes and rollout

| Mode | Effect |
|---|---|
| `dry_run` (default) | Records a ledger of what a round would condemn; tells no node; deletes nothing |
| `observe` | Runs the whole protocol (condemn, deliver, decide); deletes nothing; every node counts what touches a condemned copy (`agentrun_condemned_object_touches_total`) |
| `enforce` | Deletes doomed copies |

A new origin is rolled out to destructive collection in three steps
([operations/runbooks.md](../operations/runbooks.md#enable-collection-on-an-origin)):

1. Run `dry_run` until its ledger has been read.

2. Run `observe` until no node counts a touch of a condemned copy (`agentrun_condemned_object_touches_total` stays at zero) and
every admitted node answered every round.

3. Switch to `enforce`. The mode is the operator's to set; the collector keeps no count of observe rounds and refuses nothing
for the lack of one.

Every shipped configuration runs `dry_run`, as sandbox-lab's does: destructive collection is an operator's step for each
origin, never a default.

## Node-side collection

A node collects its own local copies with no protocol: each remover of a chain directory frees what
only it linked ([node/disks/chains.md](../node/disks/chains.md#release)); the disk guard evicts
refetchable bytes ([node/disks/roots.md](../node/disks/roots.md#accounting-by-filesystem)); the
publication store keeps an object while any record, chain or head on the node names it. A condemnation
a node records makes it forget nothing local: it only stops reading the condemned copies from the
origin.

**Reclaiming the publication store.** Every disk object is recorded in `rootfs_objects` with a time *before* it is published,
so an object a crash left unnamed is still a candidate. A lock file at the store's root, `.disk-activity.lock`, orders the
two sides with `flock`: every disk encoder (a cut's export, a publication's disk encode, a compaction) holds it shared and
non-blocking across its encode and its metadata commit; reclamation takes it exclusive and non-blocking, and skips the pass on
contention. Reclamation also runs only while the maintenance ledger is idle and no other collection runs. The lifecycle sweep
records the objects of the encode caches (`.delta-layers`, `.disk-folds`) as candidates, takes the candidates recorded more than
an hour ago, deletes each one no owner names, and prunes cache entries older than that hour. An unfinished cut does not block
the pass. The owners are the holders of the table [above](#on-the-node) that keep a record, and a record that does not read stops
the pass. Removal deletes the object, its
`rootfs_objects` row and exactly those entries of the peer inventory; an object is never typed by its file name.

A deleted snapshot's origin node is told once. After the control store moves the record `deleting`, the API server asks the node
that sealed it to release it (`POST /internal/v1/artifacts/{id}:release {tenant_id}`), best effort; the delete answers whatever the
node does. The node drops its artifact row and the records of what a handoff exported for it. A sandbox whose row still names the
checkpoint keeps its files until it ends. The sweep then removes the checkpoint directory and its hold once no row names them. A
node that misses the release keeps the copy until the disk guard evicts it, which it may because a `ready` artifact is
refetchable. A recovery checkpoint that its anchor lets go is owed to its origin and to every node that holds a copy, as a
`release_kept_copy` notice the admin worker delivers until it is answered.
