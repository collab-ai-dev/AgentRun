# Open questions: mounts and toolkits

| Field | Value |
|---|---|
| Status | Register. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The gaps that live mounts, toolkits and exports met once the node carried them through captures, restarts and moves, with the reading each took |
| Owner area | decisions |
| Depends on | [decisions/open-questions.md](open-questions.md), [node/mounts.md](../node/mounts.md) |

A part of [open-questions.md](open-questions.md). Each entry is a gap or a conflict that an implementation step met in this design; **Meanwhile** or **Reading taken** names what the implementation does until the owning page decides it.

## Found while asking the capture rules at every capture

### What becomes of an expired sandbox that its mounts keep from pausing

[lifecycle/pause-resume.md](../lifecycle/pause-resume.md#a-nodes-own-pause) said that an own pause never ends the
sandbox and is tried again without end, and [node/mounts.md](../node/mounts.md#captures) that a create refuses an
expiry whose pause the mounts' policy forbids. The engine asked every capture as a pause by a user, so the create
accepted it, the expiry's pause was refused at each sweep, and the sandbox ran on past its time until somebody killed
it. **Reading taken**:

- **Refused where it is asked.** The create, the take and a change of the lifecycle name the captures with no user
  present, and the policy answers for each: the API server before placement, the node before any side effect.
- **A last step.** A pause that the sandbox's own mounts refuse at its expiry ends the sandbox: at once where the policy
  never allows it, and 10 minutes after the deadline where a process holds a mount. The tenant loses the state of a
  sandbox whose time was over; the other choice gives a sandbox no end. A failure of the host is still tried again
  without end: the tenant can do nothing about it.
- **A snapshot holds no live mount.** Under `remount_on_resume` a snapshot kept the parent's NFS mounts, and each fork
  child hung on a server it could not reach. Refusing every fork and snapshot of such a sandbox was the other choice:
  the strict unmount that `detach_on_pause` has already costs a refusal only where a process holds the volume.

## Found while bringing an image to every start

### What a missing image costs a running sandbox

[node/toolkits-and-exports.md](../node/toolkits-and-exports.md) let the egress worker refuse an admission that names an image
it was not given. The node logged the refusal, and the sandbox ran on without DNS, TCP and live mounts because one toolkit's
file was gone. **Reading taken**: the worker serves the admission and answers I/O errors under that entry alone.

- **A start is refused, a run is not.** Before a guest runs, the node holds each image or refuses the start, so the entry of a
  new run is whole. Only a run that goes on can meet a lost one.
- **Descriptors are not kept.** The control process could keep each image open for as long as an admission names it, and a file
  removed by hand would do no harm until the process ends. It would hold a descriptor for each image in use to answer a fault
  that only an operator makes; the entry marked lost was taken.
- **Not mended in place.** The node does not fetch the image for a run that goes on: the next resume or export brings it.

### Whether an image is flushed

A flush after each fetch makes a create wait for the host's disk. **Reading taken**: no flush, and each image read again after a
new boot of the host, in the background, or by the first start that needs it.

## Found while building a toolkit from what a tenant names

### What a source's URL and the operator's list stand for

- **An escape in an S3 URL.** A key could be read as it is written, or with its escapes. **Reading taken**: `%XX` is a byte, and
  everything else stands for itself, so a key with a space may be written either way. A `%` that starts no escape is refused:
  taking it as it stands would make `100%.tar` and `100%25.tar` one key without a word.
- **A prefix ends at a `/`.** `s3://b/kits` as a directory lists `kits/`, never `kits-old/`. A prefix without an object fails its
  build: an empty toolkit is nobody's intent.
- **A host stands for itself.** An entry of the operator's list allows no host below it. Allowing those would widen what the
  entries of today permit.

### Whether a listing keeps to `dircount`

A `READDIRPLUS` names a bound for the names alone beside the bound of the reply. **Reading taken**: only the reply's bound is kept.
The client has room for the whole reply, and a page that ended earlier would cost it more calls.

## Found while bounding the mount server

### A start that outlives its caller

An acquire that ran out of its 30 s asked the daemon what became of it, was told "nothing", and freed the session, while the daemon
listed on and then served a volume that no row named. **Reading taken**: a disposition of its own, "underway", which records the
session `releasing`. A quarantine was the other choice: it would have closed a shared volume to every sandbox of the node until
the control process starts again.

### What a client is told of a link

`NFS3ERR_NOTSUPP` is what the protocol names for a server without links, and the Linux client hands it to the program as error 524,
which has no name. **Reading taken**: `NFS3ERR_PERM`, since `EPERM` is what `link(2)` and `symlink(2)` say of a file system without them.
Symbolic links are kept by now, except by a provider that keeps no attributes.

### Whether a cell takes the shared mount server

The page called the server unfit for production, and every node accepted it. **Reading taken**: a managed node needs a setting that
names the reason, and a standalone node does not, whose tenants are its operator's own.

## Found while making the mount server's end harmless

### Whether a server under a running guest is started again

The page said "never repaired" of every session under a live attachment, for the reason of one family: a vhost-user device has no
way to connect again. An NFS client has. **Reading taken**: a live mount's server is started again under its guests, by the node and
without asking them; a device's backend stays degraded.

### What makes a handle outlive the daemon

Numbers in the order of the listing changed with each start. **Reading taken**: the number of a file is the head of a hash of its
name in its directory, so nothing is written for the many files that a guest only reads. What a name does not tell is kept: a file
that was renamed or made here, a number that another file had already. A file that a client makes never takes the number of the
name, since a client may still hold that for a file of the same name that was removed.

### A listing without an order of names

A cookie of `READDIRPLUS` must mean the same after a restart. **Reading taken**: it is the file's number, and a listing is in that
order. A program that wants names in order sorts them, as with every file system whose directories are hashed.

### Another port rather than none

The recorded port may be taken when the server starts again. Waiting for it would hold the guest for as long as another process
lives. **Reading taken**: the server listens elsewhere and the forward of each guest follows, as after a pause that failed.

### Where the mount server's memory is counted

In the control process's unit, whose limit it shared, a large volume could end both. A unit of its own would be one more thing that
an operator starts and that the node cannot give a session to before it stands. **Reading taken**: a cgroup of the node's own, with a
limit that the node does not sell, and one setting. Its default of 1 GiB has room for about a million files in all; it is a design
goal, not measured under load.

## Found while running real guests over volumes

### When a stopped workload runs again after a restore

The page had the restore's seed let it run, before the guest had its new mounts. A program that opened a file in that moment met
an error, and one that writes in a loop ended. **Reading taken**: the first `MountNfs` after the seed ends the hold. No request and no
field were added: a hold is only ever taken for a capture that keeps a mount, so a mount always follows. Where none comes, the
agent ends the hold 60 s after the seed.

### What a paused sandbox needs before it leaves its node

Its pause did not wait for the stores, since it stays. A later move or archive did not ask either. **Reading taken**: both ask, the
move refuses with a retryable answer and the archive tries again. Waiting at every pause was the other choice: a store that is
down would then hold up pauses that never leave the node.

## Found while making a live mount cheap and faithful

### Where the bytes of a renamed file are until the store has them

A rename waited for a download, so that the cache had what the upload sends. **Reading taken**: the file keeps the key of the object
that has its bytes, the journal names it, and that object stays until the file is stored under its new key. So a rename costs its
caller nothing, whatever its size, and a directory may be larger than the cache.

### Whose object an upload without an answer left

The server compared the object's bytes with the file's, which a file that was written on no longer has. **Reading taken**: the
metadata of every object name the upload that stored it, by the session, the server and a number. That also tells an object of
this server under a name that the file has left from one of another writer, which stays.

### What a file with writes becomes when its object is replaced

With parts of a file in the cache, another writer may replace the object before the rest came. **Reading taken**: a file that
nobody wrote here becomes the new version, whole. One that has writes keeps them, over the new version, and is stored beside it as
any other conflict: its bytes were answered. To refuse its reads was the other choice; the program would lose what it wrote.

### Whose names an object's attributes have

Every tool has its own. **Reading taken**: those of AWS DataSync, File Gateway and FSx for Lustre (`file-permissions`,
`file-owner`, `file-group`, `file-mtime`, `file-atime`), with a link as an object that holds its target. One object with a
directory's attributes would save the look at each file, and two writers of the directory would replace each other's.

### What a listing says of a file that was not looked at

A listing of the store has no metadata, and to look at each file of a directory would make `ls` cost a request for each. **Reading
taken**: `READDIRPLUS` leaves the attributes and the handle out of such an entry, which the protocol allows, and the client asks for
those a program wants. Where the kind is sure all the same, the entry has attributes without a handle: the Linux client takes the kind
of them and nothing else, so a program that walks a tree needs no look at a large file or a directory.

A walk through small files still waited for one look after the other. The first 64 entries of a directory that is listed with the
kinds are looked at now, beside each other, and those of the directories after it. An `ls` of a directory with small files then costs
the store up to 64 requests, once; a provider with `keep_attributes = false` sends none.

### Which request finds what is in a directory

A listing with a delimiter shows a directory's own entries, and one without it everything below. **Reading taken**: the first use of a
directory asks for everything below it, and only where a page does not have it all for its own entries. A small tree then costs one
request in place of one for each directory, a large one a request more. A mount does the same for its root, so it is ready after two
requests at most.

### How long a listing holds

To list each open directory again on a clock costs the store most where the guest does least. **Reading taken**: only the directories
that the guest asked for since their last listing are listed again on the clock, and another one before its next use, once it is a
minute old. A store that is slow or away does not stop a program that reads names the server had: the older listing serves.

### What a handle needs to outlive the server

A handle was a number that came from a file's path, which the next server found again since it listed everything. **Reading taken**: a
handle names the directory of the file too, and the log beside the journal says where each directory is of which a client has a
handle. A line for every file would find it with less listing, and a walk through a large volume would write one for each. A client that
holds a handle in a directory too large to list gets `ESTALE`, and looks the path up again.

### What a server forgets

One process has the nodes of every volume of the host. **Reading taken**: above 400,000 nodes a volume forgets the directories asked for
the longest ago, since the store and a handle bring them back. A file with bytes in the cache goes only where names alone are not
enough. To refuse a large volume at its start, as before, was simpler, and kept the volumes out that need a live mount most.
