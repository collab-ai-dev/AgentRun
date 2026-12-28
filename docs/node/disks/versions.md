# Disk versions

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. Built in stages: the claim of a directory for one boot, the settling of a cut and the charge of scratch disks stand; the version store, the calls and the durable versions follow, and this page grows with each. |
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

## States

| State | Means | Ends when |
|---|---|---|
| `local` | On its node alone | A rule, a delete, its end time, the end of its sandbox, a reset or the loss of its host |
| `uploading` | To be durable. No rule drops it. As unsafe as `local` | It is durable or given up; a delete; its end time; a reset or the loss of the host |
| `durable` | A record in the control store and all objects at the origin | A delete, or its end time |

A version becomes durable only through its record in the control store. Nobody writes the state "lost": a list
computes it from whether the node is still admitted.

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

## Space

`max_bytes` is charged to the node's guest volume from the create on, running or paused, beside the root and the
data disk itself ([admission](../admission-and-capacity.md#what-a-node-sells)). The scheduler and the node compute the charge
with one function. A take asks for no room of its own, so the take of one tenant does not depend on what others
buy; only where a filesystem of the node is past the level at which it refuses all new data is a take refused
too. Past `max_bytes`, garbage is folded away before a version is dropped that a rule still holds: the blocks of
a dropped version stay in the chain of the next one until a fold leaves them out, so a drop alone gives back
nothing.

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
