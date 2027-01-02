# Roots, filesystems and disk space

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | Root shapes and the drives a guest gets, overlay images and their transports, scratch disks, the image pool and decoded disks, laid-out disks, served bases, filesystem probes, data directories on several disks and how a node places on them, accounting by filesystem, the disk guard, and the pause reservation |
| Owner area | storage |
| Depends on | [node/disks/README.md](README.md), [node/disks/chains.md](chains.md), [node/ublk-devices.md](../ublk-devices.md), [node/admission-and-capacity.md](../admission-and-capacity.md) |

## Root shapes

| Shape | Guest disks | What the guest mounts | Profiles |
|---|---|---|---|
| Overlay root | One writable ext4 disk and 1 to 4 read-only EROFS layers, under an image of metadata when there are 2 or more | An overlay of the writable disk over the mounted EROFS; paths the manifest declares `direct` bind-mount from the writable disk | Linux, Android |
| Whole disk | One opaque GPT disk | Its firmware boots the guest's own system; the host never mounts it | Windows, macOS |

A Linux guest starts only on an overlay root, on every backend. A template registration that names
a whole-disk root for a Linux profile is refused.

## The drives a guest gets

One module fixes the order, and every renderer of a device name asks it:

1. The tools drive: read-only, drive 0 (`/dev/vda`), the boot device of a Linux guest
([guest/boot-contract.md](../../guest/boot-contract.md#tools-drive)).

2. The template's disk: the writable disk of an overlay root, or a whole disk. It is a local delta
over an immutable base.

3. The overlay root's images, as read-only drives, where their transport is `block`: the image the
guest mounts, then each layer it names, base first.

4. The scratch disks, in specification order: the only extra data disks a VM gets.

Overlay images with transport `pmem` are not drives: the VMM attaches each as a read-only
virtio-pmem device (the mounted image with id `lower`, the image at position `i` from 1 with id
`layer_<i>`), and the guest mounts them for direct access (DAX), so every guest over an image shares
the host pages of its file data. Every image of one root has one transport. `remote_block.lower_dax`
(`auto`) attaches pmem where the node holds every image decoded and its VMM attaches pmem; `on`
refuses a node whose VMM attaches none. A startup build is the exception: where a guest of the node maps its images
directly, the build boots them as pmem devices or fails, and never as drives: it maps the decoded files, else the devices
that serve the images where the VMM maps a served device as a pmem device, else it fills and decodes them first
([control-plane/templates.md](../../control-plane/templates.md#startup-checkpoints)).

Every drive tells the guest a block size of 4096 bytes. Every writable drive offers discard
(`vmm.firecracker.discard_writable_drives`, `on`). The sandbox's disk ceiling applies to each
writable drive by itself; the tools drive, the lowers and read-only data disks have none. A restore
sets each ceiling again before its guest runs.

## Scratch disks

A scratch disk is a template's extra writable ext4 disk. The node keeps one formatted base image of
each scratch disk shape in `scratch-bases/` of the first data directory; every VMM reads the bases in
place, and each guest's scratch disk is a local delta over its base. A checkpoint that keeps scratch refuses a move to another node: scratch is not part
of a checkpoint's portable state.

## The image pool and decoded disks

| Store | Holds | Named by |
|---|---|---|
| Image pool (`<artifact_root>/tools`) | The tools drives and other content-addressed flat images | SHA-256 of the bytes, checked at import |
| Decoded store (`decoded/` of each data directory) | Flat files decoded from disk chains the node holds whole, for one host incarnation. An image is decoded by at most 8 threads: its caller's, and helpers from a quarter of the host's CPUs that all decodes share with the copies that lay a disk out or import one. Every image of a template is decoded in the template's home ([Data directories](#data-directories)). The node holds one decode of an assembly, in one shard: a decode that finds another shard published the assembly first takes that file and removes its own | The chain's assembly digest ([artifacts/formats.md](../../artifacts/formats.md#assembly-digest)) |
| Assembled images (`materialized/bases/` of each data directory) | Images assembled from the durable origin, for one host boot | Their digest |

At start the node removes, on a thread of its own, the decoded disks that an artifact root still holds
from an earlier layout.

An import copies the source's data extents into a private staging file, hashes it once, and
publishes it read-only under its digest. A tools drive fetched from an origin is hashed against the
digest its publication root names before import, because it is PID 1 of every guest booted from it.
Other payloads a restore fetches are not hashed; their blocks carry CRC32C.

A **realization** decodes a chain the node holds whole into a flat file: the pass selects an image
whose every object is complete on the node, opens the chain through a broker that reads only
complete local objects, decodes the mapped runs into a staging file (at most 120 s per chunk),
publishes it read-only under its assembly digest (no read-back, no sync), and records it. A finished
fill or a pull of a held template wakes the pass. A later boot of that image lays a delta over the
file and starts no backing, but for what `remote_block.serve_held_images` says
([below](#a-boot-over-served-devices)).

### A boot over served devices

The first boot of a registered template that the node does not hold waits for its tools files alone. The node holds the template at
its head ([../remote-process.md](../remote-process.md#pushed-templates)) and opens one root backing for the run: the device of the
disk's chain, on which the guest's writer stands, and beside it the device of each image that the node does not hold decoded. A disk
of holes has no chain, and its writer stands on holes. The hydration loop pulls the template behind the boot, and later boots stand on the decoded files.

- The run's directory records what it stands on, as a restore's does: the copies stay claimed, a capture references the layers, and a
  checkpoint of the run is served or laid out like any other.
- The boot waits for the whole pull where it needs the files: it builds warm stock, a disk of it keeps versions, or the template's
  disk is a flat image; and where a restore would wait too (no devices served now, or a layer of no known copy).
- A start whose allowed root realizations exclude `served` is refused, as before: the node does not hold the template.

**A template that the node holds** boots this way too where `remote_block.serve_held_images` is set. Only its disk's chain is served:
the images that the node holds decoded are attached as files. The remote process reads the objects where they lie, which for a
template of the node file is the directory of its manifest (`manifest_path`).

- The boot uses the template's files where the start allows no served root, a disk of it keeps versions, warm stock is built, or no
  device opens (the remote process is down, or the host has no room for its devices). So does a startup build.
- On a node with a durable origin, a template of the node file boots from its files: a disk over the device goes to the origin with
  the template's layers by name alone, and the origin has none of these.

**No copy shares extents.** Every file copy of the node (an import, a publication, an export, a
handoff's image) copies data extents through `splice` or a buffer; it never clones and never calls
`copy_file_range`, which a filesystem with reflinks answers by sharing extents under the source's
inode locks. No start copies a file.

### Laid-out disks

A disk is **laid out** when its checkpoint directory holds its chain and its base on this node. The
node judges a captured chain from the files' own record (the chain the headers name and the base they end
on), never from a mark of this process. No file of a closure that an earlier boot of the host wrote is ever judged: the
published store is claimed for each boot and discarded whole by the first start of another ([the claim](#data-directories)).

A **published** disk is laid out here where the name of its image (`drive-<i>.img`) stands for the image and not for the file of
holes that holds its place while the disk is served: a file with blocks, or a link of the image or of the shard's shared image of
holes. The closure's hold must also yield the chain that ends on it. A held disk whose hold is gone (a delta root removed from the configuration, its
filesystem made again) is laid out again, and a restore refuses it rather than start the guest on the image alone, which would
show it its base without the layers above.

**The disk guard may take a layout back while a start reads it.** The guard writes the served record first, so that it names the
disk again, then lets the delta go, and puts the file of holes under the image's name last. A start that finds no delta reads the
record once more: where the record names the disk by now, the start is refused as `artifact_unavailable` and opens the device
when it is tried again. It never takes the file of holes for a disk with no layers.

A layout of a published disk (by a restore, or by the settle of a served disk once its layers are held) takes the steps
image, imported delta, hold, index, name. A hold that has the delta but no index naming it, or a disk file that is still the
file of holes standing for a served disk, is no layout: a finished one names an image that has blocks, or the shard's shared
image of holes. Whether this node has a base image for the disk now says nothing of the delta that an earlier attempt left. The
next attempt removes the delta and index an earlier one left in the hold, links its own, writes the index, and names the
image last by one rename over what stood there, so the closure never lacks the name.

### Laying out a published disk

A restore of a checkpoint whose disk is a published chain decides the disk from the publication root, from the start's
allowed set of realizations (`assembled`, `served`) and from whether the closure's directory holds the disk laid out in this
host boot. A restore lays a disk out only where it cannot be served:

| The root names | The node serves disks | Allowed | Result |
|---|---|---|---|
| No disk chain | any | any | The disk is a file of the closure |
| A chain whose disk is laid out in this boot | any | `assembled` | Assembled: the restore opens the laid-out image and its delta and writes nothing |
| A chain that extends the delta a running handoff's rounds staged here, every layer held | any | `assembled` | Assembled with the staged delta: the restore imports only the stop's layers ([Handoff assembly](#handoff-assembly)) |
| A device's chain (no disk file) | yes | `served` | Served device: a backing serves the chain, held whole or not |
| A disk file stored as a chain | yes | `served` | Served file: a backing serves the chain; the closure holds a hole |
| A device's chain or a disk file stored as a chain | no, or `served` not allowed | `assembled` | Assembled: the node lays the chain out as below, from the layers it holds or the origin's |
| Anything else |  |  | Refused, with a subject placement can remember |

**A laid-out disk is the image the chain's lowest layers are and one sealed delta of the layers above them.** No file of
the disk's size is cloned or written, and every disk over one image shares the image's page cache.

1. **The image.** The node takes, in this order: the image of that digest in a decoded store; an image it assembled this
boot (`materialized/bases/`); an image it assembles now from the base layers and keeps; or an image of holes where the
chain has no base of the disk's size.

    To find an image it holds, the document is enough. A chain over a registered template begins with exactly the template's
    layers, so the assembly digest of its lowest *n* layers is the name of the template's decoded image. The node tries each *n*
    from the whole chain down and takes the first whose image it holds at the disk's size. It then reads none of those layers,
    from the origin or from its stores, and a settle does not wait for them. Every checkpoint of the template laid out here
    shares the one image and its page cache, and a capture of a guest over it knows the template again (test
    `a_disk_over_a_template_that_the_node_holds_stands_on_the_template_s_image`).

    Where it holds none, the document does not say which of its layers other chains share; the root does
    (`rootfs_base`, [artifacts/formats.md](../../artifacts/formats.md#publication-root)). The node decodes those once into its
    decoded store, one caller at a time, and lays out only the layers above them, so twenty checkpoints of a template of 6 GiB
    cost 6 GiB and what their guests wrote, not 120 GiB. It is a word about the chain and is checked against it: layers that the chain does not
    begin with are laid out like the others. The node also keeps them as a told chain with the copies that the root binds, so
    a guest's next publication from here references them and names them again (tests
    `the_template_a_root_names_is_decoded_once_for_every_checkpoint_over_it`,
    `a_served_disk_whose_root_names_its_template_is_settled_over_the_templates_image`). The publishing node names the fewest
    of the layers that are a chain it was told an origin's copies of.

2. **The delta.** The node writes the layers above the image into one new delta, staged as
`merging/.import.<pid>.<n>.cow` of the delta root, with the image (`drive-<i>.base`, raw) as its parent and default
options. A write of whole 4 KiB blocks goes straight to the payload. A run that covers part of a block fills the rest
of the block from what lies below the part, in this order: what the delta already holds of that block, a zero it owns,
the image (which reads zero past its end). A run past the disk's end is no byte of the disk. The importer keeps two
disjoint sets of block ranges, written and zero; the last write or zero of a block wins.

3. **The seal.** The node seals the delta from those two sets, never from its allocation: allocation may include payload
no layer wrote, so it is never an ownership record. The seal requires an empty map and disjoint, block-aligned runs.

4. **The hold.** It indexes the delta, sets mode 0440, links the delta and its index into a hold named for the closure's
directory, which owns the hold ([chains.md](chains.md#holds)), and removes the staged files. A hold names complete
deltas only.

5. **The name.** Last, the closure's `drive-<i>.img` becomes a link of the image.

A restore and a boot from the laid-out disk lay out the chain with the guest's writer over it, as they lay out a chain a
capture sealed. A template publication over a device base imports the device chain above the version the same way.

**The settling loop.** A served restore of a closure whose origin the node reads with its own credentials is noted. Once
the node holds every layer of that disk, a background pass lays it out with `assembled` alone allowed, under the disk
output's own lock and the maintenance ledger, and the next restore opens it. A pushed startup snapshot's disk is laid out the
same way, first where its distribution asks for a flat disk. Disk pressure evicts closures laid out at a distribution's
request after everything else, and the loop lays them out again once there is room. A closure stays noted while the node
holds it, laid out or not; one that left is forgotten by a look every 10 minutes.

### Handoff assembly

A running handoff's target assembles the guest's disk from the rounds' layers while the guest still runs on the source
([lifecycle/migration.md](../../lifecycle/migration.md)):

1. At the first round that names an image the target holds whole, at the disk's size, it begins one delta over that image,
as in step 2 above, staged in the `merging/` of a delta root. It copies no byte of the image.

2. Inside each round's fetch, it imports into the delta the layers above the image that the delta does not hold yet. The
round's call says which drive the disk is (`rootfs_drive`), since the delta names its base by it.

3. The restore after the stop takes the delta only where the stop's chain extends it and the node holds every layer above the
rounds', imports only those, and holds it as the closure's delta over the image. The closure's file links the image. It
does so also where the node could serve the disk, wherever the start allows `assembled`: the guest then reads no device, and
no settle lays its disk out again.

The staged delta is a hint. A round whose chain does not extend it begins another in its place; an import that fails, lacks
a layer or finds no room in the maintenance ledger, and a stop's chain that is not the rounds', each drop it, which removes
what it staged. A delta a round is still writing counts as none: the restore then serves
the disk where it can, rather than lay the chain out inside the stop. A closure takes the staged delta only while its hold
can live in the staged delta's root and that root has room. A delta that no restore takes goes 10 minutes after the last
round, as the rounds' memory does; one a previous control process left goes with its root's `merging/` at the next start.
`agentrun_handoff_disks_total` counts the deltas a restore took and those that were dropped.

### Lower images

A checkpoint restores on a node that does not hold a lower decoded: the node maps the served
read-only device of that image, which every guest of the image on the node shares
([contracts/node-channels.md](../../contracts/node-channels.md#records-carried-as-json)), in the transport the
checkpoint recorded, and asks for the decode in the background. A pmem lower maps the device as the
pmem backing only where the VMM maps a served device as pmem (proved at its start); elsewhere a
pmem checkpoint is refused, retryable, until the decode lands. A drive lower maps the device as the
drive. A restore of a published checkpoint over a template the node does not hold fetches only the
tools image it pins before the restore, where the node serves roots, the start allows `served` and
its VMM maps the node's transport over a served device; the hydration loop pulls the template later,
behind what starts and guests read ([node/remote-process.md](../remote-process.md)), and later
starts map its decoded files. Otherwise the pull lands first, within the start's budget.
The VMM sizes a pmem backing by seeking to its end, so a block device serves as well as a file
([vmm/firecracker.md](../../vmm/firecracker.md#pmem-size)). A lower read that fails, or passes
`remote_read.guest_read_deadline_secs`, ends the VM; a pause waits up to that deadline. A node that
holds neither the decode nor the objects reads them through the device.

Where a run opens such a device is the run's alone: the VM's description keeps each image by its content and its name in
the decoded store, and beside it the alias in the run's directory. A checkpoint of the run is read without the aliases, so
a resume, a fork or a move of a guest that was first restored over served images finds each image like any other: its file
where the node has decoded it by then, else a device of the new run's own.

A startup build whose guest maps its images directly boots them as pmem devices or fails: over the
serving devices where its VMM maps a served device as pmem, otherwise over the images it fills and
decodes first ([control-plane/templates.md](../../control-plane/templates.md)). No build serves a lower as
a drive. The node sizes a block device with `BLKGETSIZE64`, never by a seek to its end: a seek takes the
device's inode lock exclusively, which every open of the device shares. Evidence (sandbox-lab):
historical measurement M-284: sizing by the ioctl took the open of a restore's memory layers from a p99
of 61-157 ms to 0.2-0.5 ms in a burst of 1,000 restores of one checkpoint.

## Served bases

Where the node does not hold a chain whole, the base is a **served** read-only device of the remote
process ([node/ublk-devices.md](../ublk-devices.md)):

1. The control process freezes the chain manifest, grants each layer by name, and sends the remote
process a root backing specification: the source, the undecoded overlay images, the decoded image of the chain's
lowest layers where the node holds one, and the document of the images' recorded first reads where the checkpoint has one.

2. The remote process joins the shared immutable device of that chain and source, which opens and
checks the chain before it presents the device. The device is keyed by the source, the chain's
canonical text, the read admission and the device shape: a start of another source over the same
chain founds a device of its own, reads under its own grants and records its own first reads for
its next playback. Two sources of one chain therefore hold two devices and two page caches; one
source's restores of every checkpoint over the chain still share one. A started device of the same
shape is reused only after its previous members are gone.

3. The owner record names the device and its descriptor ([format.md](format.md#device-descriptor)).

4. The VMM checks the binding and places a local writer above it. The run's root backing holds that
device incarnation while the VM lives, and longer while a publication of a cut above it encodes: a
sandbox killed meanwhile closes its memory backing at once and its root backing with the
publication's pin. A capture into a hold keeps the device record, which retains no device.

**A device reads a template that the node holds from the template's file.** The image is found as a
[laid-out disk](#laying-out-a-published-disk) finds it: by the assembly digest of the chain's lowest *n* layers, the most
layers first, at the disk's size. The device then opens the layers above it alone. Where one of them owns a block, or a
zero, it is read from there; everything else is read from the file, and nothing of the lowest layers is fetched, indexed
or decoded (test `a_disk_over_a_held_image_reads_nothing_of_the_layers_below_it`). The bytes are the same either way, so
the image is no part of the device's key, and an open that knows of no image joins a device that reads one. A
replacement of the remote process opens the file again. A file that is gone by then, or is of another size, costs only
the saving: the whole chain is opened under the same grants, and `agentrun_remote_held_bases_total{outcome}` counts it.
The disk guard keeps the image while a run or a checkpoint of the node stands on such a disk.

A guest read consults the local deltas first. An inherited read goes to the device's queue. The
device reads, in order, the hydration store, the sparse cache, the publication store, configured
origins, then the durable origin ([artifacts/remote-reads.md](../../artifacts/remote-reads.md#origins)).
Decoded blocks go into one cache that every chain of the process shares
(`remote.decoded_cache_mib`, 128 MiB): S3-FIFO in at most 64 shards on cache lines of their own (a small queue of a
tenth, ghost keys, up to three more passes in the main queue), so one scan cannot flush it; it is aged every 60 s,
and a block no chain read for two ages leaves it. At 128 MiB a second sandbox's same reads hit 94 % at 16 us (p50)
against 19 % at 16 MiB and 1 % with none, at half the CPU (M-97). A
request's pieces are served at once, at most 4, and a run of contiguous misses is one ranged read of
their joined extent. A block that fails its CRC32C is read again alone. A guest's read waits at most
`remote_read.guest_read_deadline_secs` (30). The device records each block it serves in order; the
next cut stores that order as the chain's prefetch hint, and the start that founds the next device of
the chain plays the hint back behind its guest, in the startup class (`remote_block.playback`, on;
[artifacts/remote-reads.md](../../artifacts/remote-reads.md#the-record-of-first-reads)).

## Filesystems

Production runs on **ext4**. XFS works, and no node needs reflink. Each data directory is a filesystem
of any type that holds hard links: a VMM opens what it restores through a hard link in its own shard.
**The artifact root must be on the first data directory's filesystem**: a restore of a snapshot this node
published links its files, and such a VM goes to the first shard. The node refuses to start otherwise.
Production names an ext4 filesystem made on its own disk for each data directory.

Before a driver serves a delta root, it probes the root's filesystem, on every data directory, and refuses it unless:

1. the filesystem's fragment size (`f_frsize`) divides the 4096-byte copy-on-write block;

2. `statx` reports a direct I/O alignment (`STATX_DIOALIGN`) of at most 4096, and direct I/O works at it;

3. `SEEK_DATA` and `SEEK_HOLE` find a written block of zeros, and only it;

4. a punch (`FALLOC_FL_PUNCH_HOLE`) gives a block back;

5. hard links work.

With allocate-ahead it also probes the rebuild: it allocates a chunk ahead, **reads it into the page
cache** (after which `SEEK_DATA` reports it as data), and checks that the rebuild, through
`FS_IOC_FIEMAP` with `FIEMAP_FLAG_SYNC`, still finds it unowned ([format.md](format.md#ownership-map)).
A failed probe refuses the node's start as a host prerequisite: a filesystem without `FS_IOC_FIEMAP` cannot start a node
whose `local_cow.allocate_ahead_kib` is above 0, and allocate-ahead never turns itself off.

## Data directories

A node names a **system directory** (`node.system_dir`) and **one data directory on each disk** it uses
(`node.data_dirs`; by default the system directory alone). Each data directory is a **shard**: it holds its
delta root and every store whose files a VM links. **Multi-disk means one shard per disk; the node never
stripes, never copies a template to another shard and never moves anything between shards.**

| Directory | Holds |
|---|---|
| The system directory | The node store ([node/store.md](../store.md#databases)), the owner and range identity keys, each VMM's control directory `vms/<id>/` (its sockets, logs and owner manifest), the egress worker groups, the jail stock record, the records the control and remote processes share, and the empty memory bases. Any filesystem; its disk fails as the whole node |
| Each data directory | `deltas/` (the delta root: `vms/`, `holds/`, `pins/`, `merging/`, `device-bases/`); `hydrated/` (where no hydration directory is named); `decoded/`; `materialized/` (closures laid out from the origin) and `materialized/bases/` (images assembled from it); `snapshots/` (startup snapshots and checkpoints); `flat-memory/`; `memory-parts/`; `retained-bases/` |
| The first data directory only | `scratch-bases/` |
| The artifact root | Tools drives, the realization index, toolkits, `published/`, custody, chain documents. On the first data directory's filesystem |

An object or a decoded image that the node looks for is looked for in every store that may hold it: the
publication stores, each hydration directory, and each shard's `decoded/`. A pulled template is decoded in its
[home](#template-home), and a closure fetched for a restore is laid out [beside its template](#a-fetched-closures-shard).
The image that such a lay-out stands on is looked for in the closure's own shard only, since a link crosses no
filesystem. The warm-up of a node that does not run yet, and the images that a publication builds here, go to the first
data directory.

The system directory may equal one data directory. The node checks at start, in order, and refuses to
start on the first failure:

1. The system directory and every data directory are absolute; at least one data directory remains.

2. No data directory is inside another; the system directory equals a data directory or is inside none and holds none.

3. On a managed node, the artifact root is under no node directory.

4. Every per-VM socket path under the system directory fits `sun_path` (108 bytes).

5. One data directory on each filesystem, and one hydration directory on each filesystem.

6. A volume that holds guests holds a data directory, and a data directory's volume is `sellable` or `mixed`.

7. With a real VMM backend, the artifact root is on the first data directory's filesystem.

8. `capacity.disk.usage_refresh_secs` is 1 to 3,600.

At start the node creates every node directory, claims every store for this boot of the host before the
drivers start, and grants each VMM's ruleset read of
the tools store, the scratch bases, and each shard's `decoded/` and `materialized/bases/`.

**The claim of a store for one boot of the host.** The node syncs no file, and nothing in a file tells the bytes
that reached the disk before a reset of the host from those that did not: a decoded image can have its whole
length and pages of zeros, and it would then be the base of every guest of its template. A claimed directory
holds a file `.boot` with the kernel's boot ID. A start that finds the present boot's ID there leaves the
directory as it is, however often it runs. A start that finds another ID, an empty file or none moves the whole
directory aside with one rename to `<name>-discarded-<n>`, and puts a fresh directory of the same mode with the
present ID in its place. A store that a symbolic link leads to is claimed where it is, and the link stays. One
that is the root of a mounted filesystem cannot be renamed: its entries are moved into `.discarded-<n>/` within
it, and it names the boot last. The control process removes what was moved aside on a thread of its own, also
what an earlier start was stopped in the middle of.

| Store | At the first start of another boot | Comes back from |
|---|---|---|
| `decoded/`, `materialized/`, `scratch-bases/` | Emptied | The layers of each image; a new base |
| `hydrated/`, `published/`, `peer-imports/` | Emptied, by whichever of the control and the remote process comes first: a claim waits for its turn on the directory the store stands in | The origin or a peer |
| `flat-memory/`, `memory-parts/` | Emptied | The memory chain's objects |
| `snapshots/`, `retained-bases/`, `scratch-deltas/`, `exports/`, `archive-attempts/` | Emptied. One that names no boot is kept and named, unless the node store saw a reset: sandboxes that run stand on it, and a lost name must not cost them their files | A stored publication, else nothing |
| `memory-backings/`, `root-backings/`, `device-stock/` | Emptied, under the same rule | Nothing: every block device went with the old boot |
| `deltas/` | Its version stores are emptied ([versions.md](versions.md)); the start removes the directories of VMs and the holds that nothing names | Nothing |
| `tools/` | Each file named by its digest is read once, before any VMM starts, and goes where it is another | The push that named it |
| `toolkits/` | Each image is read in the background, or before its first use | Its pin or its push |
| `templates/`, `template-heads/`, chain documents | A record that does not decode is removed and not held; a template whose image is gone is not held | The next registration or pull |
| `sparse-chunks/` | Kept: each chunk is checked against its checksum when it is read | The origin |

The kernel's boot ID is what counts, not the node's instance: a node pod that is replaced has another instance
on the same boot, and its files are whole. An orderly reboot of the host discards the stores too, though no file
of it is torn.
In a decoded store or the scratch bases that stay, the start removes what a stop left half made, each under a temporary name,
before anything is made there.

**How an image is decoded.** A pull, a registration and a set held ahead of the starts can want one image at the same time:
two versions of a template share their lower layers. One of them makes it, and the others wait for it, each until its own
deadline, and then find it; where the first fails, the next one tries. The image is written under a temporary name that no
other attempt has, of this process or of one before it, and gets its name by a hard link once it is whole. A link never
replaces a file that stands, since a VM may have it open. Zeros that a layer stores as data are not written: the image keeps
a hole there. Each decode is counted (`agentrun_node_images_decoded_total`).

### Where each thing goes

| What | Goes to | At a bound |
|---|---|---|
| A template's images (layers, metadata image, disk) | Its **home** ([Template home](#template-home)); a layer several templates share is decoded in the home of the first that needs it and read in place by the others | A home past `refuse_above` is not chosen while another shard has room |
| A startup build, a boot, a restore, a pause | The shard of the VM's ties: its holds, and **every file the launch hard-links into the VM's delta directory**: the root file it stands on (device base, decoded disk, snapshot image, closure image), a Firecracker restore's snapshot state file and a layered memory's base file; a Cloud Hypervisor restore also ties to its snapshot's hold. A hold is matched to its root through `holds/<name>`, a file by path or canonical path; a device path and a paged memory tie nothing. Without the state file, a restore whose disk and memory are devices was tied to nothing and placed by its backend ID, and on a node of two data directories its state file's link could fail across devices | Ties in two shards: refused (`split_roots`, a conflict). On a node of several shards, a tied shard past `refuse_above`: refused (`root_full`, retryable); nothing it lays out moves |
| A VM tied to nothing | The shard that a hash of its backend ID ranks first among those with room (FNV-1a over the directory's path, a separator and the key); the first ranked where none has room | — |
| A checkpoint | `snapshots/` of the VM's shard | — |
| A flat memory image | The shard of the snapshot file it realizes; the first shard where none | — |
| A closure laid out from the origin | The shard that holds it already; else its hold's shard; else beside the image its disk stands on while that shard has room; else the shard its name ranks first with room. A background layout goes beside its image while it has room, else to the least used shard | An image of another shard is copied |
| An image assembled from the origin | The shard its name ranks first with room | — |
| A filled memory part | The shard of the snapshot whose start maps it; a handoff's part beside the image it is laid over; else the least used shard | A restore in another shard links a copy |
| A restore's memory base | A decoded memory image of the restore's own shard; else the empty base, or the device | — |
| A hydrated object | `hydrated/` of the shard its digest ranks first with room | — |
| A device base | The delta root its key ranks first with room; for a start that lays out a hold, the hold's root | — |

A pooled VMM gets a `vms/<id>` in every root; the start that takes it keeps the one it uses. Nothing
records a root: the node finds a VM by its `vms/<id>` and a hold by its name in each root. A closure hold is
made once and never copied.

### Template home

A template gets a home shard once, as it arrives:

1. On a node of one shard, the home is that shard.

2. Where the realization index holds a decoded file of the template's disk, the home is that file's shard.
The file's place is the record; nothing else stores the choice.

3. Where the in-memory homing map holds the template, the home is its shard. An entry lasts 30 minutes, or
until the disk is decoded.

4. Otherwise, among the shards with room, the home is the shard with the lowest score: its snapshot bytes
plus, for each template homed there and not yet decoded, the node's mean snapshot size. Ties go to the
shard with fewer such templates. Where no shard has room, the least used shard.

5. The choice enters the homing map.

The home is the same for a template registered from a directory and for one pulled from the origin: its disk and each
image of its overlay are decoded there. An image that another shard holds already is read in place. The files of the
tools pool stay in the first data directory. The template's record names each file where it was decoded, and a boot
runs in the shard of the template's disk.

The snapshot bytes of each shard (allocated bytes of `snapshots/`, and their count) come from the
measurement thread below, so the choice, which holds the homing map's lock, walks no directory
([D-49](../../decisions/register.md#deviations-from-sandbox-lab)). After a restart the map is empty: a
decoded disk answers step 2, and an undecoded template is homed again.

### A fetched closure's shard

Everything of one closure stands in one shard: its directory, the hold of its disks, the image that they lie over, and
the memory image that its restore maps. What the rounds of a handoff bring ahead of the restore, a disk's delta and the
part of a memory image, stands there too. The shard is chosen once, by the first of these that answers:

1. On a node of one shard, that shard.

2. The shard where the closure stands already.

3. The shard it was given before, by a round or by the build of its memory image. The node remembers this for 30
minutes from the last use, in memory only.

4. The shard of the memory image that the node offers for its chain, else of the decoded image under one of its disks.
Where that shard has no room and the one that the next step names has, the image is decoded once more there.

5. The [home](#template-home) of the template that its root names, else of the closure itself.

The memory image of a checkpoint that the cell pushed, and that no restore asked for yet, is built in the shard that its
closure comes in.

### The disk measurement

A thread of the control process measures the filesystems of the data directories and of the system
directory with one `statvfs` each every `capacity.disk.usage_refresh_secs` (5), and sets the node's disk
pressure from it. It is not the sweep's thread: a sweep that pauses many sandboxes takes longer than its
period, and that is when a disk fills. Where the pressure rises it wakes the sweep, since only the sweep frees
anything; the sweep measures once more after its eviction. The same thread sums each shard's snapshot bytes
once a sweep interval on a node of several shards, so a registration walks no directory. The remote process
measures its device-base and hydration directories every period too. A placement
reads the thread's last reading of each data directory, taken once before the first placement, so no start waits
for a filesystem that is slow to answer; a filesystem that could not be measured has no room. A capture and a
pause's reservation, which are about to write much, measure theirs themselves, the reservation under its lock
([The pause reservation](#the-pause-reservation)).

### Copies across disks

A hard link does not cross a filesystem. Where a pin or a capture keeps a base that a store of another disk
holds, the node copies it:

1. Try a hard link. Where the target exists and is on another device than the base, an earlier copy stands.

2. On `EXDEV`, copy to a staged name beside the target, created new with mode 0600: set its length, copy
each data extent found by `SEEK_DATA` and `SEEK_HOLE` through a 1 MiB buffer, set the source's mode, and
rename it onto the target. A failure removes the staged name only. Nothing is synced.

3. An empty memory base crosses a disk as a new inode of holes of the same size
([node/memory/layers.md](../memory/layers.md#the-empty-base)); a memory base that holds data never does.

Each copy is counted (`agentrun_node_base_copies_total`).

Evidence (sandbox-lab): historical measurement M-285: in a cold burst of 1,000 creates over 20 templates homed
on two disks, each disk read about 3,245 MiB (31 % and 36 % busy); with one data directory, one disk read
1,259 MiB and the other 8 MiB.

## Accounting by filesystem

The node sells its guest volume, the sum of its data directories' filesystems, as the ledger's `disk` resource:
a sandbox is charged its writable disk, running or paused, and its scratch disks while it runs or a
checkpoint keeps them ([node/admission-and-capacity.md](../admission-and-capacity.md#what-a-node-sells)).
The volume keeps out of what it sells only what nothing gives back: the host's reserve and the
node's (`capacity.disk.node_reserve_mib`).

The disk guard runs on the lifecycle sweep. It measures every filesystem that holds node data with
one `statvfs` each, every delta root's among them, and acts on each filesystem by its own reading:

| Watermark | Default | At or above it after eviction |
|---|---|---|
| `capacity.disk.evict_above` | 0.85 | The guard evicts refetchable bytes; the node reports elevated pressure |
| `capacity.disk.high_above` | 0.90 | High pressure: best-effort starts are refused; idle warm stock ends; paused relief runs |
| `capacity.disk.refuse_above` | 0.95 | Critical pressure: admissions that add bytes are refused (`disk_full`), and on one root, `root_full` |
| `capacity.disk.evict_to` | 0.75 | The target eviction and relief work toward |

A level is left only once the filesystem is 2 percent of itself below the watermark it was entered
at, so a filesystem at a watermark does not flip refusals on every sweep. The node's disk pressure is
the highest level it holds. The node judges the filesystems of its data directories together, by their
summed size and room, since a new VM goes to any shard with room; it judges the system directory's
filesystem alone where that filesystem holds no data directory
([D-48](../../decisions/register.md#deviations-from-sandbox-lab)). A full shard refuses only what must go to
it, as `root_full`. Eviction and paused relief act on each filesystem by its own reading.

**Data kinds:**

- **Refetchable:** scratch base images, flat memory images, sparse chunks, hydrated objects,
laid-out closures, landed publications, checkpoints an origin holds, decoded images, and registered
templates the control plane no longer pushes.

- **Authoritative:** a paused sandbox's checkpoint, an unpublished fork source, a live disk, and the
published directory of a node without an origin.

The guard evicts refetchable bytes only, in this order: redundant hydrated objects; scratch bases no
mount session holds, no VM or checkpoint names and not handed out in the last 5 minutes; flat memory
images; sparse chunks; other hydrated objects; laid-out closures; landed publications; then decoded
images and templates that nothing wants. Only after all of these does the relief below touch what a
paused sandbox holds.

**Decoded images.** The images that no template names go first, least recently used first; then the
templates, least recently used first, each with the images that no template left names. An image
stays while any of these holds it:

| Holder | How the guard knows |
|---|---|
| A living sandbox | the description of its VM, and the template of its start record |
| A checkpoint, a snapshot, a paused sandbox | its template, its VM description and its served closure |
| A disk, a hold, a pin | a link in the node's directories that leads to the image, or a second hard link |
| A template the node was configured with, or that the last push names | the template's record |
| A start, a pull or a publication under way | the image or the record was looked up in the last 15 minutes |

A publication under way does not stop the step: what it reads is held by the rows above. A managed
node that has heard no push since its process started keeps every template. Where a row, a record or
a directory cannot be read, the pass takes no image, since what it names is not known. A look-up is
noted before the file is looked for, and the guard takes a file only under the lock of those notes,
so a start either finds the image and keeps it or finds none and pulls it again.

### Paused relief

At high or critical pressure on the filesystem of the checkpoints or of a delta root, as the
reading enters that level, the guard frees what paused sandboxes hold **on that filesystem**, by
what it is over `evict_to`, coldest pause first. A pause none of whose files is on a filesystem
still short is left, however cold. A pass:

1. brings forward the archives that wait out their tenants' delays (at most 16 a pass);

2. deletes checkpoints only for what the archives do not cover (at most 4 a pass): a checkpoint
qualifies when its sandbox is paused with no archive, its archive target is `none`, and no other
sandbox names it. The sandbox ends with `end_reason: disk_pressure`.

The disk versions of such a sandbox end with it, in the same pass, and they weigh in its order: each file of its
version store counts once, also one that its checkpoint's hold links, and not one that the store of another sandbox
links too ([node/disks/versions.md](versions.md#the-calls-of-one-sandbox)).

A pass counts a checkpoint as what its deletion frees at once: the allocated bytes of the files that
no other name links, and of the sealed deltas only it holds. A standalone node runs step 1 only, which finds nothing to
bring forward, and deletes nothing. The bounds per pass are design goals, not measured.

### The pause reservation

A pause reserves what it will write before it touches its guest, and **reserves the guest's memory once, on the filesystem its driver
writes it to**, which the driver states before the guest stops:

| The capture writes the memory as | The memory is reserved on |
|---|---|
| A layer of the guest's memory chain: every Firecracker pause, and a Cloud Hypervisor pause in anonymous memory mode of a private guest | The VM's delta root |
| An image, or the rest of a running handoff's rounds: a Cloud Hypervisor pause in full mode or of a guest whose memory is not private | The VM's data directory |
| Nothing: a pause of the disks alone | No filesystem |

Besides the memory, the VM's data directory reserves 64 MiB for the VMM's state and the checkpoint's small files, and the delta root reserves the maps
the seals write (one byte per 4096-byte block of the root and scratch disks, plus 1 MiB for each of them) and **the folds of the pause's hold**, bounded from the
bytes the deltas they fold occupy before the stop. No capture writes two copies of the memory: the VMM writes the guest's pages into the layer,
and the seal copies what its runs need into the same file. What the guest writes to its disks between the reservation and its stop, and a memory
chain's fold past the engine's bound, are left to the room above the watermark; a full disk fails the pause with no loss (both VMMs give back
the pages they did not write).

A pause measures its filesystems when it reserves, under the reservation's lock; it does not read the
background measurement. A reservation fits when the filesystem's measured use, the reservations still held on it and this
one stay at or below `refuse_above`. A pause that does not fit first removes idle flat memory images
on the short filesystem, as many bytes as it is short of, and asks once more. A pause that still
does not fit is refused as capacity, with its guest running and its operation `not_applied`. The
memory encode after the answer reserves nothing.

**The reservation is given back once the capture returns**, all but the VM's data directory's 64 MiB, which the pause holds until its commit ends: by
then the capture's writes (the memory, the seals and the folds) are in each filesystem's own measured use, and the seal writes only small files after
it. Holding the whole reservation to the commit would count those writes twice and refuse other pauses for room taken once.

### Host bytes per sandbox

Each maintenance pass (`remote_block.maintenance_interval_secs`) samples the host bytes of up to 64 running sandboxes in
turn: the allocated blocks of the files in each run's chain directory that have no other name. A writer so counts what its
guest wrote; a linked base, and a sealed delta that a checkpoint holds too, count nothing, since neither goes with the run.
The node reports the sum and the largest (`agentrun_sandbox_host_bytes`, `_largest`), and names the five largest in a
warning at each pass while a data directory is above its high mark. The sample is never charged or refused.

The sparse cache and the hydration store are swept to their budgets every 60 s, least recently used
first: unset, the sparse cache's budget is a tenth of its filesystem up to 32 GiB, the hydration
store's a quarter up to 1 TiB (`remote_block.sparse_cache_max_bytes`, `hydration.max_bytes`). A sweep skips what a reader
holds; the hydration store never gives up an object a running guest or a decode reads. The hot entries count nothing toward
the sparse cache's budget, as they have one of their own; under disk pressure they go after its other entries.
