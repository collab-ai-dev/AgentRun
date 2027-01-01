# Open questions: mobility and protection

| Field | Value |
|---|---|
| Status | Register. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The gaps handoffs, migrations, protection and the rounds of a running handoff met, with the reading each took |
| Owner area | decisions |
| Depends on | [decisions/open-questions.md](open-questions.md), [decisions/register.md](register.md) |

A part of [open-questions.md](open-questions.md). Each entry is a gap or a conflict that an implementation step met in this design; **Meanwhile** or **Reading taken** names what the implementation does until the owning page decides it.

## Found while building mobility and protection

### The handoff's closure between the peers

[decisions/migration.md](migration.md#mg-3-peers-only) moves a handoff's bytes only over the peer transport, and the target imports the
closure from the source (`artifacts/{id}:hold`). The remote process carries the import (`import_peer`) and the provider, but a node does not
state its peer endpoint to the cell yet (the range provider section of its facts, `ranges:discover`), so no target can name the source as a
peer. **Meanwhile**, for availability (a move that works where the peers are not stated, and a closure that outlives its source): the
handoff's publication is the archive's (the handoff class, ahead of every background job) and stores its objects in the origin; the
commit carries the durable location beside the holders; the target's hold checks the closure's CPU template and deadline; the restore
reads the closure through the origin, as an archived resume does. The cost is the origin's write on the stop's path, which MG-3 removed;
what changes when the peers are stated is the hold (an import from the named holder) and the restore's read (the imported attempt).

### A paused handoff's target and its activation

[lifecycle/migration.md](../lifecycle/migration.md#paused-transfer) has the target of a paused transfer install the checkpoint and keep
the sandbox paused "and start no VM". **Meanwhile**: the target restores the checkpoint and pauses the run at once on its own checkpoint
(its archive delay armed from the restore's plan), so it briefly runs the guest; a restore answered `paused` at the attempt's tenancy is
`running` to `restore-status`, which is what the handoff's confirm reads. Installing a paused row from the fetched closure without a VM
needs the start path's row to be written from a remote checkpoint's record.

### Which operations a handoff's attempts restore under

The handoff plan names one `restore_operation_id`, and a later attempt of the recovery is assigned an operation of its own, but no page
derives either. **Reading taken**: the `n`-th attempt (from 0) restores under the resume attempt of the migration's operation at `n + 1`,
and its execution is that attempt's resume execution, so any replica's `advance` names the same attempt and a confirm names its run.

### When an evacuation's node counts as drained by its operator

[lifecycle/migration.md](../lifecycle/migration.md#evacuation) refuses an evacuation unless the API server "sees it drained by its
operator", and a node's `draining` fact is set by any fence, so it does not say who drained it. **Reading taken**: the API server reads
the operator's drain from the node's live placement stream (`drain_progress` other than open). It refuses an evacuation of a node whose
stream shows no such drain with `409 lifecycle_conflict`, and answers `503 owner_unavailable` where it holds no live stream of the node,
since it cannot tell. A drain reaches the stream a moment after its call answers, so a caller that evacuates at once may meet the 409 and
asks again. The admin worker's sweep still starts no migration while the node's held stream shows its admission open. An evacuation that
ends records what the last fresh look saw left on the node.

### The migration settings of a cell

[operations/configuration.md](../operations/configuration.md#migration) lists the settings with start values and "none has a built-in
default". **Reading taken**: they are keys of the API server's `[migration]` section beside its token file; a section that states none
admits the migrator and refuses every migration and evacuation as not offered; one that states some must state all, and a contradiction
(`rounds_secs + stop_timeout_secs >= deadline_secs`, `hold_margin_secs < restore_lease_secs`, more than 32 rounds) refuses the start.

### What tells a migration that a handoff rolled back

The rollback reports an outcome (`archives:fail`'s `outcome`), while `archives:fail` names an archived pause's operation and a failure from
the archive's list. **Reading taken**: a handoff's `archives:fail` names the migration as its operation; the API server ends that
migration with the reason its failure maps to (`expired` is `stop_timeout`, `publication_failed` is `source_failed`, `target_failed` is
`target_failed`, `resumed` is `aborted`, `not_converging` is `not_converging`) and the outcome given; a migration whose handoff committed
stays the store's to settle.

### Whether a record says it survives a node failure

The public `survives_node_failure` follows the sandbox's replica period, which a node record did not carry. **Reading taken**: the node
record carries the run's `replica_period_secs` (added to the internal schema), and the public record answers `true` where it is set.

## Found while building the rounds of a running handoff

### What carries a round's memory to the checkpoint

[lifecycle/migration.md](../lifecycle/migration.md#4-rounds-while-the-guest-runs) and
[node/memory/capture.md](../node/memory/capture.md#the-stop-after-rounds) encode each round as one more generation of a chain
named for the handoff's checkpoint, and the held capture's Diff over that chain as a pending encode. No publisher encodes a
generation above a seed yet (the publication encodes a whole image only, and publishes any other memory as a blob of the closure),
and a held capture taken after rounds holds only the pages written since the last round. A checkpoint whose rounds no chain
carries would lose their pages. **Meanwhile**: the publisher states whether it carries rounds (`Publication::encodes_rounds`); a
handoff takes rounds only where it does and its closure goes to its peers, and every other handoff takes none and its stop
captures every page. The node's rounds (harvest, root cut, encode seam, `archives:handoff-round`, the stop rules, give back,
record and recovery) run against a publisher that encodes them, and the remote process encodes each round and the stop over the
rounds' chain ([where the rounds are encoded](#where-the-rounds-are-encoded)).

### Smaller readings of the rounds

- The rounds run before the guest's `before_checkpoint` hook: an application that holds its writes for the hook would else stand
  still for all the rounds, which last up to minutes. What the hook writes is in the stop, and a hook that writes more than a round
  lengthens it. Rounds that abort asked the guest for nothing, so no `source_resumed` runs. **Option not taken**: the hook first and
  one more round after it, which would shorten the stop of a hook that writes much and lengthen the standstill of every other.
- A round's target fetch that fails (the cell or the target refused it, or no answer came) is no round that failed: its generation
  stays in the chain, and the next round's fetch brings it. Only the last round decides: where the target refused that one, every
  round is given back and the move fails before its stop, whatever `on_timeout` says, since a stop would wait for a target that
  takes nothing. **Option not taken**: a stop that captures every page, for as long as the rounds were there to save.
- A peer answers `busy` to a caller its view of the members does not name yet; the view trails the cell by a refresh (asked
  every 2 s), so a target whose node joined or started again moments ago meets it. **Reading taken**: a read that has one peer to
  ask (a round's fetch, and a closure's import where the hold names one holder) asks again while answered busy, the pause doubling
  from 50 ms to 500 ms, until its deadline. An import with another holder to try does not: a busy holder that held it to its
  deadline would starve the next one. Rounds that cannot be given back refuse the capture:
  the guest runs on and the migration is told `source_failed`, `running_on_source`.
- A root cut a driver refuses as unsupported (the root is no local chain) ends the cuts and the rounds go on; any other refusal is
  read as no room in the root's chain and ends the rounds `deepest`. Each cut takes an operation of its own, since a driver names
  the sealed delta by it.
- The record of the rounds is a file beside the checkpoint's staging directory, written by rename after each round and before
  each harvest. Recovery's run of the pause reads it: a round in flight disagrees with what the VMM may hold, so the capture is
  refused and the guest runs on (`running_on_source`); a whole record has its rounds given back, and the move ends as after a round
  that could not be taken: before its stop where the plan aborts, else with a stop that captures every page.

## Found while building the encode of a running handoff's rounds

### Which guests take rounds, and what the first round lies over

[node/memory/capture.md](../node/memory/capture.md#rounds) encodes each round as one more generation over the round before. It
encodes the first round over the chain the guest was paged from, over its lineage's chain, or over the chain of no page
written for a booted guest. **Reading taken**: the first round lies over the chain of the memory the guest's written-page
record starts at, and the node records that memory in the row's `memory` section ("where the guest's memory came from at
its latest start"):

| The guest | `memory` | Its first round |
|---|---|---|
| Booted from a template, or booted cold over a filesystem-only checkpoint | `{"from": "boot"}` | A seed in which each page it did not copy reads as zero: the extension over the chain of no page written, with that chain folded in |
| Restored from a checkpoint (a create from a snapshot, a handoff's target, a resume, a rollback) | `{"from": "checkpoint", "checkpoint": "<id>"}` | One more generation over that checkpoint's memory chain |
| Taken from warm stock | `{"from": "warm"}` | None: the stop captures every page |
| Captured while running (a snapshot, a replica round) since its start | `captured` names the capture's checkpoint | One more generation over that checkpoint's memory chain |

The record a VMM keeps of the written pages starts again at each capture after which the guest runs on, so the capture's
checkpoint, not the start, is what the first round lies over. The `snapshotting` commit names the capture in flight
(`capturing`); the seal that records its checkpoint moves it to `captured`. A capture that fails leaves `capturing` set:
whether its VMM cleared its record is not known, so the guest takes no round until its next start or its next sealed
capture. A row that records no `memory` (written before this reading) takes no round.

The first round lies over a checkpoint's chain only where all of these hold, else the guest takes no round and its stop
captures every page:

- the node knows a chain of the checkpoint's whole memory, its local layers included: the four chains it may take, and
  their order, are in [node/memory/capture.md](../node/memory/capture.md#what-the-first-round-lies-over). A checkpoint
  that lies over a served closure carries that closure's record; the chain in it holds none of the checkpoint's own layers;
- the node's publication store holds the chain's document and every object it names, so the target can fetch them from
  this node as its peer. A chain with no room for one round and the stop (`max_generation_depth`) folds into the round
  ([lifecycle/migration.md](../lifecycle/migration.md), step 7).

The round's document keeps the chain's regions, VMM and state, and the stop's generation names its own. A generation over a
chain of another checkpoint is encoded only with the encode told so (`lineage`). Whose that checkpoint is does not matter: a
guest that started from another tenant's template (a published one, or one granted to its tenant) moves, is archived and is
published like any other, and its chain names the template's objects beside its own. Its tenant could read them when the guest
started, and the control store asks the same of every artifact it makes ready. Warm stock stays out: its row does not say which captures its stock went through before the take.
The backends need no change: Firecracker's first harvest of a VM on pagemap joins the pagemap's private pages, and Cloud
Hypervisor's first round adds the private ranges of the pagemap its restore lent, so a restored guest's first round holds
every page it wrote since its restore.

### Where the rounds are encoded

The publisher that carries rounds is the node's remote publisher. **Reading taken**: the remote process encodes each round,
and the stop over the rounds, as two more publication steps the control process orders over `Publish`: `round` and
`stop` ([contracts/node-channels.md](../contracts/node-channels.md#records-carried-as-json)). They belong to no publication
job: the handoff's checkpoint has no job while its rounds run, and the stop's encode is asked while its job is planned. So
each runs at once, outside any job's fence, keeps no record, and answers `generation` with the chain. Every generation is
named by its content, so a step asked again encodes the same objects and answers the same chain: the control process asks
a step again while the remote process answers a retryable refusal (a restart), backing off from 100 ms to 1 s, for at most
10 s, and a round still failing then gives every round back as any round does that the source cannot take or encode. The round's pages go into the node's
publication store under `snapshot.memory_object_compression` and the root's chain at the round's cut under
`snapshot.disk_object_compression`. The control process keeps only the checks it makes of that store before a round (the
chain a restored guest's first round lies over). The format of a round's owned runs moved to `agentrun-chains`, which
the backends and the publication both depend on. A root over a base that is not a file, or one that does not encode,
leaves the round's `rootfs_chain` empty, and the target fetches the disk at the stop. The memory generations are named by
content, not by assigned names. A generation encoded again names the same objects, so a retry needs no selected result.
A round's document names a placeholder VMM (`rounds`) and an empty VMM state. The stop's generation names the capture's
regions, VMM and state.

### What a round owns

A round's generation owns the pages its copy wrote. The backend writes each copied page at its image offset into a sparse
file of the image's length, `round.memory`, and names the byte runs it wrote in `round.owned` beside it: an 8-byte magic,
then each run's start and end as little-endian `u64`s, sorted and disjoint, written whole under a temporary name and renamed.
The backend knows these offsets because it wrote them, so the round needs neither the backend's memory layout nor a
filesystem that shows holes. A page the copy could not read (the guest gave it back) is in no run, so it keeps the page
beneath. Firecracker, Cloud Hypervisor and the simulated backend name their runs (the simulated guest holds no bytes: its
round names its first pages, which read as zero). **Reading taken**: a round whose directory holds no `round.owned` owns the
pages its file holds data in, as before; only a filesystem that shows holes page by page can say this, so such an extension
is refused on any other. A 16-page probe checks this; the node runs it once at start on the directory of the rounds' files
and logs a filesystem that fails it. Cloud Hypervisor's round file is `round.memory` like the others, sized to its saved
ranges end to end. Each round leaves one generation free for the stop and is refused where none would stay.

### The stop over the rounds

When the held capture is taken, the record of the rounds names their chain. The node then owes a pending encode for the
checkpoint (`memory_encodes`, owned by the pause), whose record names that chain as its parent. A record that names
another checkpoint, or a round still in flight, ends the seal: the VM ends and the run fails, rather than publishing memory
that is short. When the archive builds the publication's order, the publisher encodes the capture's diff as the last
generation over the rounds' chain, and the order carries it as sealed, standing for the diff file. The backend states the
diff's layout through a new driver call, `memory_diff_layout`, which Firecracker answers from its manifest. An encode that
fails refuses the ensure as `artifact_unavailable`, and the archive tries again. A diff is never published as a blob,
because a blob would lose the rounds' pages.

## Found while giving the simulated backend memory chains

### A chained memory on a node that serves no memory device

[node/remote-process.md](../node/remote-process.md) has a node that serves no remote memory refuse a paged guest's
import, and the restore of a closure whose memory the publication stores as a chain needs a memory device. A node whose
remote process presents no device (any macOS node, a Linux node without ublk) then cannot be a handoff's target for any
guest whose memory was encoded, although it lays every published disk out. **Reading taken**: such a node lays the memory
out as it lays a disk out. Before the closure is placed, the remote process flattens the chain into the file the chain
stands for (the flatten of the image catalog, with no part and no device). It reads the chain's objects from the
publication store where a peer import or this node's publication left them whole, and from the hydration of a fetch
beside the staging otherwise, each fetched by the copy the root grants. The file is sealed read-only and the closure
keeps no served record, so the restore maps an image: that file, whichever name it has, which is `memory.base` for a
checkpoint taken as layers and the backend's own memory file otherwise. A chain that does not decode is refused before anything is fetched.
The cost is the decode's writes of the non-zero pages inside the restore's budget, where a device would page them in.

### What the simulated backend states of its memory

The simulated backend answers `memory_image`, `memory_layers_layout` and `memory_diff_layout` from its checkpoint's
manifest by the form the capture asked, as Firecracker answers from its own: one region of the guest's size from guest
address 0, the state file beside it, the backend named `simulated` and the restore format its layout tag. Its memory file
holds a placeholder page and holes past it, so a published simulated checkpoint carries one data page of memory. A
checkpoint written before the form was recorded states no layout, and its memory stays a blob.

### How a handoff's disk layers reach a peer

[artifacts/formats.md](../artifacts/formats.md) gives a layer of a guest's sealed delta an assigned name, and a peer serves
an object only by its digest, so a peers-only handoff whose disk is published as a chain cannot import its delta layers.
The target then reads them from an origin that never had them. **Reading taken**: a published checkpoint's held drive
chain names each delta's layer by its content. The encode hashes the written data it already reads back, and the store
indexes the content-named layer apart from an assigned one of the same delta. Templates and cuts keep assigned names.
A backing on the target reads whole the objects its hold installed beside the imports root (`<data>/published/objects`),
as the import itself does, besides the hydration and publication stores.

### A guest restored over a memory device, paused and resumed

[node/memory/README.md](../node/memory/README.md#memory-forms-of-a-checkpoint) makes every pause of a guest restored over a
memory device Layered, and [layers.md](../node/memory/layers.md#files-of-a-layered-guest) names its `memory.base` as a symlink to
the device's node. A delta engine reads a raw base only at the disk's exact length, which a device node does not state, and the
remote parts that would carry the served chain are not built. **Reading taken**: the restore binds the device as a disk's served
device is bound. A `memory.device` alias links the node, a `memory.base` device descriptor names the alias and the device's
incarnation, and the writer stands on the descriptor. The device ends with the VMM, so the seal keeps the layer as the VMM wrote
it, with no plan copying gap pages from the base. The checkpoint keeps no base. Instead it carries the closure's served record,
which the run directory keeps from its layout, so a restore opens the closure's devices again: disks lay their held chain over
the device, and memory lays its held layers over it.

Such a checkpoint is published as extensions of the closure's chains. **Reading taken**: before it sends or rounds anything
over a closure, the node holds the closure's chains whole in its publication store. It writes each chain's document from the
served record and links each object the store lacks from the node's other stores where one holds it whole: a closure imported
from a peer lies beside the imports root and in the hydration store, and the copies its root names never reached the origin. Only
what no store of the node holds is fetched from the durable origin, by the copy the closure's grants name. An object the
publication stores only at the origin (a pushed template's) is named in the handoff's root by that same granted copy, so the target can
fetch it. A node that cannot hold those chains refuses the move before it stops the guest; a publication that still cannot start after the
stop rolls the handoff back at once as `source_failed`, never retried with the guest stopped. The seal
stands a hole of the chain's size for `memory.base` and for the image of each drive whose held chain lies over a served disk,
so the artifact's layout names the file each chain stands for. The memory's held layers are encoded as one generation over the
chain the device served, published as a sealed chain; a drive's sealed deltas become content-named layers over the served
disk's chain. Memory over a served chain that no plan extends refuses the publication: it is never sent as its hole. A target
drops a served record the closure carries, which names the source's devices, and writes its own from the root it imported. A
guest running over the devices takes its rounds over the served chain.

The closure carries every layer of the served disk's chain besides its new ones, as the memory chain's objects are carried:
nothing says which of them an origin was ever sent, and a layer an earlier handoff exported was sent to none. Left out, such a
layer was lost to a target that had reclaimed its own copy, and to every reader of an archive once the nodes let theirs go. A
target links the layers it holds, and an archive's `copies:present` finds those the origin holds, so a layer moves only where
it is missing. A layer named by assignment, which no peer serves, needs the origin's copy the closure's grants name: a handoff
without one is refused.

## Found while running the simulated migrations on a filesystem that shows no holes

### What the stop over the rounds owns

[What a round owns](#what-a-round-owns) has a round own the runs its backend names in `round.owned`, so a round needs no
filesystem that shows holes, but [the stop over the rounds](#the-stop-over-the-rounds) said nothing of what the stop's
generation owns: the encode took the diff file's data runs, which it refuses on a filesystem that shows no holes page by page
(macOS's). Since a held capture after rounds is a diff encoded over the rounds' chain before any plan that takes its file
whole, every simulated migration with rounds on such a filesystem held its publication forever: the source never emptied and
the target never ran. The simulated backend also wrote the form the node asked (an image, for a booted guest's first
capture) where Firecracker writes a diff. **Reading taken**: the stop's generation owns the runs its backend names beside
its diff in the round's format (`round.owned` in the capture's directory), else its file's data runs, as a round's does. The
simulated backend writes a held capture taken after rounds as a diff whatever form was asked, as Firecracker does, and names
the runs it wrote (its first page, where the placeholder lies). Firecracker names none: its diff is sparse, and the
filesystems a node runs on show holes.

## Found while running the managed cell's migrations

### Where a restore finds an inline network policy

[artifacts/README.md](../artifacts/README.md) has a pause of a sandbox with an inline network policy add the compiled document to its
closure as `network-policy`, which a restore reads before it asks the control plane. **Reading taken**: both sources stand. The commit
of an archive, a replica or a fork source also carries the inline document its run was bound to, so the control store holds the content
by its digest. A node that is sent a restore under an inline policy it does not hold reads it from the checkpoint's closure, else from
its cell, checks it against its digest and binds it before it starts the guest. A restore whose policy nobody holds is refused as
`network_unavailable`, and its guest never runs with no network or with another policy. The member is written by every capture, not by a
pause alone: a fork's children and a snapshot's restores need it as much. A capture that cannot find the document goes on without it,
since the cell is a second source.

### What a usage answer says of a run whose traffic nobody counts

[node/network/egress-workers.md](../node/network/egress-workers.md#usage) answers no traffic where counters cannot be read. **Reading
taken**: the usage view leaves its network part out for such a run, as it does for the guest's part of a guest that does not answer, and
never answers zeros. The node waits at most 1 s for the worker.

### Which deadline a moved run keeps

[lifecycle/migration.md](../lifecycle/migration.md#7-advance-and-confirm) keeps a moved run's deadline, "not restarted", but the source's
row is paused at the commit and a paused row has no deadline. **Reading taken**: the source records the deadline its run had at the stop
beside the handoff, so a commit sent again after a restart still states it, and the target runs under that deadline (at least 1 s
ahead). The sandbox's `ttl_secs` stays what its lifecycle says, so a later resume starts the whole TTL again.

### A handoff to a source whose control process restarts

[lifecycle/migration.md](../lifecycle/migration.md#rollback-on-the-source) states what a refused pause does and what a source's
restart does to a handoff that began, but not what a pause that never reached the source does. Each such pause failed its migration as
`source_failed`: draining a node while its control process restarted, as an update does, left a failure in the evacuation's row for each
move it was starting and tried it again 60 s later. **Reading taken**, for availability: a call that never had a connection, or that the
source refused because it recovers, began nothing, so the task sends the same pause again under the same operation, every 500 ms for at
most 30 s ([lifecycle/migration.md](../lifecycle/migration.md#3-the-handoff-plan)). The target's room waits under its hold, whose ceiling is
minutes away. A pause that was sent and got no answer still fails its migration at once, because the source may be running it. The
resends live in the task alone: an API server that dies among them leaves the migration to its deadline, as before.
