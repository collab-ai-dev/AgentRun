# Layered memory and restore mapping

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The files of a layered guest, remote and filled parts, the run table format, how a restore maps its memory in pieces, the base-file lock, memory chain folds, flat memory images and their catalog, filled parts, the memory device as a source, the pager, settled forms and a local resume |
| Owner area | memory |
| Depends on | [node/memory/README.md](README.md), [node/disks/format.md](../disks/format.md), [node/disks/chains.md](../disks/chains.md), [node/ublk-devices.md](../ublk-devices.md), [vmm/firecracker.md](../../vmm/firecracker.md#memory-layers) |

## Files of a layered guest

A layered guest's memory is a chain in the VM's delta directory beside its disks' chains, and a
checkpoint's hold keeps it as it keeps theirs ([node/disks/chains.md](../disks/chains.md#holds)):

| File | Where | What it is |
|---|---|---|
| `memory.base` | The VM's delta directory, in the VM's shard | A hard link of the base file: the file the VMM maps, the parent the chain's oldest layer names, and what keeps the base while the VM lives. Where the base is a device, a symlink to the device's node |
| `memory.cow` | The VM's delta directory | The writer of the next layer, owned by the VMM's account |
| `<checkpoint>.m.cow` | The VM's delta directory and a hold | A sealed layer |
| `<name>.index` | The VM's delta directory and a hold | The chain index of `<name>` |
| `<name>.runs` | A hold | The run table a restore of the chain maps |
| `memory.fold.<name>` | The VM's delta directory | A fold of the chain of `<name>` |
| `part.<chain>.<first>-<last>.m.cow` | The VM's delta directory and a hold | A remote part's descriptor |
| `memory.part.<i>.dev` | The run directory | The node of a part's device, which the VMM maps |

## Parts

A **remote part** is generations `first` to `last` of a published chain, the chain's newest, served by
a part device of the remote process. Its descriptor is a sealed delta with `part_kind = 1`, whose
header names the part (the chain document's digest, `first`, `last`) and whose map is the part's map,
with no payload. A chain index, a plan and a run table read its map as any layer's. The VMM is lent
the part's device in its place. A pause copies the pages a merge needs from that device.

The device holds the part's **packed ranges**: each maximal range of pages the part owns, data or
zero, that holds a page of data, one after another in page order. So a device is a function of its
chain and its part, and serves every restore on the node that maps that part.

A **filled part** is a sealed layer that holds the part's pages at its payload and names the part's
identity; it stands in for the descriptor in any chain ([Filled parts](#filled-parts)).

## Formats

### Run table

A restore lends its VMM the run table and the layers as descriptors. The table's own descriptor comes
first; the layers follow in the order the table numbers them: a run's source `k` (1 to `layers`) is the `k`-th layer descriptor. The node
numbers and lends the layers **newest first**, on both backends. Integers are little-endian; reserved
bytes are zero.

| Bytes | Field | Type | Meaning |
|---|---|---|---|
| 0..8 | `magic` | ASCII | `ARRUN001` |
| 8..12 | `layers` | u32 | The number of layer descriptors |
| 12..16 | `count` | u32 | The number of runs, at most `MAX_RUNS` (1,048,576) |
| 16..24 | `file_size` | u64 | The size of the memory file |
| 24..28 | `crc` | u32 | CRC32C of the whole table (header and entries) with this field read as zero |
| 28..32 | reserved |  | zero |

Then one 32-byte entry per run, in order of its first byte; no two runs overlap:

| Bytes | Field | Type | Meaning |
|---|---|---|---|
| 0..8 | `first` | u64 | The first byte of the memory file the run covers |
| 8..16 | `length` | u64 | The run's length in bytes |
| 16..20 | `source` | u32 | k in 1..=`layers`: the k-th layer; `0xFFFFFFFF`: private anonymous zero |
| 20..24 | reserved |  | zero |
| 24..32 | `offset` | u64 | The byte of the source's descriptor the run's first byte maps from; zero for a zero run |

Every `first`, `length` and `offset` is a multiple of 4096, and every run ends within the file.
What no run covers maps the base. A reader refuses a table that breaks any rule above, a
`count` above `MAX_RUNS`, or a CRC mismatch. Vectors: `vectors/memory/run-table.valid.bin`,
`run-table.invalid-overlap.bin`, `run-table.invalid-crc.bin`.

### Deriving the table

The run table is a function of the maps of the chain's layers, so every holder of the maps derives
the same one:

1. A maximal range of pages that one layer owns is one run from that layer where the layer holds a
page of data in it, and a zero run where the layer owns all of it as zero.

2. Zero runs apart only by holes of the base are one zero run.

3. Every other page maps the base.

To derive a table and to plan a seal, the control process needs the pages of the base that hold
data. It finds them once per base file with `SEEK_DATA` and `SEEK_HOLE`, and keeps them keyed by the
file's device and inode, with its size, its modification time and the size asked; a key whose size or
time changed is sought again. It keeps at most 1,024 base files and forgets them all when a new file
passes that bound. It keeps at most 65,536 runs of one file; a file with more is not kept, and each
derivation over it seeks it again ([D-47](../../decisions/register.md#deviations-from-sandbox-lab)).
A device base counts as all data.

A restore over a part derives its table with no knowledge of the base's holes, so that the table is
a function of the layers alone. The control process keeps such tables, keyed by the chain's layers,
newest first: a file by its device, inode, length and modification time, the device of a part by the
part's chain and generations. A filled copy of a part and the part's device hold a page in different
places, so they share no table. Of the restores of one moment the first derives the table and the
others wait for it. It keeps at most 16 MiB of tables and forgets them all when a new one passes
that bound. Each VM's directory has the table in a file of its own.

A run of a local layer maps the layer at `payload_offset(size) + first`. A run of a remote part maps
the part's device at the page's place in the packing. A capture whose table would pass the run cap
of its size fails ([capture.md](capture.md#run-cap-and-joins)). A node of a build with a lower cap
refuses a chain past it.

## Mapping

A restore maps memory **in pieces**, and maps no base under its runs:

1. The VMM reserves the guest's memory (an anonymous `PROT_NONE` mapping of its whole size).

2. For each piece the run table plans, in order, it maps in place (`MAP_FIXED`):

   - a piece of the base between two holes or runs: `MAP_PRIVATE` of the base file at the piece's
offset;

   - a layer run: `MAP_PRIVATE` of the layer at the run's offset;

   - a zero run: private anonymous memory.

3. Each hole of the base of at least 2 MiB, the 256 largest, maps as private anonymous memory (a smaller hole stays mapped from the base, where it reads as zero), and
each such hole and each zero run is advised `MADV_NOHUGEPAGE`. A guest's first write there takes
one 4 KiB anonymous page, and the page cache keeps no page of zeros. A capture that finds written
pages by pagemap then finds only the pages the guest wrote.

4. The VMM loads every snapshot with huge pages off, whatever the snapshot recorded.

5. A restore with no layer, a create included, maps in pieces too: each piece of the base between two
holes of at least 2 MiB (the 256 largest) maps `MAP_PRIVATE` of the base in place, and each such
hole maps as private anonymous memory. A base with no such hole maps as one mapping per memory
region.

No mapping of the base is ever split. Each mapping of a piece of the base takes the base file's `i_mmap_rwsem` once. A page the guest
writes becomes the VMM's private copy; nothing writes the base or a layer. Every restore of one base
on the node shares the base's page cache. A restore reads no hole of a layer and needs no other
process when its base and layers are local.

Each restore logs one line at `info`, `a restore's memory is mapped`, with the sandbox, the flat image it maps (if
any) and `memory`: `image+part` (a flat image with the filled part of the chain's newer generations laid over it),
`image+part-device` (a flat image with a device of those generations over it), `image`, `part-device`,
`layers+device` (the checkpoint's layers over the closure's device), `device`, `paged` (a [pager](#the-pager) serves the whole chain),
`layers`, or `file` (the checkpoint's own memory file).

A restore may advise how the kernel reads the base: `random` while at least `burst_restores_at`
restores of the driver are unanswered, `normal` after the burst, for wholly local memory; a memory that
devices serve takes the advice by device ([The memory device as a source](#the-memory-device-as-a-source)). Both
backends take the advice ([vmm/README.md](../../vmm/README.md)).

### Data runs of the base

A load names the **data runs** of its base file, so that its VMM seeks nothing in the base:

1. A data run is a byte offset and a length. The load lists them in offset order, apart. Outside
them the file is holes. The VMM takes the base's holes from the list, then keeps those of at least
2 MiB, the 256 largest, as step 3 of [Mapping](#mapping) says.

2. The control process finds a file's runs at the file's first restore after the process starts. It
opens the file, seeks it with `SEEK_DATA` and `SEEK_HOLE`, and joins two runs whose gap is under
2 MiB, since the VMM maps no smaller hole as anonymous memory.

3. It keeps the result keyed by the file's device and inode, with its size and modification time.
A later restore of the file costs one `stat`. A file whose size or modification time changed is
sought again. It keeps the result only when the file it opened has the key's device and inode.

4. Each file has its own lock: the first restore of a file seeks it while the other restores of that
file wait. Restores of other files do not wait. The lock of the whole cache is held only to find a
file's slot.

5. A file with more than 1,024 runs after the join is told none, and its VMM seeks its holes. The
node keeps at most 4,096 files; a new file past that bound clears the whole cache. By construction
the cache holds at most 64 MiB.

6. A device base, a pager-served memory, and a restore that maps no file are told no runs.

7. The VMM refuses a load whose runs are out of order, overlap, are empty, or end past the file's
size as the VMM itself measures it. An empty list means a file of holes. The runs belong to the one
load request that names them: a load that fails leaves nothing for the next load of the process.

8. A failure to `stat`, open or seek the file fails the restore before the load, with an I/O error.
Nothing of the guest has run.

9. A node qualifies its VMM binary at start by a probe load that names runs
([vmm/README.md](../../vmm/README.md)). A binary that does not know the field is refused. Only the loads of items 5 and 6
leave the field out; every other load names its runs, an empty list for a file of holes.

The cache lives in memory only: a restarted control process seeks each file again at its first
restore. A base is never rewritten in place ([invariant 8](README.md#invariants)), so a key never
names stale runs. The time counts in the restore's link phase.

Evidence (sandbox-lab): historical measurement M-269: on Firecracker, 1,000 creates of one template
went from 96,000 VMM seeks of the base to 9,000 and from a load median of 27-593 ms to 24-46 ms;
M-270: on Cloud Hypervisor, 1,000 restores of one template took 118 s of restore time in all against
501 s.

### The base-file lock

The restores of one template share one base file, and each mapping of a piece takes its
`i_mmap_rwsem` for writing. Three things keep the number of pieces low: mapping in pieces (one write
of the lock per piece instead of three per run), seal joins of 4 pages, and a publication that keeps
the runs its seal planned ([capture.md](capture.md#run-cap-and-joins)). A burst still waits on this
lock: at 1,000 restores at once over one base, a load maps about 186 pieces and takes about 100 ms.

Three further options were measured and not taken:

| Option | Measured | Disposition |
|---|---|---|
| A window of loads per base | 15% off a burst's wall time in a probe (M-272) | Deferred |
| A copy of the base for each guest | 22 ms a burst in the probe, at the base's size per guest | Refused on density |
| A seal join of 16 or 64 pages | Load 32 ms or 13 ms against 97 ms; 87 or 151 of 186 pieces removed, for 3.0 or 10.2 MiB more in the layer, copied inside the stop (M-274) | Open: [decisions/open-questions.md](../../decisions/open-questions.md) |

Evidence (sandbox-lab): historical measurements of [provenance.md](../../provenance.md#measurements):
M-5 and M-6, 64 concurrent restores of 1,024 runs each, a median of 312 ms over one base against 26 ms
over a copy each; with pieces, 1,000 restores of 1,024 runs ended in 2.58 s against 7.05 s. M-271:
1,000 layered restores at once over one base had their last guest ready at 1,133-1,346 ms, one `mmap`
taking 2.8 µs at 4 restores at once and 205 µs at 1,000. M-273: with runs kept whole and the base's
data pages kept, 526-560 ms, for a published part 4.6% larger.

## Memory chain folds

A pause folds a hold's memory chain only at `MAX_LAYERS`. A fold joins only the local layers above
the newest remote part. After a restore whose chain holds `FOLD_AT` (8, a constant, not a setting) such layers or more,
one worker of the driver folds them into `memory.fold.<name>` while the guest runs; the VM's next
capture holds the fold in place of the layers it folds and derives its run table from the chain
with the fold. No file a VMM maps changes. A capture after which a guest on the dirty log runs on
folds the hold's memory chain by the tiers of the disks and puts each fold in place in the VM's
directory, except the newest layer, so the chain stays about as deep as the hold.

## Flat memory images

A **flat memory image** is a complete memory file that the node decodes from a chain it holds whole;
a restore maps it with no serving process. It is a serving form, never a checkpoint. A node keeps
whole what several checkpoints stand on: the memory of a template. The chain of a checkpoint over a
template is not decoded whole, as that would copy the template's pages once for each checkpoint, on disk and
in the page cache; its restores map its own part over the template's image ([Build](#build)).

### Catalog

The flat memory catalog indexes each image by its chain's generations, so a restore finds a base
among the images whose chain is a prefix of its own. The catalog is rebuilt from the files on disk by
a **reconcile** that runs once in a catalog's life, before anything is offered, built or evicted; a second call changes
nothing. It reads every entry of every data directory before it decides anything. An entry is **complete** when its image
is a file of the recorded length and file identity, has no write bit, and its directory exists. Then, for each chain:

1. A complete entry that a live execution holds is kept; where several are held, each is kept, and the one with the lowest
image ID is the chain's offered image.

2. Otherwise the complete entry with the lowest image ID is kept and offered.

3. Every other complete entry is a duplicate: one no execution holds is removed with its directory; one an execution holds is
kept for it, offered to nobody, and removed when its last lease ends.

4. An incomplete entry is never the reason another is a duplicate. One no execution holds is removed with its directory; one an
execution holds is kept for it, offered to nobody, and removed when its last lease ends.

5. An entry that does not parse is treated as incomplete. A file whose name is not an entry's is removed.

An image directory that no entry and no live execution names is removed: the entry is written last, so such a directory is a
build that did not finish. The reconcile never touches staging directories. The order is deterministic, whatever the listing
order ([D-59](../../decisions/register.md#deviations-from-sandbox-lab)).

An image's entry holds `read_first`: the earliest part of the read record of its chain, in file
order, joined across gaps of up to 8 pages. It holds up to an eighth of the guest's memory, at least
128 MiB and at most 1 GiB, in at most 4,096 runs; a record whose earliest reads make more runs is
halved, and halved again, until its runs fit (measured, M-277: a record of 128 MiB had held 31 % of what a restored guest touched). When a restore maps the image, **the node's driver** (not
the VMM) reads those runs ahead with `POSIX_FADV_WILLNEED` in 128 KiB steps on a thread of its own, on
both backends. One reading of an image
stands for 2 s, so a burst of one image reads it once, and it reads only while fewer than `burst_restores_at` restores are
unanswered and fewer reads ahead than that run. The simulated backend reads nothing ahead. Measured
(M-59): a create alone 73-74 ms to 29-30 ms, 20 at once 54-55 to 34-40 ms; 32 MiB read ahead held only 1,466 of 6,073
touched pages and gave 43 ms; ungated, a burst of 1,000 distinct images ran 3,357 / 6,225 ms (p50 / p99) against
2,561 / 5,619 ms gated.

### Build

The settling loop builds an image for each of these, the most wanted first:

1. A startup checkpoint this node built, whose chain was encoded from its own image: the node links
that image into the catalog rather than decodes it (one inode, one page cache with the image every
create maps).

2. A startup checkpoint that a push names at the `full` distribution level and that this node laid
out; where the push asks `flat_memory`, before every unasked one.

3. Others, by the most recent restore of their checkpoint.

What is built for one of the third kind follows from what its chain stands on:

| The chain's oldest generations | Built |
|---|---|
| An image here holds them | The filled copy of the newer generations ([Filled parts](#filled-parts)) |
| Another chain restored here has them too, or a push names the chain and a template pushed here is under it | An image of those generations, once, and then the filled copy of the newer ones |
| They are a template's, and nothing else restored here stands on them | Nothing: the restores stay on the devices, until another such chain is restored, an image of the template is here, or the next push |
| Nothing the node knows | An image of the whole chain |

Where several counts of generations are shared, the fewest are taken: those of the template, and not of one guest's
earlier checkpoint. A template pushed here sets the least. A checkpoint that can start from a file of its whole chain
alone (a diff over the rounds of a move) gets that file, and so does every chain on a node that lays no parts. A restore over a
template that is not decoded is slower than one from a file; that is the price of one copy. For a template of
1 GiB and 20 checkpoints that wrote 64 MiB each, whole files hold 21 GiB and an image with parts 2.25 GiB (computed).

A link needs no remote process: the settling loop links the image of a startup checkpoint this node built on every node
([D-62](../../decisions/register.md#deviations-from-sandbox-lab)). A decode runs only where the remote process serves, every object that it reads is complete locally,
in a store or chunk by chunk in the sparse cache,
the maintenance ledger admits the job by its bytes, the filesystem stays under
`capacity.disk.evict_above`, and no restore of that checkpoint records its first reads. Steps:

1. Ask the remote process to flatten the chain into a staging directory. The output's name must be free: the remote
process removes, follows and overwrites nothing that it finds under it, and leaves no file unless the flatten ends well.
Where the node gives it a file instead (an image that later generations are placed onto, an empty layer), that must be
a regular file of one name and of the image's length.

2. The remote process first verifies each content-named object end to end, in 4 MiB reads at background priority,
against the SHA-256 and size the manifest pins: a complete object on the node is complete by the contract of whoever
stored it, and a file that rotted since would otherwise become an image every later restore maps. An object named by
assignment is not hashed; its frames carry CRC32C, checked as they decode. It then writes the newest owner of every page
at its offset, skips zero pages, and so writes a sparse file. It reads only objects the caller opened, through the
caller's broker, so a flatten never reaches an origin.

3. The VMM backend builds a snapshot around the file: hard links to the checkpoint's state and
disks, and a manifest of its own.

4. The control process renames the directory into place, validates it there (inode, length, seal),
and indexes it.

While a flatten runs, the control process looks every second at disk pressure and at the room left in the output
directory; pressure that is not normal, or no room, cancels the flatten, which settles as a failed decode.

A flatten whose answer is lost (the connection broke, the node's process ended) may still run, and still fills the disk.
The control process asks the remote process to stop it, and gives the decode's room back and removes its files only once
the remote process says that nothing runs. A new life of the node does the same for whatever the staging directories
hold, and decodes nothing before.

A restore of an image takes a **lease** as it plans, before admission; an execution that maps an image as
its base holds the lease for the VM's life. Where the image, or the filled part beside it, went between the
plan and the lease, the restore is planned again with what is left, three times at most, and is then refused
retryably. A lease and an eviction take the same lock. Disk pressure evicts
idle images that no distribution asked for first, least recently used first, and those a
distribution asked for last. Eviction skips an image another name links. A failed build retries after
5 minutes; a build that found a corrupt object after 6 hours.

### The empty base

A booted guest's base is the empty base of its size: a sealed sparse file of holes that the node makes
once per length and every booted guest of that length shares. A first generation that owns every
page as zero proves itself as that base by its bitmap digests and lengths alone; such a chain maps the
empty base with no part. At ext4's link limit, or where the VM's shard is on another filesystem than
the empty base, the VM gets an inode of holes of its own in the base's place. A base that holds data
never gets a second inode.

**Every seed lies over the empty base**: its first generation is the empty generation of its length
([artifacts/encode.md](../../artifacts/encode.md#what-is-encoded-and-when)). A booted guest's image holds only the pages
it wrote ([README.md](README.md#memory-forms-of-a-checkpoint)), so its seed is the empty generation and one generation of
those pages. The flat memory catalog holds an image of the empty base for each length: a read-only image of holes holding
the empty generation, made in the restore's shard at the first restore of a chain of that length and offered under every
chain of that length ([Catalog](#catalog)). A restore of a seed maps that image as its chain's oldest generation, with
no device, and only the newer generations from a part device or their filled copy
([README.md](README.md#sources-of-a-restore)). A page the data generation does not own reads from the empty base, never
from a device: its large holes map as anonymous memory and a smaller one reads as zero from the base ([Mapping](#mapping)),
so a guest's first write to a page the checkpoint never wrote takes a zero page.

## Filled parts

The settling loop fills a remote part worth a copy: one that a running guest maps through its device
(its pause will hold it), or that a paused guest's next resume would map through a device over a
base it maps with no device. A fill:

1. waits until the node holds all that the fill reads: the maps of every generation, and the data of the part's own. An
object is here whole in a store, or with every chunk of it in the sparse cache, which a hot fill or a guest's own reads left
there. A chunk that goes meanwhile ends the fill, and nothing is fetched;

2. takes a maintenance ledger charge by the bytes it writes, room on the disk, and a hold on the
objects;

3. makes an empty layer in the staging of the part store's root in the data directory of the image
the part lies over;

4. asks the remote process to flatten the part's generations into it, mark the pages they own as
zero, and seal it as a copy of the part;

5. renames it into the part store (`<chain>-<first>-<last>.m.cow`).

A restore whose chain holds a part this node filled maps the copy in the part's place, with no device
and no remote process: it plans as a local image, links the copy under the part's name, and makes the
chain's index and run table again in the VM's directory. A publication stops at the copy as at the
part. Disk pressure removes an idle filled part after the flat memory images, the least recently
leased first; a part that a VM's directory or a hold links stays, as its space would not come back.
A failed fill retries after 5 minutes.

**The part store has a root, `memory-parts/`, in every data directory, and a part stays where it was
filled.** A restore links the part of its own data directory. Where another data directory on another
filesystem holds the part, the restore makes one copy of it in its own directory's root, under a
maintenance ledger charge; the starts that ask for it meanwhile wait for that copy, and every later
run there links it. A copy for each run would be a file of that run alone, whose pages in memory no
other run shares. A copy that finds no room refuses the start `artifact_unavailable`, retryable; a
held chain maps the part from its device instead. The copies are counted
(`agentrun_memory_part_copies_total`). **A memory base is never copied**: a start whose base is
on another filesystem than its run is refused the same way.

## The memory device as a source

A memory device is a read-only ublk device over generations of a chain
([node/ublk-devices.md](../ublk-devices.md#queue-counts)).

**One device for each set of generations.** A memory device's key is the first 16 bytes, in lowercase hex, of a SHA-256
over: `part` or `whole`; the chain's geometry as JSON; for each generation the device presents (a part: `first` to `last`;
whole: all), each object's digest bytes and its size as u64 little-endian; then the device's queue count, queue depth and
largest request, each little-endian. Nothing else enters it, so two checkpoints whose chains hold the same generations map
one device, whatever chain, checkpoint or tenant names them: the base of every checkpoint of one template is one device on
the node, and its page cache holds the template's pages once. The first member **founds** the device: the device reads under
the founder's grants and tenant and keeps one record of first reads, which is the founder's: what the device read for one member is in
the page cache for the next, so no device sees a later member's reads. A later member's capture keeps the recorded order that the device
plays back, where it plays one. The last member to leave stops and deletes it. A part
device that also presents its base presents the generations below the part as a device of their own, whose key covers only
those generations; the member joins both, and either device that ends ends the member. The VMM maps it `MAP_PRIVATE`, and the
kernel fills guest faults from the device's page cache. A page the guest writes becomes the VMM's
private copy and never reaches the device. A mapped guest that gives memory back on Firecracker has the VMM replace
those ranges with anonymous zero pages; the device never sees them, the checkpoint records them, and
the next generation marks them zero. On Cloud Hypervisor a given-back page reads the device again.

A memory device's **prefault** fills its page cache ahead of the guests' faults:

1. It reads the plan once through the block device, with buffered reads of 1 MiB into a thread-local
buffer it discards; it never uses `O_DIRECT`, which would bypass the cache it fills.

2. It follows the fetch read by read: the playback reports the image pages of each read as it lands,
and the prefault reads exactly those, neither racing the fetch nor waiting for the whole fetch.

3. Reads of one device in flight are `min(8, max(1, queues × depth / 2 / ceil(1 MiB / largest transfer)))`, so the guests' faults always find half the tags free: 8 at the
defaults (4 queues of 64 tags, 256 KiB). The node shares 32 reads.
Both bounds are queues of waiters in arrival order.

4. The reads run on the threads that hold the process's block devices, never on a thread that shares
the process's own descriptor table. Its open of the device stays until the device stops and is
closed as the device's last open.

5. The restore settles when the prefault ends, however it ends; a fill of the device's objects waits
for that. A prefault is only an optimisation: a cache it failed to fill is one the guest fills a
fault at a time.

A memory that devices serve takes the read advice by device: it reads a page at a time where at least
`burst_restores_at` (10) restores of the driver are unanswered and at least 64 unanswered restores map
each of its devices; otherwise its guests read around their faults by the device's own read-ahead
([node/ublk-devices.md](../ublk-devices.md#the-read-ahead-of-memory-and-image-devices)). The advice holds until 30 s
after the guest answered, and longer while at least `burst_restores_at` restores are unanswered, since the guests that still
start need the disk more: the driver looks again each second, and tells a VMM all the same 5 min after it was due. One thread
tells one VMM every 10 ms, in the order of their answers; it lives only while a VMM waits, and a VMM that ends waits no
longer. Evidence (sandbox-lab): historical
measurement M-303: with 1,000 guests on a device the last guest was ready at 272-282 ms reading a page at a
time against 389-528 ms reading around; with 8 guests on a device, 1,585 against 801 ms.

## The pager

A `userfaultfd` pager in the remote process serves a whole memory chain to a VMM, on a host that has no device for it. It is
**off** by default (`remote_memory.userfaultfd = off`).

### When a pager serves

A start takes a pager where all of this holds, and a device or local files otherwise:

1. The setting is `auto` or `on`, and the host's proof found a `userfaultfd`. With `on`, a host without one is refused with the
kernel's reason.

2. The backend loads a snapshot over a pager: Firecracker does, Cloud Hypervisor does not.

3. The remote process serves, says in its status that it pages guests, and presents no device. The pages of a device are
shared by every guest of its chain and a pager's are each guest's own, so a device is always taken first.

4. The checkpoint's closure names its memory as a chain. Such a node fetches a published closure as one with devices does, except
that its disks are laid out and its overlay images are decoded here.

A pager gives its guest the pages of one chain, and the VMM maps no layer over them. So a resume here of a checkpoint that keeps
memory layers over such a chain first encodes those layers as one more generation of the chain, as the
checkpoint's publication does, into the node's publication store; where that publication already wrote the chain, it is taken from there. The
remote process reads the new generation from that store and the ones below it from wherever they are. The run's record names the new
chain, and the run's next capture lies over that one. Once no run and no checkpoint stands on the chain, its objects go with the other
objects of the store that nobody names.

A capture of a paged guest writes a layer with the pages that the guest wrote, by KVM's dirty log
([capture.md](capture.md#start-the-dirty-log-after-the-first-capture)). Nothing below the layer can be read by the control process, so
its seal joins no runs; what the guest gave back before the run's first capture is the layer's as zero
([capture.md](capture.md#given-back-ranges)).

A paged run ends when its backing ends: a fault that cannot be served must not wait for ever. A remote process that is replaced takes
the guest over ([takeover](#takeover)).

### Arming

1. The control process opens the backing and returns at once: the bootstrap (every generation's bitmaps, fetched
concurrently) overlaps the VMM's start. The bootstrap and the listener have 120 s; the backing's open has 120 s.

2. Once the VMM process exists, the driver names it to the control process, which sends the peer it expects: pid, start time,
uid. The backing binds only after that, so its socket never exists before there is a peer to check. The start looks for the
socket every 200 µs, and links it into the VM's run directory under a short name of its own, which is what the load names.

3. It binds under a staging name (the final name with its last byte replaced by `~`, or by `#` where it already ends in
`~`, so the name is never longer than the checked `sun_path`), sets mode 0600, gives it to the VMM's uid and renames it
into place; it removes a stale file first and unlinks the socket when dropped. It waits for the connection on readiness;
no thread is parked in `accept`.

4. On the one connection it unlinks the path, then checks the peer: pid and uid from `SO_PEERCRED`, and the start time from
field 22 of `/proc/<pid>/task/<pid>/stat`, counting fields after the last `)`. A mismatch refuses the peer.

5. It reads **one** message within 10 s of the accept: at most 64 KiB with `MSG_CMSG_CLOEXEC`, room for 4 descriptors;
none, or more than one, refuses the handshake and closes what came. The descriptor is made non-blocking whatever flags
the VMM set. The body is JSON, a list of `{base_host_virt_addr, size, offset, page_size?, page_size_kib?}`: 1 to 256
regions; a `page_size` or `page_size_kib` present must equal the page size, both in bytes (Firecracker sends the two with
the same value, and the second, whose name is wrong, goes with its version 2.0); sizes above zero and whole pages;
addresses and image offsets page-aligned, with no overflow; no overlap in host space or in image space; the sizes sum to
exactly the image's bytes.

6. It writes the VMM's identity and regions (`pager.vm.json`) before it serves, then starts the succession records.

7. The fault loop publishes the armed receipt (`pager.armed.json`) just before its first wait. The control process waits
for it once the load answered, at most until the start's deadline, and no vCPU runs before it. A backing that ends meanwhile
fails the start at once.

8. The pager keeps its end of the VMM's socket open and never reads it again: closing it would tell the VMM its handler is
gone.

The VMM makes the descriptor with `O_CLOEXEC` and without `UFFD_USER_MODE_ONLY`: KVM touches a guest's page from the
kernel, and such a fault must reach the pager too. Only an account that may open `/dev/userfaultfd`, or root, gets such a
descriptor. Where the setting is on, the control process asks the host at its start for a descriptor with missing faults and
the event of a discard, and is refused with the kernel's reason where it has none
([host qualification](../../vmm/host-qualification.md)).

### The fault loop

Each VM's loop is one task on the remote process's serving runtime, and the descriptor is registered with that runtime's
reactor. The loop owns the descriptor: one reader, because two would each miss half the removals. Each fault that is not
answered in the loop runs as a task on the same runtime. **The pager holds no permits**: a faulting thread is blocked in
the kernel until its page is installed, so faults in flight cannot outnumber the threads touching guest memory, and the
range broker's foreground places bound the fetches. A loop that waited for a permit would stop reading events, and an
unread removal is the one thing that must not happen.

| Bound | Value |
|---|---|
| Events per read | 64 |
| Zero faults the loop answers itself per batch | 16 |
| Wait before a deferred install tries again | 200 µs |
| Span | `remote_memory.prefetch_pages` (64, 256 KiB; 0 means 64) |
| One fault, from claim to install | `remote_read.guest_read_deadline_secs` (30 s) |
| Protection slot | 128 MiB |

1. Before its first wait the loop awaits arming, which publishes the receipt; a failure ends it. A takeover then wakes
every registered region (`UFFDIO_WAKE`). Otherwise the playback starts here (below).

2. Each turn waits for the descriptor to be readable **and** for the next fault task to end: a task that fails ends the
loop at once, whether or not the guest faults again.

3. When readable it sets the reading mark and, under the chain's install lock taken for write, reads up to 64 events
without blocking and records their removals (step 7): the guest's discard goes on once its event is read, so an install
between the read and the record would bring the discarded bytes back. `ENODEV` (the address space is gone:
the VMM exited) is the ordinary end: it clears the mark, stops its tasks and returns. Another error ends the pager; a
spurious readiness waits again; zero events end it as `ENODEV` does.

4. A batch of fewer than 64 events is everything the queue held, so the loop clears readiness and waits for the next edge
instead of reading again.

5. A batch with no removal clears the mark at once: a fault read and never answered is sent round again by a successor's
wake. Each event is then dispatched **without waiting for anything**. After a batch with removals a journal that grew long
is folded ([takeover](#takeover)), and then the mark is cleared.

6. A fault on a page that resolves to zero, while fewer than 16 were answered in this batch, is answered in the loop with
`UFFDIO_ZEROPAGE` when the claim is its own and the install does not defer; every other fault becomes a task.

7. A remove or unmap event's host range is translated to image pages, rounded inward. Before the install lock that the
batch was read under is let go, each range joins the removal set, its pages leave the served set and the succession journal
records it. Removals are handled in the loop, never spawned, so the set changes before any event is dispatched.

8. A fork, remap or other event ends the pager: no such feature is negotiated.

9. The loop ends with the VMM's process, which it watches by a `pidfd` opened before the first wait and checked against the
start time: the kernel says nothing on the descriptor of an address space that is gone while the pager holds it.

**Removals and `EAGAIN`.** The kernel raises a count for the length of a discard and lowers it when the removal event is
*read*; while it is raised, every `UFFDIO_COPY` and `UFFDIO_ZEROPAGE` fails with `EAGAIN`. So `EAGAIN` with nothing filled is
a deferral, never a failure (treating it as fatal would end the VM at its first balloon operation): the fault waits 200 µs,
**resolves again** (which is how it learns the pages are now zero) and retries, bounded by the fault's deadline. Every data
install runs under the install lock taken for read and first checks, word by word, that no page of its span is in the
removal set; a span that hits one defers. The count drops before the discard itself, so this check is what keeps a copy
resolved before the discard from landing after it. Zeros need no check before their install: they cannot bring back what
was discarded. They are counted as served under the install lock, without the pages that a removal took since: a fault on
a page counted there and not present would be woken for ever. `ESRCH` means the VMM exited, which is not an error; an
error of `UFFDIO_ZEROPAGE` that is none of those named here ends the pager. The removal set is atomic 64-bit words read relaxed on resolve; the
install-time check is the only ordering point.

**Spans.** A fault's span is bounded by the span setting, the pages left in its region and the next 128 MiB slot boundary
in the region, and is cut **before** the first later page already served, since the kernel stops a copy at a present page
and bytes read past it would be wasted. Resolution gives one source per span: a removed page gives zeros over the run of
removed pages; otherwise the newest generation that owns the page decides, and the span stops at a change between zero and
data, at a removed page, or at a page a newer generation owns. A span is never empty.

**Coalescing.** Spans in flight are a map from first page to span under one mutex, and never overlap. A fault on a page an
in-flight span covers waits on that span; any other fault inserts its span, cut at the next span in flight, and owns it.
The owner's guard, when dropped however the fault ended, removes the span and then **closes** a semaphore of no permits that
the first waiter created; a closed semaphore fails every acquire, including one that starts later, so no waiter can miss the
release (a condition-variable notify can). A released waiter wakes its own page and returns; a page still missing faults
again.

**Installing.** The whole of one owned fault (claim, each resolve, the fetch, deferrals and the install) runs under the
fault deadline; expiry ends the pager and the VM. A zero span is installed with `UFFDIO_ZEROPAGE`, which wakes. A data span
is read at foreground priority, and each decoded piece is installed as it arrives with `UFFDIO_COPY_MODE_DONTWAKE`, under the
removal check; after the last piece **one** `UFFDIO_WAKE` covers every page installed. A short piece, or a later piece that
finds a page present, defers or fails, ends the span early, and the pages already installed are still woken. `EEXIST` wakes
the faulted page and counts as present. Only installed pages are counted; data pages join the read record, zero spans do
not, as they cost no read. The pager counts faults, pages served, zero pages, removed ranges, deferred installs, coalesced
faults and pages playback installed.

**Playback.** A restore's recorded plan ([artifacts/remote-reads.md](../../artifacts/remote-reads.md#playback)) is installed
behind the guest, in plan order, in windows, as many at once as the broker has background streams. It is an optimisation
only: a page it leaves out is one that the guest faults in.

- It reads at background priority and claims no span, so no fault waits for it. Zeros are left to the faults, which the loop
  answers with no read.
- A piece is installed page run by page run under the install lock taken for read, around the pages that are served and those
  the guest discarded, with a copy that wakes. A page that a fault installed meanwhile (`EEXIST`) counts as served and the
  piece goes on after it. The kernel answers `EAGAIN` for a copy that stopped at such a page too, so `EAGAIN` ends the span
  only where nothing went in: a discard is under way.
- A window has the time of one fault and then ends alone. Another failure ends the playback with a warning in the log, never
  the pager.
- What it installs is counted as played and does not join the read record: nobody asked for it.

### Takeover

While `remote_memory.pager_recovery` (true by default) holds, the pager keeps **succession records** for a replacement
remote process:

| Record | Form |
|---|---|
| `pager.reading` | One byte, mapped shared, so a set or clear is one store and survives a kill: set before every read of the descriptor, cleared once every removal the read returned is recorded. A removal that cannot be appended leaves it set for good |
| `pager.removals` | A journal of 16-byte records, first and end page as u64 little-endian, one `write` each |
| `pager.discarded` | The published bitmap of discarded pages: every page discarded until the journal was folded into it |

**Folding.** A journal of 1 MiB (65,536 discards) is folded: the bitmap of every page discarded so far is published by a
rename, and then the journal begins again. The mark is set meanwhile, so that no capture reads the two between their change,
and whoever reads both reads **the journal first**: what it no longer holds, the bitmap does. A process that ends between the
two steps leaves both, which say the same. A fold that fails keeps the journal and is tried once it grew by as much again.

A replacement takes the VMMs' descriptors at its start, each by the `pager.vm.json` of its records, before it enters its
ruleset and with one thread: a process that a ruleset holds traces none outside it, and the right to trace
(`CAP_SYS_PTRACE`) is given up for good right after. It finds a VMM's descriptor by the one `anon_inode:[userfaultfd]`
entry of `/proc/<pid>/fd` (more than one refuses) and takes it with `pidfd_open` and `pidfd_getfd`, and then checks that the
process started when the record says: the number of one that ended is given again. Those that no reopened backing asks for
are closed once all are reopened.

A reopened pager's record must name the expected VMM, and it refuses to serve where the reading mark is set,
missing or unreadable. It refuses a journal that ends inside a record. It loads the published bitmap and the journal into its
removal set before it serves (the page count must equal the image's), wakes every region after arming so that a fault its
predecessor read and never answered is sent round again, and plays nothing back. Its read record begins anew. What the
guest does while nobody serves (a fault, a discard) waits in the kernel for the replacement.

A capture of a pager-served guest reads the journal's length with the mark clear on both sides of the read, trying every
50 µs for at most 5 ms and failing after; it takes whole records only. Its given-back set is the published bitmap and every
journal record up to that length ([capture.md](capture.md#given-back-ranges)).

**Qualification.** A host qualifies the pager by making a descriptor and asking `UFFDIO_API` with no features, so the
kernel reports every feature it has in the one call a descriptor allows. `UFFD_FEATURE_EVENT_REMOVE` is required (without
it a discarded page would fall through to a parent); the thread ID, write-protect fault flag and minor shmem faults are
recorded. No mapping is registered ([vmm/host-qualification.md](../../vmm/host-qualification.md)).

## Settled forms

A **settled form** is a form of what a node holds whole that a start opens with no device and no other
process: a disk laid out as its image and a delta, a flat memory image, a filled part. The settling
loop makes them in the background, on one thread (`engine-flat`), the memory images before the disks, woken by events (a fill
that ended, a template pulled, a startup build that ended, a start that found its images not yet
decoded), with the maintenance interval as a fallback. A restore converts nothing it can be served:
it takes the served form now, and the settled form serves the next start.

## A local resume

A resume on the checkpoint's own node maps the base and the runs of the checkpoint's layers over it.
The base's page cache is the one every guest of that base shares, so a resume reads from the disk
only the pages no other guest of the base read and the pages of its own layers. Nothing reads the
layers ahead of the guest. A read-ahead of the working set a pause recorded (`mincore` of the old image, read in the new one
beside the VMM's restore) was built and removed: the guest's fault wait fell from 193 to 9 ms, but bursts of 16 resumes became
much slower, because 40-90 MiB more per image queued ahead of the VMM's own restore (M-349). A configuration that names
`restore.read_ahead_mib` is refused.
