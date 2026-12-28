# Disk versions

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. Built in stages: the claim of a directory for one boot, the settling of a cut, the charge of scratch disks and the version store with its compaction stand; the calls and the durable versions follow, and this page grows with each. |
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

Before the cut the node has the guest write the disk back: `write_back_block` of the guest's wire, by the disk's
name, under a key that is new for each call ([guest/linux-agent.md](../../guest/linux-agent.md)). Programs run on
through it. The cut is made only after its answer, and the answer must name the disk that was asked for. A guest
whose agent speaks a wire before 1.5 is not asked and no cut is made: without the write-back the version would lack
the guest's last seconds, and nobody could tell.

A backend states `disk_versions` where it does this: Firecracker and the simulated backend, whose disks are the node's
own chain files. Cloud Hypervisor does not yet.

The base of the data disk that keeps versions has one name in every VM, `versioned.base`
([chains.md](chains.md#chain-directories)): a clone may have the disk at another place than its source had it.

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
of the operation. From there no rule, delete, end time, fold or end of the store takes a file away. An index that
is missing is built in the hold with no lock and taken over by the store where the head is still the same file.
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
that is being worked on puts it in again behind the others. One thread works the queue for the whole node, at
the lowest priority: the event that finds none starts it, and it ends when the queue is empty, which is one step
with "there is no thread any more" under the queue's lock.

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

4. Else nothing. The root comes before the data disk, one fold at a time, until none is left.

The test for garbage reads the sizes first: the distinct blocks of a run are at least the largest, over its
files, of the file's own data less the zeros of every newer file of the run. The data and the zeros are what the
map of a file owns, read once for each file with no lock, and not the blocks that the file has on the disk. Only
a run that the sizes do not clear has the maps of its files read.

A fold is written in `merging/` with no lock of the store. Its placement takes the sandbox's lock and then the
store's, and checks that the files of the run are still neighbours of the newest chain; if they are not, the fold
is removed at once, the compaction ends, and no version is dropped for room after it. The file that had the
newest name of the run gets one more name in `merging/` before the rename, so that the rename frees nothing under
the locks. The placement is refused where the sandbox does not run on the VM that the fold was made for.

The running VM is told nothing. From the store's newest head down, each name of the VM's directory that reads
another file than the store's is exchanged for the store's file, the oldest first; then every sealed name that
the chain of no writer of the VM reaches is removed, found in the directory and not in the chain as it was. The
writer of the next cut looks the names below its parent up again
([chains.md](chains.md#rebase)). The files above the store's newest head are the guest's alone and are never
touched: the tenant deleted the newest version, or a cut stood and was not recorded. Each file that a name gave
up keeps one more name in `vms/<vm>/replaced/<head of the newest cut>/<inode>`, so that the node frees its
blocks after the next cut and not the VMM on the thread that closes it; that space is the sandbox's until then.

The bound of the folds (28) lies below the bound of the engine (32 files with the writer), so three takes fit
while a fold is written. A take that finds no room is refused before the guest is asked for anything, and says
which of two things holds: the folds are behind (retryable, "take it again"), or the VM's own chain is full and
folds cannot go into it (a conflict: a pause and a resume make room).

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
while a fold at 200 % is there: write it, place it        not placed -> stop
while the versions take more than max_bytes:
    fold at 150 % (at 100 % where nothing may be dropped)  placed -> again, not placed -> stop
    in a clone: the same with the files it began with      placed -> again, not placed -> stop
    else drop one version for room                         -> again
    else the store is over its space; stop
```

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

A plain pause under a tenant policy that archives is refused and names `node_local`: a quiet change to a local
pause would take away the survival of the node that the tenant asked for.

## Locks

The order is fixed: the lane of takes, the sandbox, the store of the source, the store of the clone, files.
Nobody takes an earlier one while holding a later one.

| Held | For | Never for |
|---|---|---|
| A place in the lane of takes | The whole take, also when its caller goes away | — |
| The lock of the sandbox | The cut and the record; the placement of a fold (names and links) | The guest's write-back, a fold's data, an upload |
| The lock of the version store | Counts, links, small records | Reading a map of a file |
| The stop of the vCPUs | Two cuts, where a version has both disks | Anything else |
