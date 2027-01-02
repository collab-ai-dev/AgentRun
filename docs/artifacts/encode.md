# Memory encode

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | How a checkpoint's memory becomes a portable chain: when the encode runs and who runs it, the singleflight, the selected result and the order of updates across the node's stores, the repair of a conflicting projection, failures and what a pending encode holds |
| Owner area | artifacts |
| Depends on | [node/memory/README.md](../node/memory/README.md#memory-chains), [node/store.md](../node/store.md), [artifacts/formats.md](formats.md#memory-chain-document), [artifacts/publication.md](publication.md) |

## What is encoded, and when

| Checkpoint | Encoded | Into |
|---|---|---|
| A layered checkpoint | By the control process, when it builds the publication's encode order; the chain is named only on that order, never on a row, and the control process keeps it for the publication's retries and encodes it again after its own restart | One generation over the chain of its lineage: each page the newest layer owns as data, and each page a layer owns as zero as given back. The encoder reads each page from the layer that holds it, in place through a read-only mapping of the layer's payload. |
| A standalone image (a template's base) | At publication, or at a startup build's seal | A seed, its objects named by content. It **starts with the empty generation** of its length: every page owned as zero, one bitmap object serving as both its bitmaps (the same for every chain of that length), and no data. Where the image holds data, one generation over it owns the pages of the image's data extents, each zero page among them as zero. A seed of the empty base itself is the empty generation alone ([node/memory/layers.md](../node/memory/layers.md#the-empty-base)) |
| The Diff of a running handoff's held capture after rounds | After the stop answered, before a reader needs it | An extension: one more generation over the last round, named by assigned names |
| A memory round | While the guest runs | One more generation over the round before |

A layered checkpoint's generation **keeps the runs its seal planned**: the encoder leaves out a page that is not zero and
equals the chain beneath only at the two ends of each run the layers own, and stores every page between, zero pages as
given back and every other page as data, even one equal to the page beneath. A restore of the published part maps each run
as one piece of its own, so a page left out inside a run would split it ([node/memory/capture.md](../node/memory/capture.md#run-cap-and-joins)).
The image of the chain beneath, which this node holds as the base of those layers, is what each page is compared with. Layers over
a memory device or over a filled part compare nothing, since the pages beneath could have to be fetched for it, and neither
does a handoff's generation. Measured (M-273): the part grew 4.6 % and the base's pieces at a restore fell from
317 to 186.

**An extension compares nothing**, neither a round's nor the stop's: it stores every page that its file holds, a zero page as
given back. To compare a page is to read it beneath, from generations that the guest's node may not hold, and a stop has no time
for it. What that costs an idle guest was measured (M-61): 43 % of the data pages an idle 1 GiB guest stored each minute equaled
the page beneath, 78 % with DAMON off.

**A handoff's encode compresses on `snapshot.encode_threads` (4) threads**, what a 512 MiB guest's frames need (a design goal): a
stopped guest waits for it. The process has one set of these threads for the memory frames and the disk layers of every round and
stop. A writer has at most as many frames given out as there are threads and writes them in their order, so the object is byte for
byte what one thread writes and has the same name. A frame that fails, or whose codec panics, fails its writer alone. Any other
encode compresses on the thread it runs on.

A capture whose memory is a Diff **answers before its memory is a chain**. Only a running handoff's held capture after rounds is a
Diff; every pause and fork source is Layered and has no pending encode. One over a chain that a pager served is encoded by whoever needs
its chain first: its publication, or a resume here ([node/memory/layers.md](../node/memory/layers.md#when-a-pager-serves)). Its seal checks
what can refuse the checkpoint (the parent chain readable and with room; the discarded pages; the read
record), and writes a **pending encode** in the transaction that commits the seal.

## Who runs the encode

The encode runs once, by the first of these:

| Who | When |
|---|---|
| The encode worker | After a held handoff capture commits, after a failure, and for each pending row at the node's start; one worker (an encode is one core of compression), the thread `engine-encodes` of the control process |
| A resume of the sandbox | It meets a checkpoint that names no chain, before it plans the restore |
| A restore from the artifact | A fork child, a rollback, a restore of a pause's checkpoint |
| A publication | Its encode order is built |

Each caller asks one **singleflight** keyed by the checkpoint's artifact ID: a caller that finds the
encode running waits for that run; a caller that finds nobody running encodes. A resume holds its sandbox's lock while it waits,
so **whoever runs the encode never waits for that lock**: where another call has the sandbox, step 4 below is left out, the row
stays `selected`, and the worker finishes it. The one that waited reads the selected result.

A resume or a restore that encoded is refused all the same, retryably, until the node has built an image of the chain: the diff
alone holds only the last pages ([node/memory/layers.md](../node/memory/layers.md#takeover)).

**Each sealed disk delta is encoded once.** The publication store keeps an index of the layers it encoded from sealed
deltas, at `<objects>/.delta-layers/<encoding>-<compression>-<encoder build>/<dev>-<ino>-<len>-<mtime>.<mtime_nsec>`, keyed
from the descriptor of the delta that is then encoded. A link or a hold of the delta keeps its key; a re-seal or a fold makes
a new file and so a new key. A later publication of a chain that holds the delta reuses the encoded layer, so a running
handoff's stop encodes only the last round's writes, and a lost index entry costs one encode again.

## The selected result

The node has two stores that commit separately: the sandbox's shard (the sandbox row) and the node
database (the artifact row and the pending encode row). An encode that wrote its chain to one and then
failed before the other, and was retried with new assigned names, would leave one checkpoint under two
chains. AgentRun therefore commits **one immutable selected result first**, and installs every other
place that names the chain (a **projection**) conditionally from it:

```
memory_encodes row: (artifact_id, owner, inputs, state, selected)
state:  pending -> selected -> installed

```

1. **Encode.** The encoder writes the generation's objects into the publication store under fresh
assigned names. Nothing names them yet: whoever encodes holds the store's activity lock until step 2 committed, so no reclaim
runs meanwhile.

2. **Select.** In one transaction of the node database: if the row is `pending`, set `selected` to the
chain's document and object list and the state to `selected`. If the row is already `selected`,
this encode lost: it adopts the selected result, and its own objects stay unnamed (the orphan sweep
removes them after `orphan_age_guard_secs`). If the row is gone, the checkpoint ended: write nothing.

3. **Install the artifact projection.** In one transaction of the node database: set the artifact
row's memory chain to the selected result where it is empty; leave it where it is equal; **repair**
it where it holds another chain (overwrite with the selected result, count
`agentrun_memory_encode_repairs_total`, log the two digests).

4. **Install the sandbox projection.** Under the shard's writer: where the sandbox row is paused at
this checkpoint, set its checkpoint's memory chain to the selected result where it is empty, leave it
where equal, repair it where different. Where the row has moved on, write nothing.

5. **Finish.** In one transaction of the node database: set the row `installed` and remove it.

Every step is idempotent and starts from the row. A crash after step 2 leaves a `selected` row: the
next caller, or the start-up pass over pending rows, runs steps 3 to 5 with the selected result and
never encodes again. A reader that needs the chain reads the selected result from the row where the
row exists, and from the artifact row otherwise: the artifact row is the truth once the row is gone.
No step holds two writers.

### The five-step case

| Step | sandbox-lab's order | AgentRun's order |
|---|---|---|
| 1 | Sandbox reference and artifact reference empty; a pending encode exists | The same |
| 2 | The shard commits chain A to the sandbox row | The node database commits A as the selected result; nothing else names A yet |
| 3 | A separate records transaction fails and rolls back: the artifact stays empty, the encode pending | The artifact install of A fails: the row stays `selected` with A |
| 4 | A retry produces chain B: assigned names differ | A retry finds the row `selected` and installs A; it never encodes |
| 5 | An update skips the non-empty sandbox reference: sandbox A, artifact B, no pending row | Artifact A, sandbox A, row removed |

A crash before step 2 committed leaves the row `pending`: no projection names the first encode's
chain, a retry encodes B and selects B, and only B is ever installed.

## Ending with the paused state

A pause's pending row ends with the paused state, in the transaction that ends it, as its archive
does: a sandbox that is killed or resumed elsewhere leaves no work behind, and an encode that finishes
after that writes nothing (step 2 finds no row). A fork source's row ends with its artifact. A sandbox
has at most one row owned by a pause, and one row for each fork it was the source of.

## Failures

An encode fails only as a disk or a store does: the seal refused the rest. The worker tries again after
1 s, then after twice as long each time, six times in about a minute; then it waits until a caller asks. A start of the node
counts anew. A caller that needs the chain tries at once. A checkpoint whose encode keeps failing stays paused with its inputs and the last
reason. A resume, a child's restore or a publication fails with that reason as `artifact_unavailable`,
retryable, until the cause is gone. A kill ends the row.

## What a pending encode holds

| Held | Why | Until |
|---|---|---|
| The parent chain's objects in the hydration store (a hold the pause takes before its launch is released) | A chain at its target depth is folded: the encode reads the newest generations the node holds whole, and nothing else would keep them once the guest's backing is gone | The row ends; the worker lets go of the holds whose row is gone within 30 s; a starting node takes the holds again |
| The parent chain and the selected one against the collector and the node's own reclaim | Both are on the node's list of holders ([artifacts/collection.md](collection.md#on-the-node)); the chain a settled encode installed stays on it with its checkpoint | The row ends; the installed chain: the checkpoint goes |
| The checkpoint and its parent artifact against the sweep | The sweep protects what a pending row names | The row ends |

## Metrics

| Metric | Meaning |
|---|---|
| `agentrun_memory_encode_total`, `agentrun_memory_encode_failed_total` | Encodes that selected a chain, and that failed |
| `agentrun_memory_encode_repairs_total` | Projections repaired from a selected result |
| `agentrun_memory_encode_pending` | Encodes the node owes |
| `agentrun_memory_encode_given_up` | Those of them that the worker tries no more (alert: a checkpoint's memory is not portable, and the log names it with the reason) |
| `agentrun_memory_encode_oldest_pending_seconds` | How long the oldest of them has been owed |

The worker sets the three gauges after each of its passes, which are 30 s apart at most; no scrape reads the store.
