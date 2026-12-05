# Open questions: mobility and protection

| Field | Value |
|---|---|
| Status | Register. Proposed target design; no implementation exists. |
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
operator", but an API server holds no fact stream. **Reading taken**: the API server refuses an evacuation only for a cell that states no
migration settings or a node it does not admit; the admin worker's sweep starts no migration while the node's held stream shows its
admission open (and records since when), which is where the drain is seen.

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
record and recovery) run against a publisher that encodes them; the remote process's encode of a round and of the stop over the
rounds' chain is still open.

### Smaller readings of the rounds

- The rounds run after the guest's `before_checkpoint` hook and before the `pausing` commit, so the hook's writes are in the
  rounds; rounds that abort run `source_resumed`, as an aborted hook does.
- A round's target fetch that fails (the cell or the target refused it, or no answer came) is a round that failed: every round is
  given back and the stop captures every page, rather than failing the move.
- A peer answers `busy` to a caller its view of the members does not name yet; the view trails the cell by a refresh (asked
  every 2 s), so a target whose node joined moments ago meets it. **Reading taken**: a round's fetch has no other holder, so its
  chain document is asked again while answered busy, the pause doubling from 100 ms to 1 s, for at most 5 s and never past the
  fetch's deadline (its objects' range reads already ask again until the deadline). A closure's import from a holder does not:
  the next holder, then the origin, is tried, and a busy holder that held the import to its deadline would starve them. Rounds that cannot be given back refuse the capture:
  the guest runs on and the migration is told `source_failed`, `running_on_source`.
- A root cut a driver refuses as unsupported (the root is no local chain) ends the cuts and the rounds go on; any other refusal is
  read as no room in the root's chain and ends the rounds `deepest`. Each cut takes an operation of its own, since a driver names
  the sealed delta by it.
- The record of the rounds is a file beside the checkpoint's staging directory, written by rename after each round and before
  each harvest. Recovery's run of the pause reads it: a round in flight disagrees with what the VMM may hold, so the capture is
  refused and the guest runs on (`running_on_source`); a whole record has its rounds given back and the stop captures every page.

## Found while building the encode of a running handoff's rounds

### Which guests take rounds, and what the first round lies over

[node/memory/capture.md](../node/memory/capture.md#rounds) encodes each round as one more generation over the round before. It
encodes the first round over the chain the guest was paged from, over its lineage's chain, or over the chain of no page
written for a booted guest. A running node does not name the chain a restored guest was paged from. **Reading taken**: only
a guest whose memory is a booted guest's takes rounds: a boot of a template, served neither from a warm stock nor from a
checkpoint, and never paused since. Its first round holds every page it wrote since it booted, so it is encoded as a seed in
which each page it did not copy reads as zero. That is the extension over the chain of no page written, with that chain
folded in. Every other running handoff takes no round, and its stop captures every page, as for the guests the design
already lists.

### Where the rounds are encoded

The publisher that carries rounds is the node's remote publisher. It encodes each round into the node's publication store,
the one the remote process reads: the memory under `snapshot.memory_object_compression` and the root's chain at the
round's cut under `snapshot.disk_object_compression`. A root over a base that is not a file, or one that does not encode,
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
keeps no served record, so the restore maps an image. A chain that does not decode is refused before anything is fetched.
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
the device, and memory lays its held layers over it. Publishing such a checkpoint as an extension of the served chain is not
built; its memory takes the blob path.
