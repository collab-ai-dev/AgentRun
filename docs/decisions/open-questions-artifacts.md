# Open questions: artifacts, publication and remote reads

| Field | Value |
|---|---|
| Status | Register. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The gaps publication, toolkits, the standalone catalogs, remote reads, the portable formats and the encode of layered memory met, with the reading each took |
| Owner area | decisions |
| Depends on | [decisions/open-questions.md](open-questions.md), [decisions/register.md](register.md) |

A part of [open-questions.md](open-questions.md). Each entry is a gap or a conflict that an implementation step met in this design; **Meanwhile** or **Reading taken** names what the implementation does until the owning page decides it.

## Found while validating on Linux

### A link target of 4,096 bytes

[artifacts/template-images.md](../artifacts/template-images.md) reads symbolic links of at most 4,096 bytes, and the EROFS
writer keeps such a target whole. Linux reads a link target back cut to 4,095 bytes (its path limit less the terminating
NUL), so a guest sees a link one byte shorter than the layer named. **Meanwhile**: the writer keeps what the layer holds;
the kernel checks of the images expect the cut target. Owner: none; the image build may instead refuse a target longer
than 4,095 bytes.

### A ZFile block that does not compress

The OverlayBD differential of [artifacts/formats.md](../artifacts/formats.md#interoperability) runs AgentRun's ZFiles
through the pinned upstream release (1.0.18). A 64 KiB block that LZ4 cannot shrink is written as LZ4's bound
(65,794 bytes for the corpus's incompressible block), and upstream's reader refuses it ("inner buffer offset (0) +
compressed size (65794) overflow"); at 4 KiB the same data reads. The format names no stored (uncompressed) block.
Upstream's reader holds a frame in a 65,536-byte buffer, and no LZ4 frame of 64 KiB that does not compress fits it:
upstream's own writer writes the same frame, and its own reader refuses it. **Reading taken**: the writer keeps
LZ4's output (as upstream's does) and the format adds no stored block; a disk layer is written at 16 KiB, where every
frame fits upstream's buffer, and a memory generation's 64 KiB frames are read only by AgentRun. The differential's
64 KiB extraction passes where upstream reads AgentRun's ZFile, or refuses its own ZFile of the same layer alike.
Owner: none; a stored block would need upstream to read one first.

## Found while building publication, toolkits and the standalone catalogs

### What a standalone node answers for the catalogs it keeps nothing in

[contracts/api/README.md](../contracts/api/README.md#surfaces) gives a standalone node the cell's routes "for what it can do" and
`unsupported_combination` for the rest, but does not say which of the catalogs a standalone node can read. **Reading taken**, for
availability (a client that lists before it acts keeps working against either surface): `GET /v1/templates` (the caller's own registered
names: a standalone node has none, its templates being bare names of its configuration), `GET /v1/network-policies` (it binds the inline
document alone) and `GET /v1/toolkits` (a build needs the cell's settlement) answer an empty page; a registered template's `GET` and
`versions` answer `404`; every write of those catalogs, and an export, answers `unsupported_combination`. `GET /v1/snapshots` lists the
tenant's `snapshot` checkpoints the node sealed, and a delete releases one and answers its final record `purged`; a repeat of a delete
after the release answers `404`, since the node keeps no tombstone. A sandbox's `network-policy`, `usage`, `exports` and
`diagnostics/sentry-dumps` are served from the engine on both surfaces.

### A run's binding revision before any live update, and usage a backend cannot read

[contracts/api/sandboxes.md](../contracts/api/sandboxes.md#network-policy) reads a run's desired, prepared, active and last-applied
revisions, and the record already answers `binding_revision: 1`. **Reading taken**: a run's binding is revision 1, `applied`, until a live
update moves the row's recorded revision; a run with no native network answers the digest of the empty binding its record states. A
read of a sandbox that is not running is `409`. For usage, a VM the node holds whose backend has no reading of its leaf answers zero host
counters rather than refusing the guest's part; a guest that does not answer within 5 s leaves `guest` out.

### The toolkit image's writer, and the children's command lines

[node/toolkits-and-exports.md](../node/toolkits-and-exports.md#build) runs `mkfs.erofs --tar=f` over the filtered stream. **Reading
taken**, as the template layers already do: the builder's own EROFS writer, which writes the same profile (4,096-byte blocks, no inline
data, no extra devices), deterministic from the operation's UUIDv5 (OID namespace) and the `ar-noinline` label, on every host the node
builds on. The filter also refuses a name a layer would read as a whiteout (`.wh.`), and keeps FIFOs. The pages name the children
`agentrund toolkit-build` and `agentrund layer-encode` but not their flags: `toolkit-build --operation UUID --out FILE --work DIR
[--owner UID:GID] [--max-image-bytes N]` reads the source's tar on standard input; `layer-encode --plan FILE --out FILE --direct-out FILE`
reads a JSON plan (the cut's chain directory, its newest sealed delta, the base image, the image the guest mounts, and the layers that are its devices); both take
`--netns PATH --user UID:GID --heap-mib N` and print one JSON line.

### A layer from a sandbox: a copied-up file's other names

[artifacts/template-images.md](../artifacts/template-images.md#layers-from-a-sandbox) gives the copy of a file of several names each name
that the guest still sees. **Reading taken**: the copies are the entries of `work/index/`, which is what the guest's kernel itself goes by
(`index=on`); `trusted.overlay.origin` on an upper file is not read, since a copy whose own name is gone has no upper file. After the walk
of `upper/`, the encoder walks the version's mounted image once (bounded by the encode's entry bound; not at all where the index is empty
and no such file is in a directory that moved) for the names of each such file, and writes each name the merged view still shows (no upper
entry at it; every upper ancestor a plain directory, neither opaque nor moved) as a hard link to the copy, first writing each parent the
layer does not name with the version's attributes. A copy with no upper name is written whole at the first of them. The encoder keeps the
links among the upper's own names (a second name of one disk inode is a hard link to the first), of links and FIFOs too.

### The warm-up's two forms

[node/control-process.md](../node/control-process.md#warm-up-run) gives `--warm-up-templates <file>` and `--warm-up-toolkits <file>` and
starts "no control-plane client", while [operations/runbooks.md](../operations/runbooks.md#warm-up-a-node) runs the flags with no file and
"reads the cell's pushed set". **Reading taken**: each flag's file is optional; a set named by no file is read once from the cell's internal
read of it (`/internal/v1/templates/distributed`, `/internal/v1/toolkits/pushed`) with the node's token, which no other client of the run
uses. The run binds the control listener, fetches each pushed toolkit image through the remote process (which must run: start its unit
first) and checks its digest. A distributed template of another backend or of an origin the node does not read is refused; at `head` its
documents are read, and at any other level its root and images are decoded into the decoded store and its pinned tools image and kernel
placed in the tools pool, as a start's pull fetches them, so its first start fetches nothing. **Meanwhile**: the warm-up composes no
engine, so the template's record is installed by that first start (the holdings section names it from then on), the `hot` level holds the
whole disk as `disk` does, and no startup checkpoint is held; the refusal of a store that holds a sandbox is not checked yet.

### The codec of a memory generation and of a disk layer

[artifacts/formats.md](../artifacts/formats.md) makes `zstd:1` a memory generation's default and allows `zstd:N` (1 to 22) for disk
layers, while [operations/configuration.md](../operations/configuration.md#the-node-file) lists `snapshot.disk_object_compression` as
`lz4` or `none` and no memory setting. **Reading taken**: both settings, and a publication order's compression, take `lz4`, `zstd:N` or
`none`; the memory default is `zstd:1` and the disk default `lz4`; `agentrun-remote-image --object-compression` takes `zstd:N` too.

### Which layers a pause folds at the memory chain's limit

[node/memory/layers.md](../node/memory/layers.md#memory-chain-folds) has a pause fold a hold's memory chain "only at `MAX_LAYERS`", and a fold
join "only the local layers above the newest remote part", without saying which of them. The node folded nothing, so the pause after a
layered guest's 31st restore left a chain of 32 layers that no writer could stand on. **Reading taken**: once the held chain is 32 sealed
layers deep, the pause folds the local layers above the newest remote or filled part by the hold's tiers (`fold_fanin`, `hold_most`), as a
disk hold's are; the first such fold takes every local layer (one level), later ones only the layers sealed since, so a block is copied
about once per tier. The background fold at `FOLD_AT` (below) keeps a running chain short, so this fold is the backstop.

## Found while building remote reads (M6)

### Who writes a served disk's device descriptor

[node/disks/roots.md](../node/disks/roots.md#served-bases) has the owner record name "the device and its descriptor", and
[node/disks/format.md](../node/disks/format.md#device-descriptor) makes the descriptor's inode the device's lease, linked into each VM's
chain directory. The remote process's owner record names the block device in both places. **Reading taken**: the control process writes
the descriptor itself in the run's chain directory, from the identity of the descriptor the open handed over (number, size and disk
sequence read with the block ioctls), with an alias that links the device node and the chain document's digest as its content; the
writer stands on it. The descriptor the run holds is the node's lease of that incarnation. **Meanwhile**: the remote process keeps no
count of descriptor links; a root device retires when its backing closes.

### A memory device's members and the founder's grants

[node/memory/layers.md](../node/memory/layers.md#the-memory-device-as-a-source) keys a memory device by its generations and shape so
that every restore of the same generations shares one device. **Reading taken**: the key hashes each presented generation's object
names (a content name's digest text, an assigned name's text) and sizes, the regions as the geometry and the device's shape; a member
joins only a `presented` device, a failed one tells every member (each backing ends, so its keeper ends the VM with `backing_lost`),
leaves the key, and stops on a thread of its own. The process's one-second probe checks every shared device for a failed queue.
A replacement process's reopen joins the device another member already took back by its device ID.

### How a restore's reads find the holders it was told

[artifacts/remote-reads.md](../artifacts/remote-reads.md#holders-a-restore-is-told) seeds the manifest's digest and each chain
document's, while discovery answers holders by the digest of the object read. **Reading taken**: a backing's broker finds holders by its
specification's `source` (the checkpoint's manifest digest, which the seed names) for every object of its chain, and reads them through
the peer client after its local sources and origins; a broker of no backing finds each object by its own digest. The files a restore
lays out are read the same way, by the manifest's digest. A template's files are read from the origin alone.

### Served memory beside a published disk the node does not serve

The table of [node/disks/roots.md](../node/disks/roots.md#laying-out-a-published-disk) decides a published disk by the realizations a
start allows, which the authorized descriptor does not name yet. **Reading taken**: a node whose remote process serves devices (its
`Hello` names a device recovery and it serves) serves every published disk chain and every memory chain of a closure it does not hold
(`served.json` in the closure, holes for the files the chains stand for); a node that serves none lays disks out as before and refuses a
chained memory as unsupported. The keepers run in the control process with the judgment of the remote crate; they read the kernel's count
of requests in flight of each device a backing reads through, beside the count of answered requests that its
`List` answer names ([node/remote-process.md](../node/remote-process.md#the-keepers)).

### The selected result outside a handoff

[artifacts/encode.md](../artifacts/encode.md#the-selected-result) owes a pending encode only for a Diff capture, which no plan makes
while the pager is off except a handoff's held capture. **Reading taken**: the node keeps the `memory_encodes` rows, settles them from
the row by the selected-result protocol under one singleflight per artifact (kill points E1 to E4), installs the artifact projection in
the checkpoint's record (`memory_chain`) and the sandbox projection in the paused row's snapshot, and a kill of the paused sandbox ends
its row. A held capture after rounds writes the row; its encoder is the publisher that encoded the rounds, for every caller and for the node's own worker.

### A node's peer endpoint and the cell's range members

[control-plane/facts.md](../control-plane/facts.md#peer-discovery) builds members from each node's provider inventory in its facts.
**Reading taken**: a node states its peer endpoint (ID and the address its provider is bound at, the advertised data-plane host where
it is bound to every address) in its registration, as the remote process records it in `remote.peer-endpoint.json`; the API servers
answer `ranges:discover` with members drawn from the admitted incarnations that stated one (128 a page, valid 120 s); a managed node
keeps them in `remote.range-members.json`. A handoff's holder is named by the endpoint its incarnation
registered, and the target's hold imports the closure from it into the publication store, falling back to the origin where no holder
states one or every import fails. **Meanwhile**: an endpoint bound after the node registered is stated at its next registration.

## Found while building template publication from a sandbox

### The digest of `:template`

[contracts/api/sandboxes.md](../contracts/api/sandboxes.md#template-publication) gives `POST /v1/sandboxes/{id}:template` an idempotency key,
while the operation names of [contracts/identity.md](../contracts/identity.md#canonical-request-digest) list no route for it.
**Reading taken**: its operation name is `sandboxes.template`, beside the other sandbox verbs, and its operation derives from the tenant,
the sandbox and the key as every keyed sandbox mutation does.

### What a publication order and its outcome carry

[artifacts/template-images.md](../artifacts/template-images.md#layers-from-a-sandbox) has the node keep the version's layers it does not
change and name the source's objects, but the node keeps no manifest or copy of a registered template once it pulled it, and the
`template_published` disposition named neither the uploads' copies nor the root's durable location. **Resolved in `specs/`**:
`NodeTemplatePublishRequest.source` is the source version's `RegisteredTemplateRef` (the node reads its documents through its resolver,
refuses a sandbox that did not boot it and an origin that is not its), and `NodeTemplatePublished` carries `copies` (`new` for what the
publication stored, the source's copy for what it keeps), `durable_location`, `virtual_size` and `startup`, the sealed descriptor of the
version's startup checkpoint. The worker seals, publishes and readies that checkpoint, then registers the version with it in one
registration (`startup` of `StoreTemplateRegistration`), with the source's tools release and no mount slot (the request names none).

### Which version a sandbox booted

The store reads a template by owner and name, while a sandbox's record names its version by artifact. **Reading taken**: the API server
looks for the artifact among the versions the caller may read of the name the publication registers, then among the names of the
artifact's owner (at most 1,024); a sandbox of a node's own template booted no registered version and is refused
`unsupported_combination`.

The node's own check is by content, since a template name on a node is an alias of one identity: a sandbox booted the version
whose artifact its row names, or whose root manifest digest is the root of the template identity the row froze at its create. A
standalone node whose file names a template by an uploaded manifest therefore publishes from its sandboxes through the node's
route, the source record naming that manifest and the tools image the version pins; a sandbox restored from a checkpoint froze no
identity and publishes only the version its row names.

### The writable disk of a published version

Step 6 builds the writable disk "from the child's second stream". **Reading taken**: `mkfs.ext4 -d` reads the tar stream itself
(e2fsprogs 1.47.1 and later), each entry's owner taken from its header, with the image builder's recipe (UUID and hash seed of the
version's identity, times of the guest's `/`); a host whose `mkfs.ext4` reads no tar stream (macOS) refuses the publication there.

### The frozen cut's row, its kill points and a start that finds one

[node/disks/chains.md](../node/disks/chains.md#frozen-cuts) has the cut row record the obligation to resume and thaw the guest and
"maintenance or the next start" mend it, without the row's home or the kill points of the steps.
**Reading taken**: the row is a `rootfs_cuts` row of kind `template_publish` in phase `guest_pending` (the backend and generation of the
run); a start mends every such row after its inventory and before it asks its guests (a guest whose vCPUs are paused answers no settling
ask): the vCPUs resume, the guest thaws, the row goes. The node's kill points are `TP1` (row written), `TP2` (frozen and paused), `TP3`
(cut), `TP4` (row discharged, chain pinned) and `TP5` (uploaded). **Meanwhile**: maintenance does not mend a row between starts.

### A publication that its node's restart cut short

[node/disks/chains.md](../node/disks/chains.md#recovery) says what a start sweeps, and no page says what becomes of a publication whose control
process ends. **Reading taken**: the cell asks again under the same operation, since the node knows no disposition of it, and the node goes
on behind the last whole step. `publications/<operation>/` of the data directory holds the streams, the images and a record: the cut (until
its streams are whole), the streams, the copy of each object (on record before its upload) and the version's images. The pin of the cut
names the directory as its owner, and the start's sweep leaves a pin whose owner stands. The images are built again from the streams, since
the same streams give the same objects. A startup checkpoint that was sealed is taken as it is; a build sandbox that the restart ended is
booted again. The record is of one incarnation of the node, because a start of the host ends every sandbox and trusts no cut. The directory
goes once the outcome is journaled; the lifecycle sweep removes one that nobody asked for in 2 hours. A stop inside the cut itself has no
whole cut to go on from: the next start thaws the guest, and the publication cuts it once more. So the row of a publication's cut, the
files that it seals and the guest's freeze go by an identity of that cut alone, and not by the publication's operation.

## Found while building the encode of a layered checkpoint's memory

### A checkpoint records no chain of the base its layers lie over

[artifacts/encode.md](../artifacts/encode.md#what-is-encoded-and-when) encodes a layered checkpoint's memory as one
generation over the chain of its lineage. A checkpoint keeps the base its oldest layer stands on (`memory.base`), and its row
names no chain of it. **Reading taken**: the node asks what the base file is the image of when it builds the publication's encode
order. The base is a link, so its device and inode are those of the file it came from: the image of a checkpoint that this node
published or that came with a chain, or an image it decoded. Where none is found the base is encoded as a seed, whose objects have the names
that any other encode of the file gives them. The record of a pair in the row would answer the same question after the checkpoint that
owns the image was released; a seed answers it then, at the cost of one read of the image.

The order carries the chain as sealed, standing for `memory.base`, and the artifact row it carries names the chain. **A checkpoint whose
layers no plan takes is refused**: its base alone is a valid image of an older memory, and a restore of it would look whole.

### Smaller readings of the lineage encode

- The backend states a layered checkpoint's regions through a driver call, `memory_layers_layout`. Both VMMs answer it from
  their manifests, as they answer `memory_image` for a full image.
- The encode runs in the publication's ensure, once per artifact. A second ensure waits for it and finds the job the
  first one wrote. A failure that can clear (a disk or a store) refuses the ensure as `artifact_unavailable`, so the
  caller tries again.

### The round relay and the target's fetch

- The API server relays a round only for the migration's source incarnation (its operation's `source_node`), for the
  sandbox the operation names, while the operation is not terminal; the target's call is bounded by the nearest of the
  round's `deadline_at`, the migration's deadline and 20 s. A target that refuses or does not answer fails the call, which
  the source reads as a failed round (see above).
- The target refuses a memory chain whose `subject` is not the path's checkpoint, and a chain document whose bytes are not
  its digest; it tries the round's holders that state a peer endpoint in turn, the source being the one the cell names.
  The memory chain's objects (state, bitmaps, data) go in one fetch and the disk chain's layers in another; objects the
  hydration store holds already are not fetched again, which is how a later round fetches only its new generation.
  `rootfs_base` is not read: every content-named layer is asked and the store skips those it holds. Only content-named
  objects are fetched; an assigned (writer-named) object is no peer's to serve by digest. At most 2 rounds are fetched at
  once per node process, each on a blocking thread; one that finds no turn before its deadline is refused
  `capacity_unavailable`.
- **The round's part. Reading taken**: after a round's fetch answers, the target places the round on a thread of its own
  into a layer in the part store's staging over the flat memory image it holds of the chain's oldest generations (the
  catalog's offer for the round's chain): the first round placed makes the layer and places every generation above the
  image, each later round the generations it adds, through the remote process's flatten `into` a layer `steps`, each step
  leaving the layer unsealed with its map written whole ([contracts/node-channels.md](../contracts/node-channels.md)).
  The target's restore of the handoff's checkpoint, before it plans its memory, waits at most 1 s for a placement still
  running, places the stop's generation, seals the layer and installs it as the filled part of the checkpoint's chain;
  the plan then maps the image with the part over it, as it maps any image of a prefix with its part. The hold is not the
  place: the restore is where the stop's chain is final. A placement that fails, finds no room in the maintenance ledger,
  or whose image the node no longer offers removes the layer (a later round starts one again), and the restore takes the
  checkpoint's memory; a layer no round or restore touched for 10 minutes is swept at the flat build's pass, and staging
  is cleared at the first pass after a start. A target with no image under the chain (a booted guest's seed chain, whose
  empty base no catalog offers, or a template not decoded) stages nothing: the restore never waits for a whole placement.
  Not built: the run cap's merges (copying base pages to join runs at most 4 pages apart; each step places the pages
  exactly as the flat build's part does), and a target that holds the template at `full` asking for its decode first.

## Found while running the remaining acceptance vectors on the simulated backend

### What an ended job releases

[artifacts/publication.md](../artifacts/publication.md) has a `terminal` failure release what the job uploaded. **Reading taken**: once a
job ends `failed`, the node asks the remote process to abort the uploads that its sends left open. The remote process never releases a
job's laid-out closure, its encoded record or its send plan, whether the job ended published, failed or cancelled. It has a release, but
no request reaches it. **Meanwhile**: they stay in the node's publication store; nothing found here removes them. A wire request to release them is the
missing piece.
