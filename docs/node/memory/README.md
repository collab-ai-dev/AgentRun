# Guest memory

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The coordinates of guest memory, the model of a base and layers over it, the memory forms of a checkpoint, the memory chain of a publication, the sources a restore maps, guest reclaim and host memory, and the page map of the memory area |
| Owner area | memory |
| Depends on | [node/memory/layers.md](layers.md), [node/memory/capture.md](capture.md), [node/disks/format.md](../disks/format.md), [artifacts/formats.md](../../artifacts/formats.md#memory-chain-document) |

## Coordinates

| Coordinate | Meaning |
|---|---|
| Guest physical address (GPA) | The address the guest's kernel uses. The VMM's memory layout maps GPA ranges (regions) to offsets of one memory file. |
| Image offset | The byte offset in the **memory file**: the guest's memory laid out region after region, as the VMM's snapshot records the regions. A guest whose memory grows has its whole growth region in the file, unplugged slots as holes. |
| Source-file offset | The byte offset in the file a page is mapped from: the base image (offset = image offset), a layer (offset = `payload_offset(size) +` image offset, [node/disks/format.md](../disks/format.md#file-layout)), or a part device (offset = the page's place in the part's packing) |

All three use pages of 4096 bytes. A run table, a layer and a part map every page by its image
offset. The VMM's snapshot is the only map between GPA and image offset.

## The model

**A guest's memory is a base and layers over it.** The base is its template's memory image. A layer
holds pages that a checkpoint, or the checkpoints it came from, wrote over the base.

| Term | Meaning |
|---|---|
| Base | The template's memory: one local file a host holds whole (decoded or built there), or a memory device where the template is not held whole. A booted guest's base is the **empty base** of its size: a sealed file of holes, one per size on the node. |
| Local layer | A sealed delta of the memory file in the local delta format ([node/disks/format.md](../disks/format.md)): the pages one capture wrote |
| Remote part | Generations of a published memory chain that a part device of the remote process holds; in a chain, a descriptor of the local delta format with the part's map and no payload |
| Filled part | A local copy of a remote part: a sealed layer that holds the part's pages and names the part; it stands in for the descriptor |
| Run table | The runs a restore maps over the base, each from one layer or as zero ([layers.md](layers.md#formats)) |

Every guest is layered, whatever its template: one built on the node, or one pushed to it. A create
is a guest with no layer. A restore maps its memory in pieces, with or without layers: the base
between its holes and runs, each run of each layer, and each large hole as anonymous memory
([layers.md](layers.md#mapping)). No mapping of the base is ever split, and the load is told the
base's data runs, so its VMM seeks nothing ([layers.md](layers.md#data-runs-of-the-base)). A pause writes only the pages written since the restore, into a new
local layer. No memory image is cloned, and no memory image is written out again.

## Memory forms of a checkpoint

| Form | When | Content |
|---|---|---|
| Image | A startup build's capture (its template's base); a whole dump of a guest restored by a copy or booted with shared RAM | A complete image. A template base is written by the VMM itself where the snapshot is: a Diff of every page written since boot into a new file of the image's length, holes elsewhere, so the base is sparse (a 2 GiB guest's base held 95 MB of data and 2,052 MB of holes, M-321). A written page that reads as zero, such as one the startup shed gave back, is a hole too: the dirty log still names it, and the VMM leaves it unwritten. Only the first capture of a booted guest with no layer can be a base; a later one is refused |
| Layered | Every other capture | A link of the base (or, over a memory device, a hole of the guest's size), and the guest's layers in the checkpoint's hold |
| Diff | The rest of a running handoff's rounds (its held capture after rounds) | The pages written since the last round. **No round and no stop after rounds records a page as given back**: the removal record covers the whole run, so a page freed in one round and written in the next would read as zero. A freed page reads on the target as its older content, which the guest holds free |

A guest restored from a startup checkpoint, from a checkpoint on its node, from a flat image or over a memory device, and a
booted guest, is mapped over a base, so every pause and fork source of it is Layered, except a startup build's capture,
which is the base itself. A guest a pager serves (the pager is off by default, [layers.md](layers.md#the-pager)) is the one other case:
its pause or fork source is Layered too, over a hole of the guest's size that stands for the chain it was paged from. Its first
capture's given-back pages are the pager's published bitmap and its journal up to the stop's watermark, and its read record is the
pages the pager served. A resume here, or the publication, encodes its layers as one generation over that chain
([layers.md](layers.md#when-a-pager-serves)).

## Memory chains

A published checkpoint's memory is a **memory chain**: a manifest, generations base first, and the
VM state ([artifacts/formats.md](../../artifacts/formats.md#memory-chain-document)). A generation's
owned bitmap says which pages it holds; its zero bitmap which of those read as zero; each ends with
the CRC32C of its words. Its data object packs the other owned pages in page order. A reader resolves
a page from the newest generation that owns it. A restore fetches every generation's two bitmaps
before the guest's first instruction, so a fault never fetches metadata. **The remote process decodes each
generation it serves once**: its bitmaps, rank and frame index, keyed by all that the manifest says of the generation and by
the image's pages, and held while any device over it serves. So the devices of one chain, a part and the base below it, and
all checkpoints of one template share what they have in common, with the frames that a generation keeps. An open asks for the
generations that nobody holds and nobody decodes, all at once, and waits for those that another open decodes (one single
flight for each generation); it looks them up once and never on a guest's read, and what its guest gives back stays its own. A
decode that fails leaves its generations to the opens that wait, each of which decodes them with its own broker and deadline.
A device holds the generations it presents and no other. In a burst over one template the node fetches and decodes that
metadata once, not once per restore.

| Checkpoint | Chain made | Encoder | Written |
|---|---|---|---|
| A standalone image (a template's base) | At publication, or at a startup build's seal | The remote process, or the control process for a startup build | A **seed**: the empty generation of its length (every page owned as zero, one bitmap object as both its bitmaps, no data), then, where the image holds data, one generation owning the pages of the image's data extents; a seed of the empty base is the empty generation alone. Its objects are named by content, so the same file seeded on any node gives the same chain, and every seed of one length starts with the same generation |
| A layered checkpoint | At publication, before the control process orders the encode step | The control process | One generation over the chain of its lineage: each page the newest layer owns as data, and each page a layer owns as zero as given back |
| The Diff of a held handoff capture after rounds | After the stop answered, before a reader needs it | The control process ([artifacts/encode.md](../../artifacts/encode.md)) | One more generation over the parent chain (an **extension**) |
| A memory round | While the guest runs | The control process | One more generation over the round before |

An extension names its data object, frame index and bitmaps by assigned names, and hashes none of
the pages a guest wrote. A chain holds at most 64 generations. A generation that would pass it (a
checkpoint's, a round's or a stop's) takes in the chain's 32 newest, each page as the newest of them
holds it, so a chain folds once in 32 generations and its oldest, which hold a template's pages, stay
as they are. The node holds the chain whole before it encodes over it, and checks each object that it
folds against its name. Generation data is stored
as `snapshot.memory_object_compression`: `none`, `lz4`, or `zstd:1` (default) to `zstd:22`, in
ZFile frames of 64 KiB ([artifacts/formats.md](../../artifacts/formats.md#zfile)). The value is
resolved when the operation is admitted and recorded with it, so every retry and fold of one
operation encodes alike.

Evidence (sandbox-lab): historical measurement, memory codec benchmark of 2026-10-11 on a Xeon
8582C host: the 84.2 MB of packed pages of one 2 GiB guest image encoded to 18.3 MB with `zstd:1`
against 30.2 MB with `lz4`, with a median frame decode of 32.8 µs against 26.1 µs.

### Lineage

A checkpoint's row names its **lineage**: the pair of the checkpoint whose image is its base and the published chain that
realizes that image. A lineage is never a source: no restore on the node reads memory from it. It decides which chain a
layered checkpoint's publication extends.

| Checkpoint | Lineage |
|---|---|
| A startup snapshot built on this node | Itself, and the chain its build encodes its image into (a seed) |
| The capture a publication with memory makes its version's startup snapshot | As a checkpoint of the same memory: a paged guest's Diff is encoded at the seal, layers keep their lineage, and an image of its own is seeded |
| A checkpoint paged from a chain | The row's lineage where it has one; else itself and its memory chain |
| A capture whose memory is layers | The lineage of the checkpoint its guest was restored from: the layers lie over the same base |
| Any other | None |

The collector's claims hold the chain of each lineage that an artifact row or a sandbox's checkpoint names. A resume of
layers over a chain's part or device reads that chain.

**A base with no lineage** (the empty base of a booted guest, or any checkpoint whose lineage is none) gets a chain seeded
for it: the node encodes the base file as an image, a seed (the empty base's is the empty generation alone). Before it encodes
one it looks for the chain that the base file is the image of already: the chain this node made of it for the publication of the
checkpoint that owns the file, the one that checkpoint came with, or the one it was decoded from here. An image of a chain's
oldest generations alone, as the empty base of a length is of every chain of that length, is not the image of the chain. The control process keeps
each chain it found or made until no publication asked for it for an hour, keyed by the base file's identity (device, inode, size, last-write seconds and nanoseconds:
a filesystem gives a freed inode to the next file) and by what a chain over it must share (backend, snapshot format, CPU
template, page size, memory regions); guests of one size under two CPU templates share an empty base but no chain. While the
process keeps such a chain it claims the chain's document and objects against the collector, so a reclaim after an export
that ended unconfirmed leaves them; one whose objects are gone all the same is made again. Two publications over one base at once
encode it once. A restart seeds again. A layered
checkpoint is encoded once for its publication: the job's row names its chain from then on. The store is not reclaimed from
before that encode until the row stands.

The layered encode leaves out pages equal to the chain beneath for every publication class except a handoff's. Where a layer
cannot be mapped, the encoder reads it in windows of at most 4 MiB.

## Sources of a restore

One function decides what a start maps of a checkpoint's memory. It reads the checkpoint's
description once and what the node holds, and answers each way the node can serve it: mapped with no
device, and over a device. The planner offers both, mapped first:

| Checkpoint | Mapped with no device | Over a device |
|---|---|---|
| Its chain holds a remote part, over its own base | Its base and the part's filled copy | Its base and the part from its device |
| Its chain holds a remote part over a base this node holds no file of | An image here of the generations below the part, and the filled copy | That image or the device of the generations below the part, and the part from its device |
| Its chain is over the device of a whole chain | An image here of that chain | That chain's device |
| Its chain's oldest generations are a flat memory image here | The image and the filled copy of the newest generations | The image and the newest generations from a device |
| Its chain's oldest generations are a template pushed here | Not offered | The template's device and the newest generations from a part device |
| Any other with a chain of its own | The chain's flat memory image, where the node holds one | The device of the whole chain |
| Any other | Its own image, or its base and its hold's chain | Not offered |

A part whose generations hold no page of data (the guest wrote zeros only, or gave memory back) has no device to present: such a
chain is restored over the device of the whole chain.

A restore of remote memory takes the **memory device**, the one remote memory backend; a node with a [pager](layers.md#when-a-pager-serves)
and no device offers it under the same name. A restore the
device cannot take (not qualified, a guest past the mapping bound) is refused `infeasible`, to be
placed on another node. While the remote process is not serving, or the host's ublk devices are nearly
all taken, the node starts with the device withdrawn: a restore that needs it is refused as retryable, and local
images still start. What the plan chose and
is gone when the start takes it fails the start as retryable (`artifact_unavailable`).

The **mapping bound** is the largest guest whose reserved mappings, and one mapping for each block it
reports free, fit in `vm.max_map_count`. The reserved mappings are the VMM's own (1024) and two for
each run of the run cap of the guest's size. The node's sysctl sets `vm.max_map_count = 1048576`,
which holds a guest of 227 GiB at free-page blocks of 256 KiB. The control process reads the kernel's value at
its start, takes the bound and the blocks that guests report from it, and warns where the value is below the
1,048,576 of host setup or the bound below the largest size the node offers.

## Guest reclaim

| Mechanism | Applies to | Behavior |
|---|---|---|
| Free page reporting | Every guest booted cold, on by default | The balloon reports free blocks of `4096 << order` bytes (16 to 256 KiB, by the guest's size and the host's map count, [guest/boot-contract.md](../../guest/boot-contract.md#kernel-command-line)). Firecracker replaces each with anonymous zero pages (one more mapping each, which the mapping bound counts). Cloud Hypervisor drops each with `MADV_DONTNEED` on a private mapping, so the page reads its file (base, layer or device) again and no mapping is added; it punches a hole only in a shared file region. On a host whose transparent huge pages are `always`, a discard of a part of a huge page frees nothing until the host runs short, so both VMMs first split the page (`MADV_FREE`) where the range is not whole pages of 2 MiB, and Firecracker advises what it maps anew against huge pages, as the holes of the load; `machine.given_back_huge_pages` leaves both to the host. The balloon's size stays 0; no node call inflates it. A node whose memory overcommit is above 1 must keep reporting on. |
| DAMON reclaim | Every guest booted cold, on by default | The guest kernel evicts file pages untouched for its class's `reclaim_min_age_ms` (30,000 latency-sensitive, 5,000 best-effort), within a CPU and size quota. The ages are measured (M-49): a re-read 3 s after a read took 388 ms at an age of 100 ms against 92 ms at 5 s and 30 s; at 30 s the re-read stays fast to 15 s; 478 guests called 15 s apart answered their second and third rounds in 256 and 192 ms against 789 ms |
| Drop of the page cache | A pause with memory, a fork source, a publication with memory, where the request sets `drop_page_cache: true` | The agent writes `3` to `drop_caches` while the guest runs, within `reclaim.step_budget_ms`, before the stop |
| Pre-pause reclaim | A pause that keeps memory, except the stop of a handoff that took rounds | The agent runs `reclaim.steps` (`["sync"]`; none where the list is empty) in their order, each within `reclaim.step_budget_ms` (500). A step that does not end in time only leaves the capture larger; it is logged and counted. `compact_memory` is refused here: a compaction gives pages new addresses, and each it moves is one that the guest no longer shares with the others of its image. A startup build, which makes the image, may name it. What the workload stored in a live mount is written back by a step of its own, which the pause waits for ([node/mounts.md](../mounts.md#pause-and-resume)) |
| Reclaim pacing | Every guest whose DAMON reclaim runs | The agent looks every 30 s. It stops a running reclaim once the reclaim has run for at least twice its minimum age plus two looks and two looks in a row each gave back less than 8 MiB or saw less than 16 MiB of file pages. It starts one again when the guest's file pages grow 16 MiB above their lowest point since the stop: its own context, also where the kernel's module ran before. No pacing step is on a request's path ([guest/linux-agent.md](../../guest/linux-agent.md#start)) |
| CPUs' free lists | Every Linux guest, every `machine.trim_free_lists_secs` (10) | The agent gives back what the kernel keeps on each CPU's list of free pages, which free page reporting does not see, while the guest rests ([guest/linux-agent.md](../../guest/linux-agent.md#a-resting-guest)) |
| Caches at rest | A sandbox whose create asks for `idle_reclaim` | The agent drops the names and the file pages that the kernel cached since the guest was told, once the workload rested for long enough and they grew far enough. The setting is in the row, so a resume, a rollback and a fork's child are told it again; a restore for a sandbox that does not ask says "never", because the restored memory may hold another sandbox's ask |
| Reclaim stop | Every startup build | The last reclaim step of every startup build is `stop_reclaim`: the agent stops the reclaim, records the file pages at the stop as its floor, and holds the reclaim stopped until the next reseed. A guest restored from the snapshot starts its reclaim only when its own file pages grow 16 MiB above that floor, so no restored guest faults in the reclaim's own metadata. A stop that fails, overruns `template.startup_reclaim.step_budget_ms`, or meets an agent that does not know the step fails the build; a guest with no reclaim answers `unsupported`, which passes |
| Startup shed | A startup build whose template names startup reclaim steps | The control process sends the steps followed by `stop_reclaim` in one request; with no steps (the default) it sends `stop_reclaim` alone. The agent runs the steps (each within `template.startup_reclaim.step_budget_ms`, 5,000), then the backend sheds: Firecracker runs one free page hinting run within `hinting_bound_ms` (10,000; about 200 ms for a 1 GiB guest): `PATCH /balloon/hinting/start` with `{"acknowledge_on_stop": true}`, then `GET /balloon/hinting/status` every 5 ms until `host_cmd` reads done (1); past the bound, `PATCH /balloon/hinting/stop` and the shed fails; Cloud Hypervisor has no hinting and waits until the VMM's anonymous memory holds within 2 MiB for 5 s (polled every 50 ms; two 2 s reporting delays and 1 s), and a shed past its bound answers `not_applied`. Free blocks below the reporting order stay |

Evidence (sandbox-lab): historical measurement M-276: guests restored from one startup snapshot
reported about 2.2 GiB of their 4 GiB free in their first seconds, 613 replacement mappings each; neither
reporting off nor a longer wait in the build made a create faster or a guest denser. Free page reporting
stays on.

Evidence (sandbox-lab): historical measurement recorded with the decision on the page cache drop,
on Firecracker and Cloud Hypervisor: free page reporting gave the freed pages back 3.0 to 5.7 s after
the stop, so a drop spared no byte of the capture, and each guest restored from it copied the files
it read. This is why `drop_page_cache` defaults to false.

## Host memory

The control process samples `MemTotal` and `MemAvailable` every second. Admission's last-resort
refusal and the node's reported memory pressure read the sample
([node/admission-and-capacity.md](../admission-and-capacity.md#host-pressure)). **Memory pressure
never pauses or touches a running sandbox**: the node reports it, and placement steers away. A memory
device's page cache is charged to the remote process's cgroup when the prefault reads it first.

## Pages

| Page | Holds |
|---|---|
| [layers.md](layers.md) | The files of a layered guest, parts, the run table format, mapping in pieces, the base-file lock, flat memory images, filled parts, the memory device as a source, the pager, settled forms |
| [capture.md](capture.md) | The paused capture step by step, pagemap and the dirty log, the device dirty record, memory rounds, the cut boundary, consistency, the page cache policy, the run cap and joins, what a failed capture leaves |

## Invariants

1. A memory fault ends with the page installed or with the backing ended: no fallback route, no
zero page, no second deadline.

2. A discarded page reads as zero and never falls through to an older generation or the base.

3. No vCPU starts before the memory a restore maps is in place: its layers lent, its device present.

4. A chain loaded for a restore must name the checkpoint it realizes.

5. A flat memory image is a serving form, never lineage; its removal invalidates nothing.

6. A lease and an eviction of one flat memory image never both succeed. An image whose file is gone is a miss: the offer and the lease
forget it, and the restore plans as if the node never held it. An eviction passes over an image that allocates no block (the empty base
every layered checkpoint links): removing it frees nothing and costs the next restore its base.

7. One operation encodes all its memory under one compression.

8. Nothing writes a base image or a sealed layer.

9. A restore never waits for background work: run caps are applied at capture time.
