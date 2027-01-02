# Capture

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | How a capture finds and writes a guest's pages: the paused capture step by step, first and later captures (pagemap and the dirty log), the device dirty record, memory rounds while the vCPUs run, the cut that sets the next boundary, consistency of disk, device and memory, the page cache policy, the run cap and joins, the seal of a memory layer, and what a failed capture leaves |
| Owner area | memory |
| Depends on | [node/memory/README.md](README.md), [node/memory/layers.md](layers.md), [node/disks/chains.md](../disks/chains.md#cut), [vmm/firecracker.md](../../vmm/firecracker.md#dirty-page-rounds), [lifecycle/snapshot-fork.md](../../lifecycle/snapshot-fork.md#capture-failure) |

## Capture modes

`snapshot.mode` sets one mode for every capture on a node:

| Mode | How written pages are found | Refused when |
|---|---|---|
| `soft-dirty` (default) | KVM's dirty log, or the VMM's pagemap for a VM restored from a file ([First and later captures](#first-and-later-captures)). The name is the setting's; the mode never reads `/proc` soft-dirty bits, which miss the writes `io_uring` makes through pinned pages | The VM was not booted with tracking |
| `anon` | The VMM scans its resident private pages | Any swap is active, before or after the dump |
| `full` | Every page is dumped | On Firecracker always (a checkpoint keeps only the pages written over its base); Cloud Hypervisor only |

The node never changes the mode of a capture. A capture that its mode cannot produce is refused
before the guest stops, with a reason that names the setting to change.

## The paused capture

A pause, a fork source and a publication with memory do these steps:

1. Have the guest trim its disks while it runs, with no sandbox lock held, within `reclaim.trim_budget_ms` (1000).
Every capture of a running guest asks for this, the node's own pauses, a move and a root-disk checkpoint too; one that
comes while the guest trims for another takes that trim for its own. A trim that fails never fails its capture, and a
repeated request asks for none. A template publication asks for a round: every free extent once, however small, in
turns of that budget, for at most 60 s. Where the request sets `drop_page_cache: true`, have it drop its clean page
cache, still with no lock held. For a pause, run the pre-pause reclaim steps; the stop of a handoff that took rounds
runs none.

2. Give back the memory rounds taken of the VM, so the capture holds every page written since its
base; a handoff's held capture keeps them ([Rounds](#rounds)).

3. Start a bounded write-back of the guest's file disks while the guest runs; a held capture, which
takes its disks by links, writes back none.

4. Under `vmm.capture_writes = buffered`, raise the VMM cgroup's `memory.max` by the guest's memory.
**Pause the vCPUs.**

5. For a layered guest, make the writer of its next layer, unless a failed capture left one.

6. Ask the VMM for the snapshot without file sync. For a layered guest, the request names the writer
and the writer's payload offset; under `capture_writes = direct` (default) the VMM writes the
memory with `O_DIRECT`, at most 16 MiB a write, so the cgroup holds no page cache of the capture.
Measured (M-56), 256 MiB held to its memory plus 128 MiB: direct 70 to 77 ms, the page cache with room 72 ms, without
room 451 to 457 ms; on a disk throttled to 150 MiB/s the buffered capture was killed for memory and the direct one
took 1.6 s. Its cost: a fork child's first restore reads the new layer from disk (0.5 to 0.6 s for 256 MiB against
4 ms cached), and on a slow disk the stop lasts as long as the disk takes.
The VMM writes the pages before it answers. **Each written run is one seek and one synchronous
direct write inside the stop**: about 10.1 us plus 0.277 ms a MiB, about 15 us a run at 64 GiB,
so 96,764 runs held the stop 1.5 s (M-30). The run cap bounds the seal after the stop, not the
stop itself.

7. Read, from the paused VMM's mappings, the ranges a mapped guest gave back, and the ranges that no
file of a layered guest's chain maps ([Given-back ranges](#given-back-ranges)).

8. Take the disk cut ([node/disks/chains.md](../disks/chains.md#cut)): a seal for a capture that
ends the guest, a cut for one after which the guest runs on.

9. For a guest that runs on: start the dirty log while still paused ([Start the dirty log after the first capture](#start-the-dirty-log-after-the-first-capture)),
then **resume the vCPUs**. Under `buffered`, write the memory file back and give the cgroup its
limit back.

10. Build the memory: plan, copy, mark and seal the layer ([The seal of a memory layer](#the-seal-of-a-memory-layer)),
and hold its chain; or keep a Diff, which is encoded over its chain after the answer.

The **stop** is steps 4 to 9. Everything that can run while the guest runs runs before step 4 or
after step 9. A capture takes no page out of the VM's own files: a layered guest's pages stay in its writer until a
published snapshot holds them, so no capture settles pages an earlier one took. No step slows the guest: there is no CPU throttle and no auto-converge.

## Consistency of disk, device and memory

Steps 8 to 10 run inside one pause of the vCPUs. The VMM's snapshot writes the device state after
the device queues are quiesced (each drive settled within its drain bound, each completion published
to the used ring), so the device state, the memory and the disk cut describe one instant: no request
the snapshot records as in flight is missing from the disk, and no completed write is missing from the
memory's view of the used ring.

## First and later captures

| Guest | Before its first capture | At a capture after which it runs on | Later captures |
|---|---|---|---|
| Restored from a file (image, base, layers) | Its memory is mapped privately, so each page it wrote is a private copy. Its slots log nothing, so KVM maps it in huge pages where the host does. | The node records `written_pages = dirty_log` first, then asks the VMM to start its dirty log while the guest is still stopped | The pages the dirty log holds, plus the device dirty record, since the capture before |
| Booted cold | Anonymous memory; a page it only read is the zero page | As above | As above |

A first capture of a VM on pagemap finds its written pages with **`PAGEMAP_SCAN`** on the VMM's
`/proc/<pid>/pagemap`, which the driver opens with `CAP_SYS_ADMIN` lowered and passes to the VMM
before its load (a VMM's filesystem ruleset reaches no `/proc`, and such a descriptor shows no page
frame number). The scan takes pages present or swapped that are neither file pages nor the zero page.
It needs Linux 6.7 or later (measured against the dirty log, M-57: a restore's wait for its agent 3.83 to 3.08 ms, EPT
violations 1,779 to 1,175). `vmm.firecracker.written_pages = auto` proves it at start and keeps every
VM on the dirty log where the proof fails; `pagemap` refuses such a node; `dirty-log` never uses it.

### Start the dirty log after the first capture

Nothing clears the pagemap set, so a VM that runs on after a capture moves to the dirty log. The switch runs only when the
capture succeeded, the guest runs on after it, the VM takes its written pages from pagemap, and its memory is layered or
booted. It runs inside the pause, right after the snapshot took every page the pagemap holds: the node first writes
`written_pages = dirty_log` in the owner manifest, then asks the VMM. KVM maps the guest in 4 KiB pages
from then on, a cost only a guest captured and run on pays. Measured (M-98): without the switch and the running rebase each stop of a guest that runs on took 427 and
647 ms and a layer held 1,332 MiB; with both, 53 and 55 ms and about 45 MiB. The switch is all or nothing: a refusal keeps the VM on pagemap, the record goes back to
it, and the next capture tries again. A request whose answer never came leaves the record on the
log, and the next capture takes the pagemap's superset with no range given back. **The record of the
source commits last**: the node writes `written_pages` in the owner manifest before it asks, so a
switch that succeeded and a scan that failed after it never lose pages from later captures.

**Pager-installed pages and private-write inference.** A page that a pager installs with
`UFFDIO_COPY` is a private anonymous page, exactly like a page the guest wrote, and the pager's
served record holds every page it served, read or written. So a pager-served guest **keeps KVM's
dirty log for every capture**: neither pagemap nor the served record can tell a page the guest read
from one it wrote. The served record is only the read hint of the next restore. The same holds for a memory device mapped privately: a
page filled from the device's page cache is a file page, but a page the VMM replaced for a reported
free block is anonymous zero, so the capture takes given-back ranges from the VMM's mappings, never
from pagemap alone.

## The device dirty record

Devices write guest memory too: a block read fills guest buffers, a vsock or net receive writes
them. The VMM keeps a dirty bitmap per memory slot that devices mark. Queue workers mark it from
their own threads. A harvest first makes each device commit to that record the used-ring pages it noted, then **takes and clears it
atomically, one 64-bit word at a time**
(`swap(0)` of each word), and joins the words per slot with KVM's dirty log. It never scans the
record and clears it afterwards: a mark between the scan and the clear would be lost. A test runs
concurrent producers against the harvest and checks that no mark is lost.

## Rounds

A **round** harvests the pages a running guest wrote since the round before, with the vCPUs running.
The VMM offers two calls ([vmm/firecracker.md](../../vmm/firecracker.md#dirty-page-rounds)):

| Call | Effect |
|---|---|
| Harvest | Takes and clears the set of pages the guest and the VMM's devices wrote, and writes it into a file the node made for the VMM's account in the VM's run directory |
| Give back | Adds a set back into the VMM's record |

A round, step by step:

1. Refuse a node whose start-up probe did not prove the harvest, and a VM that tracks no pages.

2. Lend the VMM a fresh directory `<run dir>/round-set/` holding the pre-created file `set`
([vmm/firecracker.md](../../vmm/firecracker.md#dirty-page-rounds)); the harvest first commits the
used-ring pages the devices wrote into the record, then takes the record. Move the set into the
VM's journal (`<run dir>/rounds/NNNNNNNN.set`) by rename before any page is read. The journal is
the node's alone. An adoption keeps a whole set that a dead control process left in `round-set/`.

3. Copy each page of the set from the VMM's memory into the round's file with `process_vm_readv`,
while the guest runs, in batches of at most 8 MiB and at most 1,024 runs (design goals, not
measured). A short read falls back to one page at a time; a page that faults (the guest gave it
back) is counted unreadable and left out. A page the guest writes during the copy is in the next
set. The control process holds `CAP_SYS_PTRACE` to read a VMM that runs under another account.

4. A VM on pagemap moves to the dirty log before its first harvest.

5. Encode the round as one more generation of a chain named for the handoff's checkpoint, over the
round before. The first round lies over [the whole memory the guest was restored
from](#what-the-first-round-lies-over), or over the chain of no page written for a booted guest.

The VM's local history is its writer, the VMM's record and the journal together. Every capture
except a handoff's held one gives the journal back first. A journal the node cannot read counts as one
it cannot give back, never as an empty one.

A **harvest that times out stays indeterminate.** The node keeps `round-set/` and its file, takes no later round, and ends
the rounds as failed ([When rounds stop](#when-rounds-stop)). The directory has one name per VM; "fresh" means the node removes it and
makes it empty for each request, and it does so only after it **settles** the request before. Before every later exchange of
the VM's dirty record (a harvest, a give back, a capture, an adoption), the node sends the VMM one request it answers at once
and waits for it for at most the snapshot request bound (120 s). The VMM answers its API one request at a time, so an answer
proves the harvest ended: a file that decodes whole becomes the next set of the journal, by rename; any other file means the
VMM took nothing. Then the node removes the directory. A settle with no answer refuses the exchange as indeterminate: the VM
runs on, a capture of it is refused before it pauses the guest, and the next exchange settles again. The node never reports an
unsettled harvest as not applied, and a give back settles first like every other exchange
([D-56](../../decisions/register.md#deviations-from-sandbox-lab)).

### What the first round lies over

A harvest names the pages the VMM wrote. It never names a page the VMM maps from a file, and a layered
VM maps the pages of its local layers from their files. So the first round lies over a chain that holds
those layers too; over any other chain the target would run with older bytes in their pages, and no
check would see it. The node takes the first of these that its publication store holds whole, with
room for a round and the stop:

| Chain | When |
|---|---|
| The chain the checkpoint's record names | An encode installed it |
| The chain the checkpoint's publication encoded | Whatever became of the publication since: an acknowledged one keeps its files until they are reclaimed |
| The chain the served closure names | The checkpoint is that closure, fetched and served as it is |
| The checkpoint's memory layers, encoded now as one generation over the served chain | The checkpoint is a capture of a run that stood on a served closure, whose record it carries |

The encode in the last row runs before the first round, with the guest running. A guest with none of
these takes no round, and the stop captures every page.

### When rounds stop

| Reason | Condition |
|---|---|
| `converged` | The last round copied `round_residual_mib` or less, the blocks of the root that its cut sealed among them, and took `round_residual_ms` or less from the start of its copy to the end of its target's fetch |
| `most_rounds` | `rounds` rounds were taken |
| `out_of_time` | The next round, if it takes as long as the last, ends after `rounds_secs`. After a round that the target did not take: if its copy alone takes as long as the last one's |
| `deepest` | The root's chain has no room for another cut beside the stop's seal. The memory chain never ends the rounds: a round that would pass its 64 generations folds the newest of them ([README.md](README.md)) |
| `stalled` | With at least three rounds taken, each of the last two copied more than 90 percent of the round before (90 is a design goal, not measured) |

Only `converged` is convergence. After any other end, the plan's `on_timeout` decides
([lifecycle/migration.md](../../lifecycle/migration.md#4-rounds-while-the-guest-runs)). A round that the target did not take
stays in the chain, and is neither `converged` nor `stalled`; if the last round is one that the target refused, the move fails before the
stop. A round that the source cannot take or encode gives the journal back: the move fails before the stop where
`on_timeout` is `abort`, and else the stop captures every page as if no round ran.

### The stop after rounds

The held capture is the rest of the rounds: with the guest stopped, the driver takes the last set into
a Diff file, and the VMM merges its own diff into the same file. The seal encodes the file over the
rounds' chain as a pending encode. The rounds' record must name the checkpoint and that count of
rounds, or the seal refuses the capture: a seal over another chain would lose pages. The encode finds
the scattered pages through the filesystem's extent map, many runs to a call, and reads them through
a read-only mapping of the file:

1. `FS_IOC_FIEMAP` (`0xc020660b`) returns up to 256 extents a call, without `FIEMAP_FLAG_SYNC`. The Diff file was made
sparse, at the image's length; the VMM writes its own diff with `O_DIRECT`, but the driver wrote the last set through the
page cache, and a page-cache write over an unwritten extent does not show in the extent map until written back.

2. So an extent flagged `FIEMAP_EXTENT_UNWRITTEN` (`0x800`) is resolved with `SEEK_DATA` and `SEEK_HOLE`, which do see the
page cache. A filesystem that answers `EOPNOTSUPP` or `ENOTTY` to the map is walked with the seeks alone.

3. A data range that does not start and end on a page boundary refuses the Diff: a VMM writes whole pages.

4. Where the file cannot be mapped, the encode reads the owned runs at most 4 MiB a read.

Without step 2 a handoff's stop would lose the last set's pages.

The Diff is whole only over that chain. A restore of the checkpoint on its source, which is the last attempt
of a handoff whose targets failed, maps a flat image of the chain the publication sealed: the rounds' generations
with the Diff as the newest. Where the node holds no such image, the restore is refused `artifact_unavailable`
before anything is admitted or a VMM is taken, and the chain is wanted by the flat build. A restore never maps the
Diff file as an image or as a base. An archived restore that fails before its run starts leaves the row ended but
not ended here, so the sandbox stays archived on the checkpoint.

## Given-back ranges

A guest whose memory Firecracker maps privately from files gives pages back through free page reporting, and the VMM maps
anonymous zero pages over each such range, because dropping them would fault the file's bytes in again. For a layered guest
the only record of what it gave back is the mapping itself. The driver reads it only while the VM is paused, right after the
snapshot, and only where the VM takes its written pages from pagemap:

1. Parse `/proc/<pid>/maps` and match each line by device (major:minor, in hex) and inode, never by path, against: the base
(shift 0); each local layer, found by its name in the VM's directory (shift: the layer's payload offset); and each remote
part's device node (a file offset maps to an image offset through the part's packed ranges).

2. A matched mapping of file bytes `[start, end)` covers image bytes `[start − shift, end − shift)`. Every range of
`[0, image bytes)` no line covers is unmapped. If the VMM maps nothing of a base that holds data, the read is refused.

3. Given back = unmapped − written. A range the guest wrote again after giving it back is in the snapshot's layer, which
the checkpoint takes over the zero.

A guest that a [pager](layers.md#the-pager) serves maps no file, and its pager records what it gave back. The driver asks for that
record with the guest stopped and before it writes anything, and only at the first capture of a run: from the second on a
page that the guest wrote after it gave it back is in an earlier layer, which the record cannot tell. What is then in the
checkpoint of a page that the guest gave back later is its older content, and the guest holds it free.

Because layers are found by name, no fold in place may run while the VM takes its written pages from pagemap. On Cloud
Hypervisor a reported block is dropped with `MADV_DONTNEED` on its private mapping, so the page reads the file again and no
mapping is added; only a shared file region is punched ([README.md](README.md#guest-reclaim)).

## The cut that sets the next boundary

A capture after which the guest runs on sets the **next dirty boundary** inside its pause: the dirty
log is started (or cleared by the harvest the VMM's snapshot makes) at the instant the disk cut and
the memory write describe. So the next capture's pages are exactly those written after this
checkpoint, and the next disk delta exactly the blocks written after this cut.

## Page cache policy

A capture's request says whether its guest drops its clean page cache first:
`drop_page_cache`, default **false**. With `true`, the agent drops the cache while the guest runs,
before the stop. The default keeps the cache because a drop does not shrink the capture (free page
reporting gives the freed pages back seconds after the stop) and costs each restored guest a reread of
the files it uses ([node/memory/README.md](README.md#guest-reclaim)).

## Run cap and joins

The **run cap** of a memory of `bytes` bytes is `max(1024, bytes / 4 MiB)` runs, a function of the size
alone that every node derives alike: 1,024 up to 4 GiB of guest memory, 256 runs a GiB above. A run
costs a restore two mappings and about 3.5 µs, so the cap holds a restore to about 0.9 ms more per GiB
of its guest (design goal, not measured beyond measurement M-3).

The seal applies the cap **at capture time**, so a restore never waits for background work:

1. Plan the runs of the new layer over the chain below the writer, at most the run cap, by the
[run plan](#the-run-plan) below. Each merge of two runs costs the pages it copies into the layer, and a covered page
that reads as zero costs the same; no bound limits covered zero pages.

2. Below the cap, also make each merge that costs at most 4 pages (the join bound), cheapest
first, **except in a held capture** (join 0), whose seal is a handoff's stop, and over a memory device (join 0),
which may have to fetch the pages between two runs while the guest is stopped. No VMM joins a gap inside the
stop.

   **A base that a device serves counts as data everywhere**, and the pages that a merge needs of it are read from the device, which
stays until the seal ends. A page the device does not give fails the capture: a pause is taken back and the guest runs on. Where the
device is gone (a seal that a restart of the node repeats for a VMM that ended), the layer is sealed with the runs it has, and
the guest's next capture brings the chain below the cap.

3. A publication of the layered checkpoint keeps the runs the seal planned. Its generation may leave
out a page equal to the chain beneath only before the first page of a run that stays and after the
last one; a page between two kept pages is stored even where it equals the page beneath. A restore
of the published part maps each run as one piece, so a page left out inside a run would split it:
317 pieces of the base instead of 186 in the measured template, and possibly more runs than the cap
allows ([artifacts/encode.md](../../artifacts/encode.md#what-is-encoded-and-when)).

Evidence (sandbox-lab): historical measurements M-4 and M-7 of [provenance.md](../../provenance.md#measurements):
at 64 GiB with scattered writes, a cap of 1,024 made a pause copy 25.0 GiB and a restore take 37 ms,
while 16,384 copied 0.39 GiB and restored in 93 ms; joins of 4 pages took an idle guest from 527 to
296 runs for 1.9 MiB more.

### The run plan

The plan works on the whole chain, not only the new layer: the runs of lower layers count toward the cap.

1. **Classify each page** by its owner: the base, lower layer k, zero, the writer (written since the restore), given back
(over a layer), given back over base data, or covered. A given-back page that already reads as zero below (a base hole or
a lower layer's zero) stays as it is.

2. **Spans.** Consecutive pages of one owner form a span; the spans the restore would map count as runs.

3. **Leave given-back ranges to the base first.** Where the count is above the cap, hand the smallest spans made only of
pages given back over base data back to the base, at no cost, at most (count − cap) of them.

4. **Merge the cheapest pair, greedily.** The cost of merging a span with the next is the base pages with data in the gap,
plus the holes in the gap, plus the lower-layer pages and the zero pages of both spans. Two zero spans that are not the
writer's, over a gap with no base data, merge at cost 0 and stay a zero run; any other merge makes the merged span the
writer's. A lazy min-heap holds one entry per span with a version stamp: a merge changes the cost of the merged span
and of the span to its left, gives both a new version and a new entry, and a popped entry whose version is stale is
skipped. Merge while the count is above the cap, then go on while the cheapest cost is at most the join (4, or 0 in a
held capture). Taking the cheapest first is optimal: each merge removes exactly one run, and its cost depends on no
other merge.

5. **Fill the writer's spans.** Inside a span the writer now owns, the seal copies each lower-layer page from its layer
and each base page with data from the base, and marks every other page owned zero. The zero marks are the given-back,
given-back-over-base and covered pages.

A node of an older build refuses a chain past 1,024 runs, so a cell upgrades every node before it
takes guests above 4 GiB past that count ([operations/upgrades.md](../../operations/upgrades.md)).

## The seal of a memory layer

After the VMM wrote the writer:

1. Plan the runs ([Run cap and joins](#run-cap-and-joins)).

2. Copy into the writer the pages its merges need, from the base or a lower layer, through `splice`
or a buffer, never sharing the base's extents; from a part's device, read and write.

3. Mark as owned zero the zero pages the merges cover, and each range the guest gave back since its
restore and did not write since. The mark punches nothing: the seal rebuilds the map, and a page whose payload the writer holds stays data
(a page the guest gave back holds nothing the guest relies on, and it is the same guest's), so a zero mark holds only where the payload is a hole. A pause marks given-back ranges only where the VMM found written
pages by pagemap: the dirty log clears what each capture took, so a range unmapped then may hold
pages of an earlier layer.

4. Seal the writer with its zero marks under one lock. A seal of a writer no engine holds asks for its
lock again for up to 1 s before it refuses the writer as held (a descriptor can stay open in a
forked child, and the kernel drops an ended ring's references on its own time).

5. Link the chain into the hold, and write there the chain's index and its run table.

A capture whose run table would pass the cap fails, and the guest runs on.

## What a failed capture leaves

| Failure | State | Settlement |
|---|---|---|
| Before the pause | Nothing changed | The guest runs on; egress and mounts are restored |
| The VMM's snapshot call | Per the capture failure table ([lifecycle/snapshot-fork.md](../../lifecycle/snapshot-fork.md#capture-failure)) | — |
| After the VMM wrote the writer, before the seal | The writer stays the VM's, unsealed, with the pages | The next capture writes into it again; no record of them is kept apart |
| The control process dies between the VMM's write and the checkpoint's publication | The writer holds the pages | Recovery runs the pause or the fork source again under the same operation, which finds the pages in the writer |
| The read-record retrieval of a served guest fails after the capture | The capture is whole | The checkpoint is sealed without a read record; the next restore plays back the order of the chain under it, where that has one |
| A hook fails after the capture (`after_restore` of the source) | The checkpoint is sealed | The source's failure is reported; the checkpoint stands |
| The disk seal fails after the memory write | A disk may be sealed, and the memory writer holds the capture's pages | The driver moves each sealed disk to a new writer over its seal and gives the pages back, then runs the guest: `still_running`. A guest that cannot be given back is not run: `indeterminate` |
| The pager's record of given-back pages cannot be read | The VMM wrote nothing | The capture fails `still_running`: the guest runs on, and the checkpoint's files are removed |
| A step that plans or prepares the seal fails | Nothing sealed | The seal fails as a failed preparation ([lifecycle/snapshot-fork.md](../../lifecycle/snapshot-fork.md#capture-failure)); the operation ends `failed`, the guest runs on, and the checkpoint's files are removed |
| The run table would pass the cap | Nothing sealed | The capture fails; the guest runs on |
| A capture finds the pages its VM wrote since its base nowhere | Nothing sealed | Refused `not_applied`; every later capture of the VM is refused the same way |

A capture takes no page out of the VM's own files before its checkpoint is published, so no failure
loses a page the guest wrote.
