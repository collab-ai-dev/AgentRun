# Disk chains: seal, cut, holds, folds and rebase

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | Chain directories, the seal of a writer, the cut of a running or paused disk and its bounded drain, holds and pins, chain indexes, folds, the rebase of a running chain, the depth limit, recovery of an interrupted writer, seal, cut or fold, and release |
| Owner area | storage |
| Depends on | [node/disks/format.md](format.md), [node/disks/operations.md](operations.md), [node/disks/roots.md](roots.md), [lifecycle/pause-resume.md](../../lifecycle/pause-resume.md) |

## A chain

A **disk chain** is an immutable base (a raw file or a read-only device descriptor), zero to
`MAX_LAYERS - 1` (31) sealed deltas over it, and one writer at the top: **`MAX_LAYERS` (32) counts the writer**,
so a writer and its sealed deltas are at most 32 layers over the base. Each delta names its parent by a
file name that resolves in the writer's directory. A reader walks the chain by those names alone.

### Sealed means immutable

A sealed delta never changes, and is never unsealed while another chain links it. A held VM that
runs again keeps its sealed writer only when no other chain links it; **otherwise it is refused** (`not_applied`,
checked while the guest is still stopped, since a guest that runs writes them), the hold and with it the checkpoint stay
whole, and the checkpoint restores the guest instead. A held VM also gives back its journal and its capture's pages before
it runs; one that cannot take them back ends, and its checkpoint restores it. A fold never rewrites a delta: it writes a new file. Nothing rewrites a file
that a running process reads.

## Chain directories

No registry names a sealed delta and nothing counts its holders: a delta lives while a chain
directory links it, and the filesystem frees it with its last link. Every name below is under one
delta root ([roots.md](roots.md#data-directories)):

| Directory | Holds |
|---|---|
| `vms/<backend id>/` | One VM's chain directory: its writers, its bases' names, a link of each sealed delta of its chains, their indexes and folds |
| `holds/<name>/` | A hold: a link of each sealed delta of one checkpoint's chains, the device record a chain stands on, and `.owner`, a symlink to the checkpoint's directory |
| `pins/<name>/` | A pin: the chain of one cut, which a publication reads while the cut's VM may end; `.owner`, a symlink to the publication's directory |
| `merging/` | A fold while it is written, and the directory in which the resume of an archive stages its import |
| `versions/<sandbox>/` | The store of one sandbox's disk versions: links of the sealed deltas its versions stand on, and their records ([versions.md](versions.md#the-version-store)) |
| `imports/<import>/` | A disk version that came from the origin or from another data directory: one sealed file, its index and its base by a link ([versions.md](versions.md#a-start-where-the-files-are-not)) |
| `retained-bases/<pin>/` of the base's data directory | The file bases that the pin retains: a hard link where the base is on that filesystem, else a copy of the base's data and holes ([roots.md](roots.md#copies-across-disks)); the pin holds a symlink to each, made first, and the directory goes with the pin, at its release or at the next start |

A hold's name is its checkpoint directory's name, or a cut's name. A sealed delta is `<hold>.d<i>.cow`; a second sealing attempt of
one capture is `<hold>.d<i>.<attempt>.cow`, and a memory layer `<hold>.m.cow` or `<hold>.m.<attempt>.cow`. A writer generation `<g>` is
one more than the largest generation that has a name in the VM's directory. The generations have gaps: a cut removes the name of the
writer that it sealed, so the newest writer is the one of the largest generation and not the last of an unbroken count.

The delta root and `vms/` are mode `0711`, mended at each open: a VMM passes through them to its own directory and lists none. Only the node lists or passes through `holds/`, `pins/`, `merging/`, `versions/` and `imports/` (mode `0700`).
No chain directory changes under a reader's feet, so none takes a lock: a VM's directory gains names while its VMM runs (the deltas its
captures seal, their indexes and folds) and loses a name only in two ways: an index that the next one replaces, or a delta that a fold replaced
(the rebase below), removed only after the index naming the fold is written. The VMM opens only the files its current index names and never lists
the directory. A hold
never changes after its capture publishes it. A pin never changes.

Names in a VM's directory:

| Name | What it is |
|---|---|
| `drive-<i>.cow`, `drive-<i>.<g>.cow` | A writer of drive `i`, owned by the VMM's account, mode `0600`. A cut that stood removes the sealed writer's name: the sealed file keeps the one name that its child names it by, so that a fold which replaces it frees its blocks while the VM runs. A VM's description names its drive by `drive-<i>.cow`; once a cut has taken that name from the first writer it is a **symlink** to the writer that the guest writes, pointed again at each cut. A writer that a pause sealed where it is keeps its name |
| `drive-<i>.base` | The immutable base. A base a store holds (the tools store, the decoded store, or a link of one of their files) is a **symlink** to the store's file; a base that is a link of a store's file is found by matching its (device, inode) against the regular files, not starting with `.`, at the top of each store, from a scan cached for at most 1 s and checked again before use; any other raw base is hard-linked once into the run directory and reached by a symlink to that link; a device base is its descriptor. A hard link each restore serialized a burst of 1,000 distinct flat restores on the directory's inode lock: p50 / p99 3,938 / 8,077 ms against 282 / 1,757 ms with the symlink (M-88) |
| `versioned.base` | The base of the data disk that keeps versions, in every VM and whatever the number of its drive: a sealed file names its parent for good, so a name made of the number would give a clone that has the disk at another place another drive's base. A layout over a chain accepts this name or the numbered name of its own drive, and every place that finds a drive's base reads the name from the chain |
| `versioned-root.base` | The base of a root that keeps versions, by the same rule. A name of its own, since a VM may have both disks in one directory |
| `<device alias>` | A block device node of the exact read-only device incarnation a descriptor names, owned by root, readable by the VMM group (`0440`) |
| `<checkpoint>.d<i>.cow` | A sealed delta, under the name its child names it by |
| `<name>.index` | The chain index of the sealed delta `<name>` |
| `drive-<i>.fold.<name>` | A fold that a hold made of `<name>` and the deltas below it, which the VM's next capture links in their place |
| `replaced/<cut>/<inode>` | One more name for each file that a name of this directory gave up to a fold of the sandbox's version store, kept under the head of the newest cut of that time and removed after the next cut ([versions.md](versions.md#folds)) |
| `capture/` | Where a VMM reaches a capture's files: a Cloud Hypervisor VMM makes them there, a Firecracker VMM writes the ones the node linked in; user 0's (`0700`) but while a capture's request runs ([vmm/jail.md](../../vmm/jail.md#run-directory)) |
| `restore.vmstate`, `restore.memory` | A Firecracker restore's links of its checkpoint's state file and of a memory image that is not layered, only while `PUT /snapshot/load` runs |

## Seal of a paused disk

A capture that ends or pauses the guest seals each writable disk:

1. The node names the drive's writer in a drive update ([vmm/firecracker.md](../../vmm/firecracker.md#local-cow-engine)).
The engine seals the writer where it is: it writes each map page the writer changed, from the map
it holds, coalesced into runs of at most 256 pages (1 MiB) per write; then the map CRC table;
then the header with `sealed = 1` and its CRC, each through its ring with a wait. Nothing scans
the payload. There is no sync. A request the drive still holds refuses the seal.

2. The node gives the sealed writer mode `0440` and the group every VMM reads.

3. It links the writer as `<checkpoint>.d<i>.cow`, and each sealed delta below it, into the
checkpoint's hold, whose `.owner` names the checkpoint directory.

4. It links the base into the checkpoint directory as `drive-<i>.img`, keeping the base's mode.

5. Before the VM is ended, it folds the hold as the tiers say ([Fold](#fold)) and writes the chain's
index into the hold. The VM is ended only once every writable disk has its links in the hold: a hold that lacks
one of them is refused, and the guest runs on.

### Off a seal

A VM stays paused over its sealed writers until its checkpoint is recorded. Where it runs on instead (the checkpoint could not be
retained or recorded, a running handoff rolled back, or a node that died left the guest stopped in a capture), each drive **moves
off its seal** before the guest runs. The sealed file gets the name `<checkpoint>.d<i>.<attempt>.cow`, attempts counted from 1, a new
writer is created over it and the VMM is told to serve it, as in a cut. An engine never writes into a file after it sealed it: a hold
may link that file. A drive whose writer is still open is left as it is. The move takes one layer of the chain, which a restore
leaves room for ([Depth limit](#depth-limit)). A drive that cannot be moved keeps the guest paused, because it would write into a sealed file or fail its writes.

A sealed writer that no engine holds and no other chain links may be **unsealed** instead: the header is written with `sealed = 0` and
its CRC, and the map CRC table is zeroed; the complete map stays, which is a valid writer's map.

**The node takes the writer's lock** (`flock`, exclusive) before it seals, folds or writes to a writer no engine
holds (each step of an import opens its delta anew), retrying for at most 1 s, backing off from 100 us to 10 ms: `io_uring` drops its file references
only after its last completion, and a child forked between `open` and `exec` holds the descriptor until it
executes, so a lock taken at once right after a VMM exits can still be held. A switch locks the child
writer when it opens it, so two engines never write one delta.

## Cut

A **cut** seals a disk's writer and switches the guest to a new writer over it. It is what a
capture after which the guest runs on does (a snapshot, a fork source, a protection round, a memory
round of a running handoff):

1. The node checks that the chain has room for one more sealed delta ([Depth limit](#depth-limit)).
No room refuses the cut before the guest is touched.

2. The node links the writer under its sealed name in the VM's directory, creates the child writer
over it (an empty delta whose parent is the writer's sealed name, owned by the VMM's account),
and points the drive's symlink at the child.

3. It sends one drive update naming the child. The VMM settles the drive ([Bounded drain](#bounded-drain)),
then the engine seals the writer and serves the child in the same call. The engine checks the
child: an unsealed delta over the writer, of the same size, with no data, with an `O_DIRECT`
descriptor exactly when its payload is direct. New guest requests wait in the available ring
while the update runs and are served from the child once the event loop resumes. A cut whose memory
or running guest the capture keeps (a snapshot, a fork source, a protection round, a handoff round) never pauses or
freezes the guest for the disk; a cut that a reader of the guest's filesystem needs whole is a
[frozen cut](#frozen-cuts).

4. The node checks that the writer is sealed. If it is not, it points the symlink back and removes
the child.

5. It links the chain into the checkpoint's hold.

A disk cut pins its base as well as its sealed deltas: a device base keeps its descriptor link in
the pin; a file base keeps a hard link, or across disks a copy, in the pin's own directory of `retained-bases/`, so the disk
guard takes a decoded image once the last publication that reads it has ended. A device base whose decoded copy the node
holds is pinned as that file, under the descriptor's name: a reader finds no descriptor there and asks for none.

### Bounded drain

A cut of a running guest's drive waits at most 150 ms for the requests the drive holds. The bound is chosen under the
200 ms a user may notice; design goal, not measured. On Cloud Hypervisor it is `local_cow.settle_wait_ms`, sent with each
cut of a running drive (`settle_ms`); on Firecracker it is a constant of the VMM. The seal of a stopped guest's drive waits
longer, since nobody but the capture does: up to 10 s on Firecracker. A capture of a stopped Cloud Hypervisor
guest names no bound, so upstream's holds there: up to 30 s for the requests and 10 s for the update's join
([vmm/cloud-hypervisor.md](../../vmm/cloud-hypervisor.md)). So does it for the stop of the vCPUs around a cut of two disks,
which waits for every device's requests.

| Outcome | Result |
|---|---|
| Every request completed within the bound | The engine seals and switches |
| A request still held | The update is refused; the drive keeps its writer; the node logs and counts it, and leaves that disk to the next capture or to the stop |

The thread that serves the drive (the VMM thread for a single-queue drive) stalls for at most the
bound plus the seal and the switch.

### Frozen cuts

A cut that captures no memory captures no guest page cache, so a reader of the sealed deltas would find a torn filesystem.
Two cuts therefore freeze the guest's filesystems first: a template publication's cut, whose layer encoder reads the guest's
ext4 in user space ([artifacts/template-images.md](../../artifacts/template-images.md)), and the persistent root-disk
checkpoint below. Firecracker supports both; Cloud Hypervisor refuses both before the guest is touched.

1. Under the sandbox lock, the node requires the sandbox `running`, refuses while its disk is full
([roots.md](roots.md)), and refuses with a conflict when the chain has no room for one more delta
([Depth limit](#depth-limit)). Nothing has touched the guest yet.

2. It writes a cut row that records the obligation to resume and thaw this exact guest (guest recovery `pending`). The row
moves no generation and is not written again inside the freeze.

3. It asks the agent to freeze the guest's filesystems (`QuiesceGuest`, `FIFREEZE`). A failed freeze is abandoned: the node
thaws what froze and drops the row.

4. It pauses the vCPUs, then seals and switches the writer as in [Cut](#cut).

5. It resumes the vCPUs and thaws the guest. No journal write, publication, encode or file copy runs inside the freeze.

6. It writes the chain's index once the guest runs. A failure there is a warning only: the next capture indexes the chain
from every delta.

7. It discharges the row. A resume or thaw that fails leaves the row, and maintenance or the next start resumes and thaws
the guest and drops the row. A guest that runs already counts as resumed: a process that died between the resume and the thaw left
the guest's file systems frozen, and the next start goes on to the thaw.

### The persistent root-disk checkpoint

`POST /internal/v1/sandboxes/{sandbox_id}:checkpoint-rootfs` ([contracts/node-control.md](../../contracts/node-control.md))
captures a running guest's root disk for publication without stopping the guest. It is a frozen cut with a durable tail:

1. Validate the tenant, the execution, the backend, the chain's room and the bounds of one sandbox's unfinished captures:
`remote_block.max_pending_cuts` (4) and `remote_block.max_pending_cut_bytes` (8 GiB of frozen generations); 0 selects
these built-in bounds.

2. Record the plan and the obligation to resume and thaw the guest (journal state `planned`).

3. to 4. Freeze, pause, seal and switch; resume and thaw ([Frozen cuts](#frozen-cuts) steps 3 to 5).

4. Link every sealed delta, and a device base's descriptor, into `holds/rootfs-export-<operation>`, owned by
`exports/<name>` of the system directory so the hold outlives a control-process restart. A file base and the origin image
are linked too, on the stores' filesystem.

5. Record the complete capture (`captured`) and answer `202` with the operation, the owned block count and the reserved head
revision. The answer means the node owns the capture and has recovered the guest, not that the encode or upload ended.

6. On a maintenance pass, encode the held chain and its canonical manifest document. Encoding and upload hold no
sandbox lock, so a kill waits for neither. **The answer of step 5 is a promise**: the hold has all that the encode needs, so a
sandbox that was paused, resumed or removed since loses no checkpoint. The cuts of one sandbox go in their order, and one that
waits ends the sandbox's turn, not another's.

7. In one transaction, write the result into the cut's row (its document, its objects) with the obligation to release the
hold (`releasing`), and install the publication head where the sandbox is still at the captured execution. A head names the
current disk of an execution, so a result of an execution that ended becomes none, and its row says why. An older execution
never replaces a newer execution's head.

8. Remove the hold and its owner (`encoded`). A failed removal stays retryable.

9. Store the result's objects in the origin, the document last, and record where it is (`sealed`). The copy of each object is
chosen and on record before the first upload, and each upload's end is recorded, so a stop between two of them costs the one
that ran. An object that the origin has from another checkpoint of the sandbox is not sent again. Until then the row owns the
result's objects in the publication store; from then on they are reclamation candidates. An origin that does not answer holds
no delta and refuses no further capture. A node with no origin keeps its results `encoded`.

A capture that was accepted ends `lost`, with the reason, only where its files are gone: the hold does not read as what was
captured, an object left the store, or the host was started again before step 9. A disk that does not answer proves no damage,
and the export is tried again. Its disposition is then `failed` and `applied`: it never says that nothing happened. The row of
a cut that ended is kept for `lifecycle.terminal_retention_secs`; the head of a sandbox that the node has no row of is dropped.

Each capture includes every local delta above its base, so reconstruction needs no earlier export. Recovery thaws an
attempt that was not accepted, removes its partial hold and records it `abandoned`; it never infers acceptance from files,
and a replay never repeats a cut whose outcome was not accepted. A node start settles guests and abandoned rows and encodes
nothing; the first maintenance pass takes each accepted capture. The maintenance ledger admits the export's staging and output
before encoding starts. The rows live in `rootfs_cuts`, `rootfs_heads` and `rootfs_objects` ([node/store.md](../store.md)).

**Details.** Before the lock, the guest trims ([node/memory/capture.md](../memory/capture.md)). The revision a capture reserves
is one above the larger of the installs revisions of this execution's pending cuts and the head's revision where the head is of
this execution, refused past the largest i64. The backlog check refuses as capacity where a pending cut still owes guest recovery
or is not accepted, and otherwise where the pending count reaches `max_pending_cuts` or the retained bytes reach
`max_pending_cut_bytes`; retained bytes are the allocated blocks, times 512, of every delta of every captured pending cut, each
file (device and inode) counted once, bases not counted. **A replay** of an operation with a row: another sandbox, execution,
request digest or compression is invalid; guest recovery not complete is capacity; not accepted is invalid ("a new checkpoint
needs a new operation identity"); otherwise the stored result. The answer's block count is the newest sealed delta's owned bytes
(data and explicit zeros) over 4,096. The backing's read record becomes the manifest's prefetch, normalized to the manifest's
bound in its logical blocks; with no record the parent's hint stays. The record is the shared base's: what all its executions
read first, each read that was answered, so a cut of an execution that joined the base carries it as its founder's does. **The head** is installed in one transaction with the cut's
move to `releasing`, only while the sandbox is still at the cut's execution, and only over a head of a lower execution or of a
lower revision of the same one: no earlier cut is unfinished then, and one that was lost leaves a gap that stops nobody. The
cut row must still be `captured`; a miss is tried again. The result's objects are the lowers whose digest is not in the capture's
referenced (template) set, and the row keeps the copies that the origin has of those it references. The document and the produced
objects are recorded in `rootfs_objects` first, and so are those of a head that is replaced.

**Who reads a result.** No caller of the verb exists yet, and no record of the control plane names its copies, so the
origin's collection takes them after its guard. The record, and a verb that deletes a checkpoint, come with the first caller.

## Holds

A **hold** keeps a checkpoint's sealed deltas alive: a link of each, the chain index of the newest,
the device record of a chain that stands on a device, and `.owner`. A checkpoint has one hold for
all its chains (its disks and its memory layer). A chain is linked into a hold oldest first and its
head last, so a head that stands in a hold says that the chain below it is whole; a seal taken
again after a stop passes over each link that stands, and writes the index again where it is
missing or names other files. A restore does the same for a hold whose index is missing. The folds of a capture leave at most `HOLD_MOST`
(16) sealed deltas in it. A restore lays out a hold of at most 30 sealed deltas (`LAY_OUT_MOST`, two below `MAX_LAYERS`) and a
writer over them, maps the hold's index, and merges nothing: a hold is deeper than 16 only where a fold of its capture failed.

A file can have at most 65,000 hard links on ext4. A checkpoint links its template's base once, so
about 65,000 checkpoints of one template on one node reach the limit; the next capture then fails
closed with `link_limit`, a typed and retryable error, and the node reports it so placement steers
the template's work elsewhere ([D-25](../../decisions/register.md#deviations-from-sandbox-lab)). This is a stated limit. An
**empty memory base** (one inode for each RAM size) never meets it: a base at the limit is replaced by a new inode of
holes under its name, and a capture or restore that cannot link the empty base of another directory makes a new inode of
holes, which costs nothing; a template's image cannot be renewed that way, as another inode of it would be a whole copy.

## Chain index

An engine attaches a writer over a chain by mapping the chain index of the writer's parent, after it
walks the chain by its names and checks each inode the index names. **The index stays mapped across the writer's switches.**
A switch copies no page of it: the engine keeps the owners of the writers its switches sealed in sparse owner pages above
the index, holding only the pages those writers wrote. In them the newest sealed writer's `data` is owner 1, `zero` is 255,
each older entry moves up by 1 at each switch (except base and zero), and a shift counts the switches. A lookup reads the
owner pages first and, where they leave a block to the index, the index's owner plus the shift. So a cut costs the pages the
writer wrote, not the disk's size, and the VMM thread's stall at a cut stays short. It refuses a chain with no index
or with another chain's. So an attach costs the same at any depth, and every writer over one hold
reads one copy of the index from the page cache: an engine keeps no page of it, only one bit for each page it checked. The
first lookup in a page reads the page by a read call and checks its CRC, so a page that cannot be read or does not match
fails the requests that reach it, and never the VMM by a fault of the mapping. A capture builds its chain's index once the guest
runs again: from the index of the chain below, which the VM's directory keeps, and the map of the
delta it sealed. Both the build and the write touch only the owner pages of blocks that a file of the chain owns, so
they cost what the chain owns and not what the disk holds. The index is written under a temporary name and renamed in place, and never written or cut
short afterwards: a mapping of it stays whole.

## Fold

Each chain has a bound that its creator checks; nothing merges in the background:

| Chain | Bound | Who checks it, and when |
|---|---|---|
| A hold | Tiers of `fold_fanin` (4), and `hold_most` (16) sealed deltas | The capture, before it publishes the checkpoint: it folds the deltas of the lowest level that has `fold_fanin` of them into one of the next level, and a hold deeper than `hold_most` its oldest deltas; failing that, past `hold_most` it folds the oldest deltas into one so that 16 remain (a hold 17 deep folds 2) |
| A handoff stop's hold | What a restore lays out: `MAX_LAYERS - 2` (30) sealed deltas | The stop folds nothing: a fold would lengthen the stop, and the chain it publishes would no longer be the one its rounds sent. Only a deeper hold folds, its oldest deltas into one. A guest whose move did not commit runs on over the same deltas and one more; its next capture folds them, and so does the start of its next move ([Depth limit](#depth-limit)) |
| A running VM's own chain | `MAX_LAYERS` layers over the base, its writer counted (31 sealed deltas) | The driver, before it pauses the guest for a capture after which the guest runs on or may (the stop of a move), or before a cut |

**A fold that fails does not fail its capture.** It saves reads and depth, and holds no data that the chain does not hold: the
capture keeps the chain as it is, counts it (`agentrun_node_chain_folds_failed_total`) and logs it, and the next capture folds
again. Only a chain deeper than `LAY_OUT_MOST` after a failed fold is refused `chain_full`, with the guest running on.

**A kill waits for no fold.** A pause and a snapshot seal and fold under the sandbox's lock, which a kill needs too, and the
time of a fold grows with what the guest wrote. So a kill that comes says so before it waits for the lock; the capture under way
asks before each piece that a fold copies (1 MiB at most), gives up the fold it is making, and starts no other. The chain stays as it is, the
capture succeeds, and the kill follows it. A checkpoint may outlive its sandbox, so a fold that its restore needs is made
all the same: that of a disk's chain deeper than `LAY_OUT_MOST`, and that of a memory chain at `MAX_LAYERS`. A fold that is
given up is no failed fold, and is not counted as one.

A **fold** copies each block once from its newest owner and writes the map that the folded files'
maps make. The capture folds window after window until no window is left, so one fold may cascade into the next level;
a window is the whole first run of at least `fold_fanin` deltas of one level, not exactly `fold_fanin`. The fold's header is
the oldest folded delta's (so its parent), with the newest's flush, payload and allocate-ahead options, rebase count 0, and
level one above the highest folded. It writes each map page after the runs it covers are copied, then the map CRC table,
then the sealed byte. The pause's disk reservation ([roots.md](roots.md)) simulates the cascade and bounds each fold at its
payload offset plus the disk's size. It takes the name of the newest delta it folds, so its child names it as before, and its
level is one more than the highest level it folds. It replaces the deltas it folds in the hold alone;
the hold's index takes the fold's place in one pass over its owners. Levels grow from a chain's
newest delta to its oldest, so the deltas of one level are a run. With tiers of four, 4,096 captures
of distinct blocks copy each block about six times (a model test asserts the bound). **Measured** (M-80): over 32
captures the tiers copied 1.88 times the bytes written; one capture in four folds four level-0 deltas (0.6 s on a 4 GiB
disk, 2.5 s on 16 GiB, read from disk), one in sixteen also folds level 1 (3.4 s or 13.7 s), a mean of 352 ms (4 GiB) or
1,338 ms (16 GiB) a capture. The policy measured first (fold every delta below the newest four once a hold passed eight)
recopied every older block every four captures. Other fan-ins were not compared. A capture after which the guest runs on folds once the guest runs again; a capture that
ends the guest folds before it answers. A fold is written in `merging/` and renamed into the hold. A capture writes its hold's index once, after its last fold and before
it publishes the checkpoint; until then nothing reads the hold. A fold that fails (a full filesystem or an I/O error) removes its
output from `merging/` at once and fails the capture before its checkpoint is published ([D-60](../../decisions/register.md#deviations-from-sandbox-lab)):
the capture's hold is released, a pause's writers are unsealed and its guest runs on as it was, a guest that runs on stays on its
new writer, and a fold already put in its VM's directory stays. Nothing retries the fold: the capture's caller retries the
capture, and the next capture folds by the same tiers. A pause reserves its hold's folds before its guest stops
([roots.md](roots.md#the-pause-reservation)); a snapshot or a fork source does not, and its folds use the room below `refuse_above`.

A fold of a sealed writer that is written again (a held VM that resumed and kept its writer) is
dropped with that writer: a fold is valid only while every delta it folds is unchanged.

## Rebase

A running guest's chain would grow by one delta at every cut. A **rebase** keeps it near its hold's
depth:

1. A capture after which the guest runs on puts each fold of its hold in the VM's own directory too,
under the name of the newest delta it folds, and removes the other names. So the VM's chain is the
hold's, file for file, and the index the capture writes names those files.

2. Before each cut the driver builds the parent's index again where it no longer names the files its
names give, and shares every file of the chain directory that is not a writer with the VMM's group: a fold
and an index that the node placed while the guest ran are its own, and a VMM that cannot read them stands on
what it read before. The child writer of the next cut is created with `rebase = 1`. At its switch, the engine walks the
chain below its parent by the names its headers give. Where the names give the files the engine
stands on, it stands on them as before. Where they give folds, it stands on those, with the
owners of the chain index beside the newest of them, which must name them by inode.

3. At a switch to a child without the rebase mark, the engine stands on the sealed writer and on each
ancestor it read before, from a map in its own memory. An engine that cannot stand on the files the names give
(no index, an index that names other files, a file it may not open, another file under the base's name) does the same and
says nothing: the node
looks at the VMM's open files after the cut, counts such a cut
(`agentrun_node_drive_rebases_missed_total`) and names the files the engine did not take. Each of them brings
the chain nearer to the depth limit, and the folds free nothing while the VM runs.

A file whose name went stays readable to the engine that holds it open until its next switch: the
filesystem frees it with its last descriptor. Every reader checks an index against the files its
names give, so an index that reads as a chain before a fold below it is refused, never misread.

## Depth limit

The driver refuses a cut, or a capture after which the guest runs on, that would pass `MAX_LAYERS`
layers, its writer counted: `chain_full` (HTTP 409), and the VM runs on as it was. Because captures put their
hold's folds in place, a chain stays about as deep as its hold, and only cuts between two captures
add to it; the guest is refused only after `MAX_LAYERS - hold_most - 1` (15) cuts between two
captures. The refusal is deterministic at that count. A running handoff's rounds end once the disk's
chain has room only for the stop's seal.

A move that does not commit adds a sealed delta to each chain and folds none, so moves that fail one after
another would fill a chain. Before its first round a move folds each chain of more than 24 sealed deltas, as a
capture would, in a hold made for this alone, while the guest runs; the engine stands on the folds from its next
writer. A fold that fails here is a warning, and a chain that is full refuses the move before the stop.

**A publication never refuses at the portable depth ceiling** (64 layers, or the manifest's
`max_layer_depth` when lower). A publication whose chain would pass it **folds its tail**: the layers
from position `ceiling - 2` to its end are rewritten into one layer, keeping absences and explicit
zeros, so the chain is `ceiling - 1` deep and keeps one slot. The base's inherited layers never
change. A running handoff's round prepares this fold with one slot reserved for the stop's delta, and
the stop reuses the rewritten layer from the publication store instead of rewriting it: one lookup a
layer, no directory scan. A fold is remembered in `.disk-folds` by the names of the layers it folded, for the form of name that
its destination needs, so a chain that did not change, or that has one layer more, is not folded again. The next layer after
that rewrites the tail, so its cost grows with what the tail holds. A rewrite costs about 21 ms a MiB of decoded source, and merging
a chain's index at depth 32 costs 28.7 ms (M-35). A background compaction keeps a running chain from reaching the ceiling
([Chain compaction](#chain-compaction)).

### Chain compaction

The maintenance loop (`remote_block.maintenance_interval_secs`, 15) runs, in order, the export of due cuts, the compaction of
chains near their ceiling, and the publication of chain heads; publication comes last because what a consumer is owed is the
chain the node settled on.

**When.** A chain is due when its layers plus a reserve of 8 reach its ceiling (the manifest's `max_layer_depth`, at most 64):
eight cuts of headroom take longer to fill than a window of that size takes to rewrite, so the node still takes checkpoints
while it runs. Only the heads of sandboxes `running` at the head's execution are compacted; a paused sandbox resumes from its
sealed checkpoint chain, not from its head. The trigger is headroom and nothing else: at depth 32 a merge costs 28.7 ms, a
random read resolves against one layer on average and the index is about 334 KiB a layer, so neither merge time, fan-out nor
index residency pays for a rewrite (M-35); what it saves is the growing tail rewrite of a chain at its ceiling.

**The window** is walked from the newest layer down while each layer's object is whole in the publication store, stopping at
the first that is not, and before it passes 16 layers or 4 GiB of encoded size; fewer than 2 layers compacts nothing. The
layers below and above stay the exact objects, so a template's shared base is never rewritten.

**The job:**

1. Under the sandbox lock: refuse where the sandbox has a cut not finished; read the head at the current execution and its
document, which must equal the head's manifest without its bootstrap extents. Release the lock.

2. Take a background charge of the maintenance ledger ([node/control-process.md](../control-process.md#the-maintenance-ledger)):
staging twice the window's decoded size, output once, the window's objects pinned.

3. Rewrite the window into one layer from each layer's decoded reads, keeping absences and explicit zeros, with a 256 KiB copy
buffer, and stage it as a verified layer.

4. Record its objects in `rootfs_objects`, then link them into the publication store.

5. Splice the manifest: the layers below, the new layer, the layers above; drop the replaced objects' bootstrap extents and add
the new layer's; freeze and validate it.

6. Retake the lock and refuse where a cut was planned meanwhile. Install the head by compare-and-set on (sandbox, execution,
revision): the revision rises by one, the head's own objects are those that remain plus the new one; publish the document
and tell the peer inventory.

7. Retire each replaced object nothing on the node names, only while the maintenance ledger is idle and the reclamation lock is
free ([artifacts/collection.md](../../artifacts/collection.md#node-side-collection)).

A failure is logged for its sandbox and the pass goes on; the pass counts compacted, unselectable and refused chains.

**Publishing heads.** For each head with no cut unfinished, the loop reads it under the lock and uploads it without: the
document is checked against the head, every object the head names must be held at its encoded size, the document is published
and the chain stored at the origin. Inherited checkpoint layers are sent; a registered template's layers are named, not sent.

## Recovery

| Interrupted | State on disk | Recovery |
|---|---|---|
| A writer (VMM death) | The writer's allocations and recorded zeros | A reopen, or a seal of the writer by the node, rebuilds the map from them |
| A seal (before the sealed byte) | A writer with some map pages written | The node seals again what the writer holds then; map pages are idempotent |
| A hold's links (some deltas linked, the head not yet) | The older deltas in the hold, no head | The seal runs again: it passes over each link that stands and links the head last, then folds and writes the index |
| A hold's index (the head linked, the index not written) | A whole chain in the hold, no index | The seal taken again writes the index before it goes on; a restore of the hold writes it before it links it |
| A seal (after the sealed byte, before the hold links), the VMM alive | A sealed writer linked in the VM's directory only | Where the checkpoint is whole, the node links the sealed writer into its hold. Else the drive moves off its seal ([Off a seal](#off-a-seal)), the guest runs, and the capture is taken again |
| The same, the VMM gone | The only link of the sealed writer is in the VM's directory | The driver's start keeps the directory of every VM whose row is `pausing` or `quarantined`; the node links the writer into the hold of the whole checkpoint and records it, and only then removes the directory |
| A cut (child created, update not sent) | Two writers, the newer on the older; the VMM serves the older | The move is settled (below): the node points the symlink back and removes the child and the sealed name |
| A cut (update sent, answer lost or late) | Two writers, the newer on the older; the older sealed or not | The move is settled (below) by what the VMM serves, never by the `sealed` byte alone: a VMM whose answer timed out may still go on to the child |
| A fold (in `merging/`) | A partial file in `merging/` | The fold that failed removes it; after a process death, the driver's start sweeps `merging/`; the hold is unchanged |
| A fold (renamed into the hold, the hold's index not written) | A hold of an unpublished checkpoint: folds under the newest names, no index | The hold names an owner that does not exist: the driver's start removes it, and the sweep removes it after `orphan_age_guard_secs`. The capture runs again under its operation into a new hold. A fold the VM's directory keeps apart stays valid and the next capture links it. Nothing attaches a hold before its checkpoint is published |
| A rebase (names moved, the VM's index not renamed) | The VM's directory names folds; its index names the files before them | Before every cut and every capture after which the guest runs on, the driver checks each writer's parent index against the files its names give and, where they differ, builds it again (from the index below, else from every map), renames it in place and removes the index below. The next switch stands on that index. The engine reads its open files until then |
| A seal or a switch of a multi-queue drive (the VMM dies with the gate partly joined) | The writer unsealed, perhaps with some map pages written, or sealed; on a cut, the child exists and the drive names it | The update fails, and the move is settled (below): with no VMM process left nothing is removed, and the VMM's exit ends the run. An unsealed writer's map rebuilds from its allocations and recorded zeros at the next open |
| An index write | A temporary file | Removed by the sweep; the old index stands. An index build that finds its parent's index missing or unreadable (a crash may cut one short) builds from every map of the chain instead; an attach still refuses a chain whose index does not match it |
| A rebase (names moved, no switch yet) | The VM's directory names the folds | The engine keeps reading the files it holds open; the next switch stands on the folds |

The node seals or zeroes only a writer that no engine holds (it takes the writer's lock first).

### Settling a move to a new writer

A cut moves a drive from its writer to a child over it. A stop of the node inside the cut, or an answer of the VMM that was lost or came
late, leaves the move open. One function settles it, the same for a running and for a paused guest. A driver runs it on each writable
chain before every cut and every capture and when it adopts a VM, and a cut runs it at once when its drive update fails.

It lists the writers of the drive in the VM's directory. One writer is no open move: nobody is asked, and the cost is a listing of the
directory. Only a sealed name that is a second link of that live writer is removed, which a stop between the link and the child left. Two
writers of which the newer names the older as its parent are the move. The parent is compared by inode, since it has two names in the
middle of a cut. The VMM is then asked which of the two it serves: it answers any request first (it works on one request at a time, so an
earlier update has ended by then), and the node looks for the file among the VMM's open files by device and inode.

| The VMM serves | The node does |
|---|---|
| The newer writer, and the older is sealed | Points the drive's symlink at the newer writer, makes the older read-only and removes its writer's name |
| The newer writer, and the older is not sealed | Nothing. The call fails and is counted (`agentrun_node_drive_moves_unsettled_total`); an operator ends the sandbox |
| The older writer | Points the symlink back, removes the newer writer, then the sealed name's index and a fold under that name, then the sealed name |
| Nobody can say (no answer, or the open files are not readable) | Nothing. The call fails and is counted; every file is kept, and the next cut or capture asks again |
| No VMM process is left | Nothing: no request can be under way, and the sandbox's row decides what becomes of its files |

"Nobody can say" is an answer of its own and removes nothing: a VMM that did not answer in time may still move to the newer writer, and
the guest would then write a file with no name. Where no VMM holds the drive and the node seals the writer itself, the seal of the older
writer stands for the VMM's answer. Each settled move counts in `agentrun_node_drive_moves_settled_total`.

## Release

| Event | What goes |
|---|---|
| A VM's directories are removed (after its VMM exited) | The VM's delta directory |
| The node removes a checkpoint directory | The checkpoint's hold |
| A cut is dropped | The cut's pin |
| The lifecycle sweep | Each hold whose `.owner` is gone, once older than `orphan_age_guard_secs` (a capture holds its deltas before it publishes its directory) |
| The driver starts | The directory of each VM with no run directory, but those of a `pausing` or `quarantined` row; each hold and each pin whose owner is gone, and everything in `merging/`, files and directories alike. The sweep goes on past a name that it cannot remove or a directory that it cannot list, and logs each: one name that stays must not keep the holds, pins and VM directories of every later start |

Each remover frees only what it linked. A delta's bytes go when its last link goes.
