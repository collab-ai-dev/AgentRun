# Toolkits and exports

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | A tenant's read-only file trees on a node: the build of a toolkit image, distribution and eviction of images, toolkit mounts at a start, exports into a running sandbox, the export server, captures, restores and moves, invariants and bounds |
| Owner area | node |
| Depends on | [node/network/egress-workers.md](network/egress-workers.md#forwards), [contracts/api/toolkits.md](../contracts/api/toolkits.md), [artifacts/formats.md](../artifacts/formats.md#publication-root), [guest/linux-agent.md](../guest/linux-agent.md) |

## What a toolkit is

A **toolkit** is a tenant's tree of files built once into a read-only EROFS image. A sandbox uses it in two ways:
a create names it as a **toolkit mount** at a guest path, `ro` or `rw`, for the sandbox's life; an **export** call
adds it, read-only, under the sandbox's export path while it runs. Both reach the guest from one export server in
the sandbox's egress worker, over NFSv3 on the guest's own network. **No VM holds a device for a toolkit**, so any
template serves toolkit mounts, and a create with them may take warm stock.

Evidence (sandbox-lab): on a shared host a toolkit mount added about 12 ms to a take and 6 ms to a restore
([provenance.md](../provenance.md#measurements), M-12).

| Bound | Value |
|---|---|
| Toolkits per tenant | 5 |
| Image size | 20 MiB |
| Source size | 64 MiB |
| Entries in a source | 65,536 |
| Build deadline | 300 s |
| Toolkit mounts per sandbox | 8 |
| Exports per sandbox | 16 |
| Export table entries per admission | 24 |

## Build

1. The API (`POST /v1/toolkits`, [contracts/api/toolkits.md](../contracts/api/toolkits.md)) takes the source key out
of the request before anything else reads it, checks the source's host against the operator's allow list, picks
a node that states `build.toolkit` by the operation's ID, so that builds spread over the nodes and a repeated request finds the
same one, records the build operation with the
toolkit's row in one store transaction (its request digest holds no key and no query; its plan keeps the build with
no key and no query and, where the API servers hold toolkit seal keys, the whole source sealed under the first,
which the store erases when the operation ends), sends the build with the key to the node, and answers `202`. Where
the plan keeps the sealed source, a send that gets no answer or a retryable refusal is answered `202` too: the
settlement worker sends the build again.

2. The node's control process finds the source's one host by the function the API used, refuses it unless the build's allow list names it, and writes the source to the build's directory as it arrives, at most 64 MiB, holding at most a few small files of it in memory. It resolves the host
through a resolver that answers no denied address, refusing a denied address literal, following no redirect,
and signing an S3 request with SigV4. Denied is what the node's guests never reach ([enforcement.md](network/enforcement.md#the-deny-set)): the node itself, the instance's
metadata, and each private range that `network.internal_allow_file` does not open. The connector asks the resolver once, so the address that was checked is the
address that is dialled. An S3 prefix is listed and written as a tar stream in the listing's order, each object mode 0644;
objects of at most 256 KiB are read 8 at once, a larger one alone as it is written.

3. It starts `agentrund toolkit-build` with the bytes as they were fetched as standard input and no key, in a work
directory it gives to the account `agentrun-build`. The child confines itself as a layer's encoder does
([artifacts/template-images.md](../artifacts/template-images.md#the-layer-encoder)), with a heap of 512 MiB, before it
reads its input; then it unpacks the archive (the control process opens none; a gzipped one is read to its last member)
and filters the entries into one tar stream: it refuses an absolute path, a `..` component, a whiteout's name anywhere
in a path, a device node, a FIFO, a hard link to a name not written before it, a path two entries name, an entry below a
name that is no directory, a name that is not UTF-8, longer than 4,095 bytes or with a component longer than 255, and an
archive that stops without its end mark, for a cut one reads as a shorter one. It makes each unnamed parent 0755, which
an entry after it may still name, clears setuid and setgid, writes the publication's owner, and stops at the bounds. The
child is ended at the build's deadline. An attempt has a directory of its own,
`<artifact_root>/toolkits/.builds/<operation>.<attempt>`; what a killed control process left of builds and fetches goes
when the next one starts.

4. The child writes the EROFS image of the stream itself: blocks of 4,096 bytes, no inline data, all times of the image
0, and as its UUID the UUIDv5 of the operation's UUID bytes in the OID namespace, so a build again makes the same bytes;
the label names the recipe (the superblock has no field for it). The image's profile is then checked: block size 4,096, no
inline data, no extra devices, which is the plain layout the export server's user-space reader handles. A child that
exits non-zero fails the build whatever the image is.

5. The control process refuses an image past the bound, stores it in the durable origin under its digest, and
keeps it. The result goes after an hour, long before the object is old enough for a collector to take.

6. The settlement worker reads the result from the node and settles the toolkit `ready` or `failed`. A node that
keeps no result of a build whose sealed source the worker opens is sent the build again, as recorded and with the
source opened, until the build's deadline; otherwise a node that keeps no result 30 s past the start fails the
build. A build that its node still runs 60 s past the deadline, or a node that answers nothing by then, fails too, and
the tenant may publish again. Where the build's node left the cell, the worker sends the build to another that states
`build.toolkit`, again by the operation's ID: the same recipe makes the same bytes, whichever node runs it.

## Distribution

| Path | When |
|---|---|
| Warm-up | Before a node joins its cell, its warm-up fetches the pushed set (optional) |
| Push | The template-target push names toolkits; the node fetches each image it lacks, one at a time, and retries a failed one |
| Start | A create, take, restore and cold boot hold each image before the network admission, one flight per digest; of those the node lacks, up to 8 are fetched at once. The node asks the page cache for the image as it hands it to the worker, so the guest's first read waits for no disk |
| Resume | The node holds each image the row names before anything of the resume is written, within 10 s: without one the sandbox stays paused, and the caller is told why |
| Export | The export call fetches the image before it locks the sandbox, so a kill or a pause never waits for a slow origin |
| Move | The target's hold of room fetches the sandbox's images while the rounds run; the stop fetches none |

**Every fetch reads the durable origin and checks the SHA-256 of what it read before it keeps the file**; no peer
serves an image. The origin is read at the physical copy the build stored, `objects/<digest>.<copy>`: the store keeps the
copy with the toolkit, and the push, each mount of a start and each export carry it to the node. Images live under `<artifact_root>/toolkits`, one whole copy per digest. An image of no bytes or of more than
the bound is refused unread. A fetch that fails removes its partial file and fails each start that waited for it, retryable
where the origin's failure is; a start waits for another's fetch no longer than its own deadline, and the fetch goes on for
the rest.

| What a fetch meets | Answer |
|---|---|
| The origin does not answer | Retryable |
| The origin holds no such object, or another under its key: the node asks it once, after the fetch failed | `artifact_unavailable`, not retryable |
| Bytes that are not the digest | What the remote process holds of them is given up and the origin is read once more; then `artifact_unavailable`, not retryable |

The last two are lost images: `agentrun_toolkit_images_lost_total{cause}` counts them, and an operator is told.

**Nothing flushes an image**, since a create would wait for the disk. So after a crash of the host a file may have its length
and not its bytes. The directory names the boot of the host its images were last whole in. At a start of the node in another
boot, each image is read again in the background, and before its first use if a start needs it sooner; one that is not its
digest is removed and fetched again.

The node keeps an
image while a local sandbox or checkpoint names it, while a build reports it, and while the push names it; every
10 minutes it removes any other image older than an hour. A hold makes the image as new as now, so one that a start has
just found is still there when the start's row names it.

## Toolkit mounts at a start

1. The API server resolves each toolkit among the caller's in its catalog: a toolkit still building answers a
retryable conflict (another replica may hold it ready); a failed or deleted one is a conflict; another tenant's
is not found. It refuses two mounts of one toolkit, more than 8, a path set that fails the path check, and a
create from a checkpoint (which takes the checkpoint's). **Mount *i* takes index *i*.**

2. The node checks them again, refuses a warm stock build that names any, and refuses a start whose guest has no
open native network.

3. It holds each image, then admits the network with the export table, whose entries name each image by digest; the
channel hands each image to the worker as a read-only descriptor before the admission that names it.

4. After the live mounts, the agent mounts the tree of toolkit mounts read-only at
`/run/agentrun-storage/toolkits`, then each mount: a read-only bind for `ro`; for `rw`, an overlay whose upper is
on the root's disk under `/run/agentrun-storage/root/toolkit-uppers`, with
`index=off,metacopy=off,redirect_dir=nofollow,xino=off`, so the upper is a plain tree that a copy can carry to any disk, and
with `nodev`, which an overlay does not take from the tree below it. The upper's root gets the attributes of the toolkit's
when it is made; an upper that is there (a guest that boots again over its disks) keeps what its user gave it. Where the
path has a mount already, the agent keeps it only if it is this toolkit's; it covers a `tmpfs` and refuses anything else.
A tree is mounted NFSv3 read-only with `addr=<gateway>,vers=3,proto=tcp|tcp6,port=2048,mountaddr=<gateway>,mountvers=3, mountproto=tcp|tcp6,mountport=2048,<cache>,nocto,noacl,hard,nolock,rsize=1048576`; `<cache>` is
`acregmin=3600,acregmax=3600,acdirmin=3600,acdirmax=3600,lookupcache=all` for `/mounts` and
`acregmin=3600,acregmax=3600,lookupcache=positive` for `/exports`. Without `nolock` and a `mountport` the client would
ask for the lock manager and the port mapper, which the server does not serve.

5. Where the sandbox has an export path, the agent places a read-only placeholder there. A sandbox that has exports
already (its kernel booted over a checkpoint's disks, or it was created from a checkpoint) gets the tree of exports in its
place: each export is looked up through it before the sandbox is called running. Where the policy was revoked meanwhile, the
exports wait for the network that an update opens.

**The path check** (one function the API server and the node both call): no two guest paths of a sandbox's toolkit
mounts, export path, live mounts and mount slots are equal or nested, and none is under a reserved prefix.

## Exports

`POST /v1/sandboxes/{id}/exports` names a toolkit and a directory name. The owner runs it as an operation of the
sandbox, so an export never overlaps a capture.

| Case | Answer |
|---|---|
| The same toolkit and name again | The exports as they are |
| The toolkit under another name, or the name for another toolkit | `409` |
| No export path, not running, or 16 exports held | `409` |
| A move in progress | Retryable `archive_settling`, at once: the rounds of a move hold the sandbox for as long as they take, and the node it moves to takes the export |
| Another operation of the sandbox that goes on past the call's time | Retryable `network_unavailable` |

The owner fetches the image, writes the export into the sandbox's row, adds the entry to the worker's table, and
has the agent mount the tree of exports at the export path at the first export. The answer is the export path and
every export. No call removes an export.

The row is the one source of the table. Every statement of an admission takes it from there: a policy update, a
resume, a restart, a worker's next connection. The node notes an entry as one to state before it asks the worker, so
an entry whose answer was lost, or that found no connection, is in the next statement. The worker adds what its table
lacks and refuses a statement that lacks an entry it serves.

**A lost image costs its entry and nothing else.** An admission may name an image that the node does not hold any more: a file
that was removed by hand, before the worker's next connection. The worker serves the admission, its network and its other
entries; the files of the one entry answer `NFS3ERR_IO` until the image is handed over again, by the next export or resume.
`agentrun_egress_export_images_lost_total` counts these. An export that adds an entry for such an image is refused instead,
since its caller waits for an answer.

## Export server

The guest's client connects to port 2048 on its gateway. The worker serves the flow itself; no egress policy applies.
It answers the MOUNT protocol for `/mounts` and `/exports` and every NFSv3 read procedure from the images; every write
procedure answers `NFS3ERR_ROFS`; it checks the guest user's permissions with `AUTH_SYS`.

A file handle is 29 bytes: a file's is `0x01`, the entry's index (u32 big-endian), the first 16 bytes of the image's SHA-256, and the inode number
(u64 big-endian); a tree root's is `0x02`, the tree (u32 big-endian: 0 `/mounts`, 1 `/exports`) and 24 zero bytes. A handle whose index is
missing or whose digest prefix differs answers `NFS3ERR_STALE`. There is no secret in a handle: the digest prefix is its check. `fsid` is a constant
of each tree: `0x7362786d6e740001` for `/mounts` and `0x7362786578700002` for `/exports`. The READDIR cookie verifier is always
0. A file's ID is `((entry index + 1) << 32) | inode number`, and a tree root's is 1. A tree root lists `.`, `..` and its
entries with cookies 1, 2 and each entry's index plus 3; an image's directory gives each entry the cookie of the position, in
the directory's data, of the entry after it, and a directory that omits `.` lists it last, at the position of its size. So
file IDs, attributes and listing cookies are functions of the image.

A tree root's attributes follow from the number *n* of its entries: *n* + 2 links, a size of 4,096 × (*n* + 1), and *n* seconds
for each of its times. A guest's kernel keeps a directory's listing until these change, so it lists `/exports` again after an
export came, at its next check of the attributes (30 to 60 s; a name it never saw is looked up at once). The number is enough as
a version because no entry leaves a table. Every answer about a root states the same attributes, that for the `..` of an image too.

Bounds: a call record of at most 8 KiB, a `READ` of at
most 1 MiB (the mounts' `rsize`), a listing of at most 1 MiB and, where it carries attributes, of at most 1,024 names, a reply
of at most 1 MiB + 4,096 bytes. `FSINFO` names 1 MiB for a listing too, and answers the properties `LINK`, `SYMLINK`
and `HOMOGENEOUS`; the MOUNT program serves `NULL`, `MNT`, `UMNT`, `UMNTALL` and `EXPORT`. **Two nodes with the same image answer the same handles**, so a guest's open
files, mappings and listings stay valid across a pause, a resume and a move. Each connection has at most 4 requests
in flight. **A short answer that the host's memory holds is given at once**, on the thread of the worker's flows: a call that
is no listing and reads at most 64 KiB, all of it in the page cache (`preadv2` with `RWF_NOWAIT`), which costs less than the
way to another thread and back. After 8 such answers in a row a connection lets the other flows go on. Every other call runs
on the blocking pool, 4 in the process, as does the first one of an image, which opens it. 300 small files read by a kernel's
client on the same host take 64 ms so, against 87 through the pool, and the worker 16 ms of processor time against 32 (M-384).
An execution has at most 2 requests that read or whose reply is not written to its guest yet, so a guest that takes no reply holds up its own reads and no other guest's, and at
most 2 replies of it (1 MiB each) exist. A connection whose guest takes nothing of a reply for 30 s ends, and its requests and
their replies with it; a client that lives connects again and repeats them. The connection sets `TCP_NODELAY`,
and each reply leaves with its record marker in one vectored write: a marker sent alone is a small segment the host
holds until the guest acknowledges the one before, and a guest delays that acknowledgement.

**What a request costs.** A request reads the table that is served when it comes. No image is read while the tables are held, nor
opened when the control process hands it over: an admission that begins, changes or ends beside a slow disk waits for none of it,
and neither do the worker's flows. A `LOOKUP` halves the directory's sorted blocks (some ten reads of 4 KiB in a directory of
65,536 names, no allocation), an inode is one read, a listing begins at the block that its cookie names and ends when the reply is full, and a `READ`
goes from the image to its place in the reply, whose size is that of what the file holds.

**What the reader refuses.** An image whose features go past zero padding (files in chunks, a device table) is refused as it is
opened, and the builder checks the same of what it wrote. A directory block whose names do not rise, or hold a `/` or a NUL,
answers `NFS3ERR_IO`: a search in it would miss a name that is there. A node that the image does not hold is a stale handle, and
a disk that does not read is `NFS3ERR_IO`.

## Captures, restores and moves

| Event | What happens |
|---|---|
| Pause, snapshot, fork | The checkpoint's row keeps the toolkit mounts, export path and exports; a publication names each image in its objects and in the root, and the checkpoint's store row indexes each image |
| Resume, restore elsewhere, fork child, create from a checkpoint | The start takes the checkpoint's toolkit mounts and exports, holds each image before its guest runs, and serves the same indexes. A sandbox's record and its restore specification state them too, each with the copy of its image, and a restore of a specification takes those |
| Template publication | Refused for a sandbox with a toolkit mount or an export path |
| Collection | A deleted toolkit's image stays in the origin while anyone may mount it. The node claims each image that a sandbox or a checkpoint of its own names, and each one a start, an export or a move used in the last hour, since no row may name that yet. The commit of an archive, a replica, a snapshot or a fork source lists the images beside the objects its publication sent, each at the copy its build stored, so the store reaches them for as long as that record lives. A commit whose image the origin no longer has is refused like any other lost copy |

## Invariants

1. A node serves an image only from a whole local copy whose digest it checked, in this boot of the host.

2. Mount *i* has index *i*, and an export takes the count of entries before it: a guest's handles carry the index.

3. No record keeps a source's key or the query of its URL.

4. A guest's write to a toolkit never reaches the server: the image is shared by every sandbox of the node, and an `rw`
mount's upper is the guest's.

## Open work

A create's fetch of an image runs before its VM's restore, not beside it
([decisions/open-questions.md](../decisions/open-questions.md#toolkit-fetch-overlap)).
