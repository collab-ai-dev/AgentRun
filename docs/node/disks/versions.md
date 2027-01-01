# Disk versions

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | Versions of a guest's data disk and of its root, taken while the guest runs: what a version is, the version store of a sandbox on its node, folds behind the answers, the rules that hold versions, the space they are sold, what a reset of the host ends, and the calls that would lose a data disk |
| Owner area | storage |
| Depends on | [node/disks/chains.md](chains.md), [node/disks/roots.md](roots.md), [node/mounts.md](../mounts.md#scratch-disks), [node/admission-and-capacity.md](../admission-and-capacity.md), [decisions/storage.md](../../decisions/storage.md) |

An agent works in a sandbox step after step. After each step its tenant keeps the state of the working directory
without stopping the agent, and later starts any number of sandboxes from any step, each with a copy of its own.
A snapshot cannot do this: it stops the guest, saves its memory and leaves the scratch disks out.

## Words

| Word | Meaning |
|---|---|
| Data disk | The disk for the tenant's work, mounted at a path that the create names. On the node it is a scratch disk that keeps versions |
| Disk version | The content of the data disk, of the root, or of both, at one moment. The API always says "disk version": the bare word means a template's or a policy's version |
| Take a version | Make one. (In the node's code "take" alone is a warm start) |
| Clone | A sandbox that started from a version |
| Version store | The directory on the node with the versions of one sandbox: hard links and small records |
| Durable | Recorded in the control store with all its objects at the origin. Only such a version survives its node |
| Rule | What the tenant wants kept: a count, a time, a space |

## A version is the name of one file

Each delta names its parent in its own header, by file name and never by path
([chains.md](chains.md#chain-directories)). The chain of a version is therefore what the headers say, from its newest
file down to the base, in whichever directory it is opened: the store of the sandbox, the directory of a VM and
the hold of a reader are hard links on one filesystem.

1. A version stores one name for each disk that it has, the newest file of that disk's chain. It stores no list
of files.

2. A name is made of an ID that is never given twice, so no second content comes under it.

3. A fold joins neighbouring files of the newest chain into one new file, which is renamed over the newest name
of the files that it joined. With the chain below it, that name read the same before. A fold changes no record of a
version and no byte that a version, a clone or the guest reads.

4. A clone is one more writer over the same files, with links of its own.

A take is then one small record and one or two links. It touches the control process, the guest and the VMM. The
control store and the origin are behind the answer, always. The answer means: each write that returned in the
guest before the call is in the version, and the version can be started on this node. It does not mean that the
version survives the node.

## The cut of a running disk

One call of the driver, `cut_disks`, cuts a list of a running VM's disks: for each one the drive's index and the name
of the sealed file, which the node makes of an ID that is never given twice (`<UUID>.d<n>.cow`). The answer names, for
each disk, the sealed file (the head of the chain that holds every write whose request had returned in the guest),
the writer that the drive serves from there, the disk's size, what the chain stands on (a file by its name in the
VM's directory, or a device by its descriptor's name), and whether the VMM's engine looks the names below its
writer's parent up again at its next cut, so that a fold placed under those names frees what it replaced. The cut of
the root that a publication takes is the same call with one disk.

| Step | What may fail | What is left |
|---|---|---|
| Every disk of the list is checked: it is a local chain, its sealed name is free in the VM's directory and not given twice in the call, and its chain has room for one more file ([chains.md](chains.md#chain-directories)) | Anything: `not_applied` | Nothing was cut, and the guest was not asked for anything |
| The disks are cut in the order given, each as [a cut](chains.md#bounded-drain) with its bounded drain | The first cut: `not_applied`, or `indeterminate` where the answer to the switch never came. A later one: `indeterminate` | The disks cut before it stay cut. Their sealed files are in the VM's chain, under everything that the guest writes from there, so no byte is lost; the caller takes no version of them and uses new names for its next call |

Before the cut the node has the guest write each file system of the version back: `write_back_block` of the guest's
wire, by the disk's name and without a name for the root, under a key that is new for each call and each disk
([guest/linux-agent.md](../../guest/linux-agent.md)). Programs run on through it. The cut is made only after its
answer, and the answer must name the disk that was asked for. A guest whose agent speaks a wire before 1.5 is not
asked and no cut is made: without the write-back the version would lack the guest's last seconds, and nobody could
tell.

**Two disks are of one moment.** Where a call cuts two disks the driver stops the guest's vCPUs after the checks
and before the first cut, and runs them again after the last: between two cuts a guest could sync a write to the
disk that is cut already and then write to the other, and the version would hold the later write without the
earlier. One disk needs no stop, since the VMM seals it between two requests of the guest. The resume is tried
three times and is made also where the stop itself answered an error, which may have stopped them all the same
(not where the VMM says that the guest runs): the failure of a cut is worth less than a guest that stays stopped. After three failed resumes the guest is
suspended, and the call answers `indeterminate` with that said. The node keeps such a guest in a list in memory, and
the sweep asks its VMM again every 10 s, under the sandbox's lock and on a thread of its own, until the guest runs.
A guest that was paused or started again meanwhile leaves the list unasked: its memory may have been saved, and it
must write nothing after that. A process that starts asks every guest whose versions can hold two disks. Both VMMs
and the simulated backend take the resume from one shared function, so that all three try the same number of
times.

A backend states `disk_versions` where it does this: Firecracker, Cloud Hypervisor (Linux guests), and the simulated
backend, whose disks are the node's own chain files. A request that hangs in the host's disk refuses a cut of two
disks on both VMMs. Cloud Hypervisor has the drives end their requests before it stops the vCPUs, within
`local_cow.settle_wait_ms` together, so such a request never holds the guest still
([vmm/cloud-hypervisor.md](../../vmm/cloud-hypervisor.md)).

**The root of a guest that keeps versions of it keeps the syncs of its overlay.** Its create sets
`root_keeps_versions` in the VM's description, the node writes `agentrun_root_syncs=1` on the kernel's command
line, and the init and the tenant's own init mount the overlay without `volatile`, so that a sync of the guest
reaches the disk under it ([guest/linux-agent.md](../../guest/linux-agent.md)). Any other value of the word fails
the boot: it does not guess. The word is the node's; a template or a tenant that names it is refused. A tools drive
below 2.7 does not read it, so a create that asks for root versions on such an image is refused. Installing a
package of 2,000 files costs 440 ms instead of 210 on Firecracker: only a guest that asked pays it.

The base of a disk that keeps versions has one name in every VM: `versioned.base` for the data disk and
`versioned-root.base` for the root ([chains.md](chains.md#chain-directories)). A clone may have the disk at another
place than its source had it, and a VM may have both.

## States

| State | Means | Ends when |
|---|---|---|
| `local` | On its node alone | A rule, a delete, its end time, the end of its sandbox, a reset or the loss of its host |
| `uploading` | To be durable. No rule drops it. As unsafe as `local` | It is durable or given up; a delete; its end time; a reset or the loss of the host |
| `durable` | A record in the control store and all objects at the origin | A delete, or its end time |

A version becomes durable only through its record in the control store. Nobody writes the state "lost": a list
computes it from whether the node is still admitted.

## The version store

The store of a sandbox is the directory `versions/<sandbox>/` of the delta root, mode 0700, with files that the
group of the VMMs reads. No VMM's rules name it: a VMM reads the links of its own `vms/<vm>/`. It is made at the
first take, so a sandbox that keeps versions and never took one has no directory.

| Name | Content |
|---|---|
| `<delta>` | A sealed file, or a fold that took its name |
| `<delta>.index` | The chain index of a version that a start was made from |
| `<sequence, 20 digits>.version` | The record of one version, JSON |
| `root.id`, `data.id` | What the chains of that disk stand on |
| `root.base`, `data.base` | The base, kept by a link |
| `given` | The first sequence number that no version ever had |
| `<disk>.inherited` | In the store of a clone: the inodes of the files that this disk began with |
| `uploaded.json`, `<digest>.document`, `<digest>.blocks`, `upload/` | What a durable version and its upload need |
| `<name>.next` | A record that is being written. An open removes it |

The record of a version holds its ID, its sequence number, for each disk the head's file name and the disk's
size, who asked (a call or a schedule), when it was taken (never before the version under it, whatever the clock
did), its labels, `keep`, where it is kept, and its end time. A reader refuses a field that it does not know, so a
field that comes later is a new format for every node; a record that cannot be read fails the open of its own
store with the name of the file, and fails nothing else. The records are files beside the links and not rows of
the node store: links and records end together, and an open needs nothing but the directory.

**The bytes of a record** are one JSON object, UTF-8, with no space between its parts and its keys in this order. A key
that may be absent is left out and never written as null:

| Key | Value |
|---|---|
| `id` | The version's ID ([contracts/identity.md](../../contracts/identity.md#operations)) |
| `sequence` | Its number |
| `cuts` | One or two disks, `root` before `data`; each is `{"head": file name, "size_bytes": number}` |
| `source` | `call` or `schedule` |
| `taken_at_ms` | Milliseconds since 1970 |
| `labels` | Names and their texts, sorted by the bytes of the name; `{}` with none |
| `keep` | `true` or `false` |
| `durability` | `{"state":"local"}`, `{"state":"uploading"}`, or `{"state":"durable","chain":{"document": digest, "layers": [...]}}`. A layer is `{"level": number, "blocks": digest}`, the oldest first; `blocks` is absent where the node does not have the block set, and `layers` where it knows the document alone |
| `expires_at_ms` | Absent where nothing ends it |
| `upload_refused` | `over_quota` or `failed`; else absent |
| `amendments` | How often a call changed it; absent where none did |

**The bytes of a block set**, a file `<digest>.blocks`, are its runs in ascending order, each two 64-bit little-endian
numbers: the first block and the one after the last, in blocks of 4 KiB. There is no header. No run is empty and no two
runs touch; a reader refuses any other content, and a length that is no multiple of 16. The digest is the SHA-256 of
these bytes.

The two halves live in two crates. `agentrun-chains` owns the files, the counts, the choice of a fold, the rules
as pure functions, the write and the placement of a fold, and how a running VM comes to stand on one.
`agentrun-node` owns the record of a version, the store object that joins both, and when a store is compacted.
One process has one store object for a directory, held under one lock.

**A take** runs under the store's lock, with the sandbox's lock held outside, in this order: the ID is new; for
each disk the chain in the VM's directory is walked from the head down to the first name that the store has, and
the head itself must be new; the base is the base of the versions, and the first take of a disk keeps it and
writes `<disk>.id`; a version that is to be durable makes `upload/`; the missing files are linked, the oldest
first, so that at each moment every name of the directory heads a whole chain; the record is written as
`<name>.next` and renamed, and from that rename the version exists. Nothing is synced. A take or a drop that
fails on its way reads the directory again, as an open does, in place of an undo of each step.

**An open** reads the records, removes each `.next`, and counts the files by their headers: each file once for
each file that names it as its parent and once for each version whose head it is, each header read once
whatever the number of versions. What nothing reaches is removed. Counts are never written down. One thing that
no file says is carried in memory: the name of the newest cut of each disk, which may be younger than the newest
version. A process that has not cut a disk yet since its own start leaves the VM's directory of that disk alone.

**A drop** removes the record first, then takes one from the count of each head; a file that nothing counts any
more goes, and its parent loses one name in turn. No block is freed under a lock: what leaves the store is
renamed into `merging/` and unlinked by its caller with no lock held, and a start empties that directory. The
oldest version, on whose head the next one stands, gives back nothing until a fold.

**The base** of a disk is known by its content and never by its path: a decoded image by the digest of its chain,
a scratch base by its size and its modification time to the nanosecond, a device by the hash of its content, the
image of holes under an import by its size. The store keeps a file base by a hard link, or, across file
systems, by a hard link beside the base named for the store and a symbolic link to it; those links are dropped
before the store is removed. A base that was built again at the same path is refused by a take and by a start.

**A sequence number** stands for one version in the life of its sandbox. A drop of the newest version writes the
next number into `given` before it removes the record, and an open takes the larger of that file and the number
after the largest record.

**A start from a version** holds it first. Under the store's lock the version is there, is not over its time,
has the disk and stands on the base of the start; under the same lock its chain, and its index where it has one,
are linked into `holds/<version>-<disk>-<operation>/`, whose owner is a small file `merging/start-<operation>`
of the operation. From there no rule, delete, end time, fold or end of the store takes a file away. A start that
finds no index waits for its turn among the starts from that store, which is a lock of its own that no take waits
for. It looks into the store again, since the start before it may have built the one it needs. Then it looks at the
disk that runs: its writer stands on the files of the newest version, and the index of just these files is linked.
Only where neither has one is it built in the hold, from the map of every file and with no lock of the store. The
store takes it over at once where every file of the chain is still the same. An index names the inode of each file of its chain, and a VMM refuses a disk whose index names another:
so a fold removes the index of every version that stands on its run, also of those whose newest file it leaves
as it is, and does so before its file takes the name. The next start from such a version builds the index again.
The hold goes when the new VM has its links; the hold of a process that died goes at the next start.

**Where a store is open.** The node has a map from the sandbox to a slot. The lock of the map is held to find or
make the slot; the slot has a lock of its own, under which the first caller opens the store while others of the
same sandbox wait, so a call of any other sandbox passes while one store opens. A store is opened at its first
use and not at the start of the node. A store that no call used for 10 minutes, that nobody holds and that has
nothing on its way to the origin is closed, under its slot's lock; the next call opens it again from its
directory.

**When a store is compacted.** After a take, after new rules, after `keep` is taken off, after a delete, after an
end time, after a finished upload. There is no timer: a rule about time counts back from the newest version, so
without one of these events nothing changes. A store waits in the queue at most once; an event for the store
that is being worked on puts it in again behind the others. One thread works the queue for the whole node, at a
nice value ten above the process's: the event that finds none starts it, and it ends when the queue is empty, which
is one step with "there is no thread any more" under the queue's lock.

The stores have turns. A turn writes one fold at the most, and a store with more to do goes behind the others: a
disk of a terabyte costs a small one the wait for one fold, not for a whole compaction. The number of threads is an
argument of the queue with the value 1, since more of them put more I/O beside the guests;
`agentrun_disk_version_compaction_oldest_seconds` says whether one is too few. A store has one turn at a time,
whatever the number.

## Folds

A chain that keeps versions is folded behind the answers by one thread of the node
([ST-9](../../decisions/storage.md#st-9-a-chain-that-keeps-disk-versions-is-folded-behind-the-answers)); every other
chain is folded by its capture ([chains.md](chains.md#fold)). The choice is a pure function of the newest chain
of one disk, newest first, with the level of each file and whether another chain joins the newest one there (such
a file is *entered*: another version, or the chain of the last upload, stands on it):

1. **Garbage.** The chain is cut into runs that do not overlap and that stop at an entered file. The first run of
more than one file that holds more than 200 % of its distinct data blocks is folded whole. An owned zero covers
what lies under it and adds to neither number. A clone leaves the files that it began with out of such a run while
it is within its space: they are the source's too, and a fold of them would copy and free nothing.

2. **Depth.** The first run of 6 or more neighbours of equal level, from the newest, is folded whole. It ignores
entries: it is there for the reader.

3. **The bound.** With more than 28 files, the oldest ones from place 28 on are folded.

4. Else nothing. The root comes before the data disk, one fold a turn, until none is left.

The test for garbage reads the sizes first: the distinct blocks of a run are at least the largest, over its
files, of the file's own data less the zeros of every newer file of the run. The data and the zeros are what the
map of a file owns, read once for each file with no lock, and not the blocks that the file has on the disk. Only
a run that the sizes do not clear has the maps of its files read.

A fold is written in `merging/` with no lock of the store. Its placement takes the sandbox's lock and then the
store's, and checks that the files of the run are still neighbours of the newest chain; if they are not, the fold
is removed at once, the compaction ends, and no version is dropped for room after it. The file that had the
newest name of the run gets one more name in `merging/` before the rename, so that the rename frees nothing under
the locks. The placement is refused where the sandbox does not run on the VM that the fold was made for.

**Its write to the disk begins before the locks.** ext4 gives a file its blocks and submits its write inside a rename
over a file that exists, which for a fold of some hundred MiB takes as long as a cut must not wait. So the writer of
the fold asks for just that as soon as the file is whole (`EXT4_IOC_ALLOC_DA_BLKS`), while no lock is held. It waits
for nothing and is no sync, and a filesystem whose renames do not do it is asked for nothing.

**Room.** Before a fold is written its largest size, the data of the files that it joins, is asked of the node's
maintenance ledger. A fold for depth or for the bound is admitted as every background job is. A fold for garbage
gives back more than it takes, so it is admitted wherever the filesystem can hold it, also above the level at which
other work stops: a full node needs it most. Where there is no room the compaction ends, no version is dropped for
room after it, and the next sweep asks again.

**Reads ahead.** A sealed file is cold, since its writer went past the page cache. While it copies, a fold asks the
kernel for the next 8 MiB of its runs (`POSIX_FADV_WILLNEED`), so that small runs are not read one at a time.

The running VM is told nothing. From the store's newest head down, each name of the VM's directory that reads
another file than the store's is exchanged for the store's file, the oldest first; then every sealed name that
the chain of no writer of the VM reaches is removed, found in the directory and not in the chain as it was. The
writer of the next cut looks the names below its parent up again
([chains.md](chains.md#rebase)). The files above the store's newest head are the guest's alone and are never
touched: the tenant deleted the newest version, or a cut stood and was not recorded. Each file that a name gave
up keeps one more name in `vms/<vm>/replaced/<head of the newest cut>/<inode>`, so that the node frees its
blocks after the next cut and not the VMM on the thread that closes it; that space is the sandbox's until then.
After each turn of a compaction the node builds the index of the writer's parent where the one in its place does not
fit, in `merging/` and with no lock, and takes the lock of the sandbox for its rename alone. A chain that changed
meanwhile leaves it out, and the next cut builds the index itself, from every map and under that lock.
This is done for each disk that keeps versions, the root as the data disk: a disk that is left out goes on over the
files that it was cut over, and is full after 31 cuts, however short its chain in the store is.

The bound of the folds (28) lies below the bound of the engine (32 files with the writer), so three takes fit
while a fold is written. A take that finds no room is refused before the guest is asked for anything, and says
which of two things holds. The store's newest chain has more than 28 files: the folds are behind (503, "take it
again"). It has fewer: the VM's own chain is full and folds cannot go into it (409: a pause and a resume make room).
The refusal queues the compaction in both cases.

## What a file never wrote

A writer allocates a whole chunk (`local_cow.allocate_ahead_kib`, 32 KiB) at its first write into it, so a version of
scattered small writes takes several times what it holds. Its file is sealed and gets no write any more. At the end
of a compaction, and before a version is dropped for room, each file of the store that was not looked at before gives
back what it never wrote: over each run of blocks that its map does not own, in a chunk that has a data block, a hole
is punched.

- The map decides, never what a block reads as: an owned zero and a block that nobody owns are two things.
- A file that takes less than a quarter more than its data, its map pages and its header is left as it is. So is one
that a fold wrote, which has no gaps, and a file of the run that the next fold replaces: folds come first.
- One turn makes 100 holes at the most. A kill in the middle leaves a file that reads the same, and the next look
goes over it again.
- Owner and mode stay, and the time of the last change is put back: the encoder knows a sealed file by its inode,
its length and that time.
- Every chain that links the file gains by it, those of clones too.

## Rules

A version stays while any of these holds it: it is the newest, it has `keep`, it is on its way to the origin, it
is among the last N, it is within the time. The time counts back from the newest version and not from now, so a
paused sandbox loses nothing while nobody looks. The space is stronger than the count and the time, and weaker
than `keep`. From the strongest: a delete by the tenant, the end time that the tenant gave, `keep` and an upload
under way, `max_bytes`, then count and time. When only `keep` is left and the space is used up, a new take is
refused and says why; the guest writes on. No number of the platform's own drops a version that a rule of the
tenant holds. A sandbox whose rules name neither a count nor a time gets a count of 100 from the tenant's policy.

The rules are given for each source of versions, a call of the tenant or a schedule of the node. From the newest
version to the oldest the first line that is true decides:

| # | The version | Stays |
|---|---|---|
| 1 | Is the newest of all, or the newest that has the root, or the newest that has the data disk | It takes a place in the count, unless it has `keep` |
| 2 | Has `keep` | It takes no place in the count |
| 3 | Is on its way to the origin | It takes no place |
| 4 | Is among the first places of the count of its source | By the count |
| 5 | Was taken at most the time of its source before the newest version | By the time |
| 6 | Its source has neither rule | Nothing but the space drops it |
| 7 | Else | It goes at the next compaction |

## Space

`max_bytes` is charged to the node's guest volume from the create on, running or paused, beside the root and the
data disk itself ([admission](../admission-and-capacity.md#what-a-node-sells)). The scheduler and the node compute the charge
with one function. A take asks for no room of its own, so the take of one tenant does not depend on what others
buy; only where a filesystem of the node is past the level at which it refuses all new data is a take refused
too. Past `max_bytes`, garbage is folded away before a version is dropped that a rule still holds: the blocks of
a dropped version stay in the chain of the next one until a fold leaves them out, so a drop alone gives back
nothing.

The store counts **all**, the allocated blocks of all its files and indexes, each once and read again at each
compaction, and **present**, the distinct data blocks of the newest chain of each disk, which is what the disks
would take without versions. The versions take all less present, and that is held to `max_bytes`. The maps are
read only where the plain sum is above the bound. One compaction of a store runs this loop:

```text
drop every version that no rule holds
while a fold at 200 % is there: write it, place it        not placed, or no room -> stop
while the versions take more than max_bytes:
    fold at 150 % (at 100 % where nothing may be dropped)  placed -> again, not placed, or no room -> stop
    in a clone: the same with the files it began with      placed -> again, not placed, or no room -> stop
    else give back what the files never wrote              -> again, once for each file
    else let the files of the last upload go               -> again
    else drop one version for room                         -> again
    else the store is over its space; stop
give back what the files never wrote
```

Each fold, and each 100 holes, ends the turn of the store; its next turn begins at the top.

For room the oldest version of a schedule goes first, then the oldest of a call; never one with `keep`, one on
its way to the origin, or the newest of a disk. Where only those are left, the newest of a disk that is not the
newest of all goes. The newest of all never goes. A store that ends over its space refuses the next take before
the guest is asked for anything, and its text names what holds the space, with both numbers and the way out:
versions that the tenant keeps, or versions that wait for the origin. An open that finds the plain sum above the
bound refuses too, so a restart of the process does not let one take pass.

## A reset of the host

No step of a take, a fold or a drop syncs anything. Files are linked before the record that names them, the
record is written in one rename, and a drop removes the record first. The version directory of each data
directory is claimed for one boot of the host ([roots.md](roots.md#data-directories)): at a start in another
boot all versions of the node are discarded before the first use, those on their way to the origin too, and the
log counts them by state. A version is safe against the loss of its node only when it is durable, and the API's
texts say so.

## Calls that would lose the disk

A data disk holds the tenant's work
([ST-10](../../decisions/storage.md#st-10-a-data-disk-that-keeps-versions-holds-the-tenants-work)). A call that
would leave it out is refused before anything is written down or stopped, as `unsupported_combination` or
`not_capturable`, and its message names the way that works: only a pause to memory with `retention: node_local`
keeps the disk.

| Operation | With a data disk that keeps versions | With root versions alone |
|---|---|---|
| Pause to memory, `node_local` | Works. Disk and versions stay | Works |
| Resume | Same disk, same versions | Works |
| Pause to the disk alone | Refused | Works: the root is the disk |
| Pause with an archive, now or later | Refused | Refused |
| Archive, move, handoff | Refused | Refused |
| Replica | Refused at the create | Refused at the create |
| Snapshot that runs on, rollback | Refused | Works. The versions stay, and the next one is cut from the disk as it is then |
| Fork | Refused at the call | Works. The children keep no versions |
| Template with memory | Refused: publish it without its memory | Works |
| Template without memory | Works, the disk is left out | Works |
| Take while paused | Conflict. List, amend, delete and rules work | The same |
| Evacuation | Each such sandbox is named as unmovable | The same |

The table is one pure function over every kind of capture and whether its checkpoint is archived, now or later; a
new kind of capture does not compile before it has an answer there. The reason of a refusal is `data_disk` where a
data disk would be left out and `disk_versions` where the sandbox would leave the node that has its versions.

A disk that keeps versions is an ephemeral mount with `keeps_versions`, or with `from_version`, the version that it
begins as: ext4, of 1 to 256 whole GiB (the most that the disk engine takes), and at most one of a start, since two
would be cut at two instants. A disk from a version names no owner and no mode, and no template's own mount names a
version: a template outlives it.

The pause that the node makes by itself, at an expiry or when idle, is one to memory on the node. Where a template's
hook aborts the pause at an expiry and asks for the disks alone, a sandbox with a data disk is still paused to
memory, with no hook: a pause of the disks alone would be refused, and the kill that follows a refused pause would
end the sandbox with every version. A create whose expiry pauses to the disk alone, and a later change of the
lifecycle to that, are refused.

A plain pause under a tenant policy that archives is refused and names `node_local`: a quiet change to a local
pause would take away the survival of the node that the tenant asked for.

## A start from a version

A create whose data disk names `from_version` begins that disk as the version, on the node that has it. The disk
keeps versions itself, and the create's rules are its own. A create whose `disk_versions.root_from_version` names a
version begins its root as the root of that version, over the same template's image. Both may be named, and they may
name two versions. The steps below hold for each disk, on a node that has the version's files; a node that has not
makes an import first ([below](#a-start-where-the-files-are-not)).

| Step | Fails as |
|---|---|
| Before the sandbox has a row: the version is the same tenant's (read from the ID, before any store is opened), its sandbox has a living row, the version is in that store and not past its end time, and the disk has the version's size | `404 disk_version_not_found`; another size is `400` and names the right one |
| For a root: the sandbox of the version booted the same template with the same identity. Two templates whose writable disk is empty at first stand on one base of holes, so the base alone does not tell them apart | `400` |
| After the run's VMM process is taken: the checks again, and the base of the disk on this node is the one that the version was cut over | `409` where the base was made again since: the version reads another one |
| The version is held: its chain and its index are linked into a hold named after the version and the start's operation. A version without an index gets one, and its store keeps it | The start is unwound |
| The run is placed in the shard of the hold, and has each file, the index and the base by links of its own, with a new writer over the newest file | The run's directory is removed |
| The hold goes | Never fails the start |

A root that begins as a version is held and laid out the same way, over the base that the template's own writable
root stands on ([roots.md](roots.md)): the version must hold a root, and the base must be of the kind it was cut
over. What the version holds is everything the guest had written to its root, credentials, shell history, logs and
the lock files of programs that were running among it; the template's start command runs over those files. A clone
keeps versions of its own root only where its own create says `root`, and a take with the root on one that did not
ask is a conflict. A version that holds the root is never durable: its layer would stand on the node's own image of
the template.

A version that is named is the one source of that disk: a layout that cannot read it fails, and nothing lays a fresh
disk in its place. The guest mounts the disk at the path of the create, with no owner and no mode set, and ext4
replays its journal at the mount. The clone's row keeps the version that its disk began as, and its first take
writes down which files it began with, so that no fold for garbage copies them. From the hold onward the clone has
its own links: the source may drop the version, or end with its whole store, and the clone reads on.

On a node of several data directories the run goes where the version is, unless its root ties it to another one: a
root that begins as a version lies where that version is, and a template whose root lies over an image of its own
lies where the image is. The data disk's version is then copied there once, as an import.

## The calls of one sandbox

Five calls, all on the node that runs the sandbox
([contracts/api/sandboxes.md](../../contracts/api/sandboxes.md#disk-versions)). The node checks every range itself,
whoever checked before it.

**A take** runs in this order, and each step that fails leaves nothing behind:

| Step | Holds | Fails as |
|---|---|---|
| Labels and end time are checked; a repeat of the key is answered from the journal's row | Nothing | `400`; `409 idempotency_conflict` where the key was used for another request |
| One take of a sandbox at a time | The turn of the sandbox | `503`: take this one again |
| The row keeps versions, the sandbox runs, the store has room for one more version | Nothing | `409`; `503` where the space is used up by versions that something holds |
| The guest writes the disk back, within 60 s | Nothing: a kill or a pause runs beside it | `503` where it is late; `409` where it refuses or its agent is older than wire 1.5 |
| The sandbox is locked. It is the same VM in the same run, and no other operation of it is open | The lock of the sandbox | `409` |
| A row of the journal is opened with the new version's ID | | |
| The disk is cut under a sealed name made from that ID | | The row is deleted; the chain is as before |
| The store records the version, and the row is closed with the answer | | A cut with no record is noted for the next take and the row is deleted |
| The cut is indexed, and a compaction is queued | Nothing | Never fails the take |

The ID of a version is minted for each attempt and written into the journal before the cut. So a sealed name is used
once, a repeat finds its version for as long as that version stays, and a key that was used for other labels is a
conflict with nothing cut. The same key after a guest that was late takes the version: the failed attempt left no
row.

A take has a lane of its own, `lanes.versions` (64): it waits for a guest, and 64 slow guests must not hold the
places of a kill. One tenant has half of the lane at the most, also where places are free. Its further takes wait for
their share outside the lane, as tasks that hold neither a place nor a thread: waiting inside, they would fill the
lane, and the share would protect nobody. The work holds its share as long as its place, also when its caller goes
away.

**The list** answers the versions oldest first by their sequence number, from the store alone. Its cursor is the
sequence number that the page before ended at, in one spelling, so a page goes on correctly where versions went or
came in between. A version past its end time is not listed and is not there for any call, before the sweep drops it.

**New rules** replace the whole set under the lock of the sandbox. The charge of the row is the disks and the space
of the versions; a larger space is admitted by the node's book as a larger sandbox is, and the row, the charge and
the store's policy change together or not at all. The answer is the first page; the versions that the new rules no
longer hold are dropped by the compaction behind it. Rules change on a paused sandbox too.

**Amend** adds labels (the bound is on the union), marks or unmarks `keep`, and sets or takes away the end time.
**Delete** drops a version whatever holds it and answers it as it was last. Both write one row of the journal with
the answer, so a repeat of the key answers the same though the version is gone; any other call for a version that is
gone is `404` with the code `disk_version_not_found`.

**After a restart** an open row of a take is settled by what the store has: a version that was recorded closes the
row with its answer, any other row is deleted and its key is free. Such a row is never counted as an open operation
of its sandbox, so no number of interrupted takes quarantines it.

**The sweep** drops versions past their end time, closes stores that nobody used for 10 minutes, and removes the
store of a sandbox that ended, with every version in it.

## In a cell

The API server of a cell is the first to check a create and a call, and the node is the second
([contracts/api/sandboxes.md](../../contracts/api/sandboxes.md#disk-versions)).

| What | Who decides, and how |
|---|---|
| Which node takes a create with a data disk | A node states `disk.versions` when its backend cuts a running disk under a name that stays. The create asks placement for that capability, one for each backend |
| Which node takes a create from a version | The node whose tag is in the version's ID: a sandbox that keeps versions never moves, so the version is where its sandbox was born. No store is read for it. The create is pinned to that node, and placement judges that node alone: the create waits for it, and a node that can never take it ends the create at once. Where the root and the data disk begin as two versions, the root's says the node |
| That node is full, takes no creates or is not heard | The API server reads the version's record at the control store, for 2 s at the longest. A durable version of the data disk goes, with the record and without the pin, to any node that reads its origin. One that is not durable, or whose record cannot be read, waits for its node. A create that waits for that node already looks once a second whether the node can still take it: a node that died takes creates until it is known to be silent, 15 s. Where it cannot, and nothing was sent for the create, the create leaves the queue and goes on with the record in the same way, once |
| That node left the cell | The same read. No record is `404`, and a record that cannot be read is `503`: the version may exist |
| The node has not the version | It refuses with `disk_version_not_found`, a placement refusal of its own that is legal in every phase. The scheduler ends the placement on it, tries no other node and holds nothing against this one. For a data disk's version the API server then reads the record, and places the create once more where there is one: an attempt of its own with a new operation and a new sandbox ID, in the time that the first one left, and with the pin where the root begins as another version. There is no third one, and a failed answer names the sandboxes of both. Without a record the tenant reads `404`, "the disk version this create starts a disk from is not there: its rules dropped it, it was deleted, or its sandbox ended"; a record that cannot be read is `503` |
| A version with a root | Is never durable: nothing of the above but its own node starts it, and a node that has it not is `404` at once |
| One origin | A start reads one origin: a template that is kept at another one than the version is `400` |
| What the node is told | The disk as a mount named `data-disk` whose source says `keeps_versions` (and `from_version`), and `disk_versions` with the rules. The API server writes the space down: `max_bytes`, or the size of the disk |
| The room | The root, the disk and the space of the versions, asked of placement and charged to the node's row alike |
| The archive | None: the workload names no archive target and no archive delay, whatever the tenant's policy says, and a tenant whose sandboxes are replicated has no data disk |
| Warm stock | Serves no such create: stock has no disk that keeps versions |
| A restore elsewhere | The node builds no restore specification of a record whose data disk keeps versions: a sandbox restored from one would have lost the disk without a word |
| The calls of one sandbox | Sent to the owner as any other verb of a sandbox: the node that a hint names first, another one only after that node disowned the run. A take has 240 s, since the guest has 60 s of it and a VMM that does not answer up to 150 s |

## Durable versions

A version that its tenant asked to be durable is encoded, sent to the origin and then recorded in the control store, all
of it behind the answer of the call. A node needs a cell and an origin for it; without either, a take or an amend that
asks for it is `409`.

**What is stored.** One compressed layer with the bytes that the version adds to the durable version under it, and a
chain document that names every layer from the oldest on. The first durable version of a store is one layer of the whole
disk, unless its disk began as a version that the origin has ([below](#the-first-durable-version-of-a-clone)). Fifteen layers of one level on top of a chain and the new one become one layer of the next level, so a chain
grows with the logarithm of the versions. It begins anew, with one layer of the whole disk, when it would be deeper
than a chain may be, when its layers together would hold more than twice what the disk holds, or when a layer of the
version under it is not at the origin any more. A chain has no base of its own: what no layer has reads as zero.

**One turn** takes one version of one store as far as it gets:

| # | Step | If it fails |
|---|---|---|
| 1 | Encode into `upload/`, with room reserved on that disk. Every byte is read through the version's own files and checked against their maps | Three in a row, and the next version has the turn. A file that is lost or refuses its content: the version stays `local`, `upload_refused: failed` |
| 2 | Ask the control store whether it would record the version | `over_quota`: the version stays `local` and says so. No answer: the same version again |
| 3 | Ask which layers of the earlier version are at the origin | A layer that is not there four times in a row: the chain begins anew |
| 4 | Send what is not there: the layer, then the document. The remote process moves the bytes, in the class of publications, and goes on with a large object where an earlier send stopped | Three sends in a row, then the next version; the staged files stay |
| 5 | Commit: the version as it is now, each object with its copy | See below |
| 6 | The answer is written into the version's record; the document and the block sets of the layer stay in the store for the next version | |

A failure sets the time of the next turn of the store: 15 s, doubling to 300 s for an encode, 15 s for a send. No outage
ends an upload, and one version that cannot be uploaded holds up no later one.

**While a commit has no answer** nobody knows what the control store has. From its first try until an answer, a delete
or an amend of that version is a `503` that may be sent again. A process that starts again sends the commit of each
version that waits before it takes a new end time for it, for 300 s at the most.

**What an answer means:**

| Answer | Then |
|---|---|
| `committed` | The version is durable, with the document that the answer names. Where that is one of an earlier try, the chain of the next version begins anew, since this node does not have its block sets |
| `deleted`, `expired` | The version has ended, and the node drops it |
| `late` | The node's clock is behind the store's. The node takes the difference into its next time bound, and sends again |
| `stale_copies` | A collector took a copy. The objects are stored again under new copies, three times |
| `superseded` | A newer run of this node was admitted: this one waits for its operator |
| `foreign` | The sandbox was born on another node: the version stays `local`. No refusal means this, a `403` least of all: it may be of the node's certificate |

**Turns.** Four threads of a low priority serve all stores, one store at a time each. A free thread goes to the tenant
with the fewest turns running, and of its stores to the one that is due the longest.

**When the sandbox ends** first, its versions that wait stay on the node with their store, and the node is charged for
those files (`left` in [node/admission-and-capacity.md](../admission-and-capacity.md)) until the last of them is
durable or given up. The other versions go. A sweep does not ask such a store for room: it is what the tenant asked to
be made safe. A node without an origin keeps nothing.

**Claims.** The origin's collector asks the node before it takes an object
([artifacts/collection.md](../../artifacts/collection.md)). The node claims every object that a staged
upload or a kept document names, the staged ones first. A document that cannot be read fails the whole claim: the
collector takes nothing then, and `agentrun_disk_version_documents_unreadable` is above 0
([operations/runbooks.md](../../operations/runbooks.md#a-document-of-a-disk-version-cannot-be-read)).

### The first durable version of a clone

The origin has most of a clone's disk already where the version it began as is durable, or one under that. When the
first upload of the clone has its turn, and not at its start, the node looks for it:

| The disk began as | Found by | Then |
|---|---|---|
| A version whose store is on this node | The first file of the clone's chain, from the newest down, that is the newest file of a durable version of the source's store, or of its last upload. A file's name stands for one content in every store | The document and the block sets are linked into the clone's store, and its `uploaded.json` names them |
| An import from the origin | The import's file, which has its name from the document | The document is read from the origin once more. Which blocks its layers have nobody here knows, so none of them is joined with a later one |

The upload then goes over that chain: it sends what the clone wrote, as one layer. Both store locks are held for the
links, the source's first; that is the one place where two are. The objects are claimed until the clone's store names
the document. A clone that never makes a version durable claims nothing at the origin and costs its start nothing.
Where the chain is not found (the source dropped the version, or ended, or a fold took the file in), and where
anything fails, the upload is of the whole disk. That costs bandwidth and nothing else.

## A start where the files are not

A data disk may begin as a version whose files this node has not, where the create brings the version's record
along, or whose files lie in another data directory than the one that the root ties the run to. The node first makes an
**import** of it: the whole content of the disk as one sealed file, over an image of holes, with its index beside it.
Then the start goes on as [above](#a-start-from-a-version), with the import in the place of the version's store. The
guest runs only when all of the disk is on the node, so its reads and writes never wait for the origin.

| Rule | Why |
|---|---|
| Each block is written once, from the newest layer that has it | A layer above another one makes the older bytes worthless |
| The file stands on holes, and never on an image of the node's own | A block that nobody wrote must read as zero, whatever tables an image of this node has there |
| An import is one for all the starts that name the version, and they share its page cache | Eight starts at once read the origin once |
| It is a job of the node and no part of a start: it has 600 s, or 10 s for each GiB that it fetches where that is more. A start waits for it with no thread and as long as the start itself may, and the import goes on when all of them have gone | A version that takes longer than one create may wait could otherwise never be started here |
| It holds no version, sends nothing and is in no list. It goes 600 s after the last start that asked for it, and 60 s after it where the disk's last reading was `high`; the disks that began with it have links of their own | It is a cache, and not a copy that somebody owns |
| The node's own files come first, also where a record came along | A copy on the disk costs less than a read of the origin |

An import from the origin takes these steps, and the failure of any leaves nothing behind:

| Step | Fails as |
|---|---|
| The record's origin is the one this node reads, the size is the size of the create's disk, and every object has a copy | `node_infeasible` with the origin named; `400` that names the right size; `503` |
| The objects are claimed: until the import ends, no condemnation of the origin's collector passes this node by | `503` where the collector has them already |
| The document is read and compared with the digest that is its name, and its size with the record's | `503` |
| Room for the encoded layers is taken from the disk's ledger, and the layers are read, four at a time and in ranges | `503`, to be sent again |
| Room for the file is taken, for the bytes that the layers map and at most the size of the disk; the file is written, sealed and indexed | `503`, to be sent again |

They lie in `imports/` of the delta root, each in a directory with a name of its own attempt. What a process finds
there at its start is moved aside before the first start is admitted, and removed behind it: nothing says any more
what such a file has.

A disk that began with an import is a disk like any other. It keeps versions, no fold for garbage copies the file it
began with, and its first durable version goes over the chain that the import came from
([above](#the-first-durable-version-of-a-clone)).

## What the cell is told

A node of a cell tells the control store what versions it has, for the lists that a tenant reads without naming a node
([control-plane/store.md](../../control-plane/store.md#disk-versions)). It is behind every answer, and nothing on the
node waits for it.

| When | What |
|---|---|
| 5 s after the first change of a sandbox's versions | A **report**: the versions that are new or changed, those that ended with their time, the names of those that a rule dropped, what the versions take, and the end of a sandbox. Changes of one sandbox within that time are one, and a version that a rule dropped before the cell knew of it is not mentioned |
| At the first turn of a process, and each hour | A **roster**: every sandbox with versions, by ID, 1,000 a page, each with the digest of its list |
| No answer came | The same again 30 s later, made anew from what the lists are then |

**The digest** of a list is the SHA-256 of the size of the disks and of what the versions hold, 64 bits each and little
endian, and then for each version in the order of their UUIDs its 16 bytes and the first 16 of the SHA-256 of what is
told of it. A report names the digest that the cell was told before and the one it leads to. The cell applies it only
over the first of them, and otherwise asks for that sandbox whole. A version that came and ended between two reports is
in no digest: its end is told all the same, and the cell writes it also where the list is the one that it has. The node keeps no number and no file for it: 32
bytes for each version in memory, and after a restart the roster finds what differs.

**A report has 80 rows at the most**, a sandbox and each version one. A list that is longer goes in parts, and the
parts of others go between them. Ten reports go one after the other, and then the cell has 5 s for its other work.
256 ends of versions wait at the most; one past that is told as dropped.

**A store that does not read** is named in the roster with a digest that no list has, and is in no report: the cell
keeps what it knows of it. A sandbox that a page does not name has ended.

**What the versions take** is counted from the maps of the files, and is written into the store when the chain
changed (`present.json`). So the list says how much the versions hold without the disk's own content, a report reads
no map for a change of a label, and a process that starts again has the same digest as the one before.

## Locks

The order is fixed: the tenant's share of takes, the lane of takes, the sandbox, the turn for an index of the source,
the store of the source, the store of the clone, files. Nobody takes an earlier one while holding a later one.

| Held | For | Never for |
|---|---|---|
| The tenant's share and a place in the lane of takes | The whole take, also when its caller goes away | — |
| The lock of the sandbox | The cut and the record; the placement of a fold and of an index (names and links) | The guest's write-back, a fold's data and the start of its write, an upload |
| The turn for an index | One start that makes the index of a version, from the maps of its files | A take: none asks for it |
| The lock of the version store | Counts, links, small records | Reading a map of a file |
| The stop of the vCPUs | Two cuts, where a version has both disks | Anything else |
