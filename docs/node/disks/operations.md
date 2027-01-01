# Local delta engine

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The engine that a VMM runs over a local delta: reads, full and partial writes, zero and discard, flush, range concurrency, the `io_uring` threading model, buffer ownership, short I/O, ENOSPC, cancellation and shutdown, multi-queue drives, allocate-ahead, and a partial write over a remote inherited block |
| Owner area | storage |
| Depends on | [node/disks/format.md](format.md), [node/disks/chains.md](chains.md), [vmm/firecracker.md](../../vmm/firecracker.md#local-cow-engine), [vmm/cloud-hypervisor.md](../../vmm/cloud-hypervisor.md#local-cow-engine) |

## Where the engine runs

The engine is a library that both VMMs link. A writable drive opens it with the engine type
`LocalCow`. The engine runs on the thread that serves the drive's queue: the VMM thread for a
single-queue drive, or one worker thread per queue for a multi-queue drive. It needs no other
process: no remote process, no block device and no reflink.

A drive is attached by the path of a symlink in the VM's run directory that points at the writer.
The engine opens the writer read-write and takes `flock(LOCK_EX | LOCK_NB)` on it, so no second
engine writes a delta that a VMM writes. It opens a second `O_DIRECT` descriptor of the writer by
path when the header says `payload_cache = direct`. It opens each parent read-only, by its file
name in the writer's directory, and takes no lock on it. Ancestors are always read through the page
cache, which every child of one ancestor shares. Every descriptor closes when the engine drops; the
lock goes with the last descriptor.

## Requests

| Virtio request | Engine operation |
|---|---|
| `IN` (read) | Read into the guest's buffers |
| `OUT` (write) | Write from the guest's buffers |
| `FLUSH` | Flush ([Flush](#flush)) |
| `DISCARD`, `WRITE_ZEROES` | Zero: owned zero of the blocks |
| `GET_ID` | Answered by the VMM |

A drive offers `VIRTIO_BLK_F_SEG_MAX` with `seg_max` 254 (the queue size less two) and
`VIRTIO_RING_F_INDIRECT_DESC`, so a guest sends a large non-contiguous request in one chain
([vmm/firecracker.md](../../vmm/firecracker.md#local-cow-engine)). A drive tells the guest a
logical block size of 4096 bytes. A drive offers discard and write-zeroes of at most 128 MiB per
request, so no one request holds those behind it for long. Every request's offset and length are
multiples of 512 bytes and end within the disk, or the request is refused.

**An engine runs up to 128 requests at once, and each has at most one kernel operation in flight.** The
VMM admits the requests of one drain of the guest's queue, which starts nothing, and dispatches the
engine once at the drain's end: one kernel entry starts them all. A request is a small state machine.
Its next step (the next run of contiguous blocks of one owner; the write after an edge was read; the
record after a write) is asked for as the operation before it completes, and who owns a block is
looked up then and never at admission, so a request that waited behind a zero sees the zero. This
keeps a request free of allocation; a request whose blocks no layer touched reads the rest of a
16 MiB map page in one run. What the completions of one wake start enters the kernel once, too.

**Direct or buffered, per request.** The writer's payload is opened twice, with and without
`O_DIRECT`. A request uses the direct descriptor only where its file offset and every buffer of its
vector meet the filesystem's direct I/O alignment (`statx` `STATX_DIOALIGN`: memory alignment and
offset alignment; the probe refuses an alignment above 4096); any other request uses the buffered
descriptor, which the kernel keeps coherent with direct I/O. Sealed deltas and the base are read
buffered, so their page cache is shared by every engine over them. **A node's disk writers use the direct payload
and flush `order`; memory layers, part fills and handoff flats use the buffered payload.** Against a buffered
payload a disk writer's direct payload ran mixed I/O at QD32 22-65 % faster and sequential writes about 2.2 times,
cut the worst write latency at random QD32 from 234-303 ms to 13-19 ms and kept the guest's writes out of its cgroup's
page cache; it is 24-40 % slower on mixed I/O at QD1 (M-85).

### Read

1. Split the request at block boundaries.

2. Look up the owner of each run of blocks: the writer's map, then the chain index of the writer's
parent (mapped read-only), else the base. A map page of 16 MiB in which neither the writer nor a
sealed delta owns a block is one step; elsewhere owners are compared eight blocks at a time.

3. Read each run from its owner: `data` from the writer's payload; a sealed delta's block from its
payload; a base's block from the base file or device; `zero` filled with zeros in the guest's
buffer, with no I/O.

4. Mark the request's whole guest range dirty in the VMM's dirty record **when the engine admits the
request and again when it completes**, whether the read succeeded or not
([node/memory/capture.md](../memory/capture.md#the-device-dirty-record)).

A read holds no block range; it orders only against started changes that overlap it.

### Full-block write

1. Hold the blocks shared ([Range concurrency](#range-concurrency)).

2. Write the guest's data at `payload_offset + offset`.

3. On completion, record the blocks `data` in the in-memory map.

No metadata is written: the allocation records the ownership ([format.md](format.md#ownership-map)).

### Partial-block write

A write whose start or end is not on a block boundary does a read-modify-write of the one or two
blocks it covers in part, its edges. The blocks between them are written from the guest's memory and
copied nowhere:

1. Hold every block of the request alone.

2. Read the **two edge blocks** (the first and the last, where each is partial), one after the other,
from their current owner into engine-owned memory, **the writer's own payload included**: a block the
writer already owns still holds bytes the write keeps. The middle blocks need no read.

3. Copy the guest's bytes over the edges.

4. Write the whole range to the payload in one vectored write: the first edge, the guest's memory, the
last edge. It is a direct write where the guest's memory meets the alignment.

5. On completion, record the blocks `data`.

The worked example is in [format.md](format.md#a-partial-write-over-an-inherited-block).

### Zero and discard

An aligned zero:

1. Hold the blocks shared.

2. If every block is already `zero` and no zero of this engine has failed, complete at once.

3. Set the blocks `zero` in the in-memory map, then write **the map bytes of these blocks only**
(offset `HEADER + first block`, one byte a block), never a whole map page: two queues' zeros in
one map page then lose nothing of each other, whatever order their writes land in.

4. Punch the payload range with `FALLOC_FL_PUNCH_HOLE | FALLOC_FL_KEEP_SIZE`, only where a block was
`data`, or after a zero of this engine failed.

5. Answer the guest.

**A failed zero reads as zero**: its blocks were set `zero` before its writes, as a guest may read a
zero that failed. It marks the engine, and every later zero writes its map bytes and punches again,
because the payload of blocks that read as zero may still be allocated, which a rebuilt map would
read as data.

A zero whose start or end is not on a block boundary holds its blocks alone and does a
read-modify-write of its edge blocks, which become `data`; the whole blocks between them become owned
zero.

The worked example is in [format.md](format.md#a-zero-over-older-data).

### Flush

| `flush_policy` | A flush |
|---|---|
| `order` (every guest disk of AgentRun) | **Completes as its turn comes and waits for no request that runs.** It covers the writes that completed before it, which the file already holds; a barrier would stall its queue for nothing |
| `sync` | An `fdatasync` of the writer (`IORING_OP_FSYNC` with `IORING_FSYNC_DATASYNC`), started once every request before it ended. **A failed sync makes the engine fatal**: every waiting and later request fails, and a seal or a switch is refused, because the sync may have lost what the guest saw complete |

## Range concurrency

The engines of one drive's queues share one image and one in-memory map. The map takes 4 KiB for each
16 MiB of the disk that a change has reached, so its memory, a reopen and a cut follow what the
writer changed and not the size of its disk. Before a change starts it
**holds** its blocks in the writer's map. The hold bits live in each block's byte of the live map, in
memory only: bit 7 holds the block alone, bits 2 to 6 count shared holds, the low two bits are the
ownership value. An engine orders its own overlapping changes, so a block has at most one shared hold
for each engine: **at most 31 engines share one image**, and a node refuses to start with a disk queue count above
31, or above 30 on Cloud Hypervisor, whose drive shares the image beside its queues ([D-26](../../decisions/register.md#deviations-from-sandbox-lab)).

| Change | Hold |
|---|---|
| A partial block, a zero | Alone: no other change of the blocks runs at once. A zero owns its blocks before its record and its punch are done, so another queue's zero of them waits until they are |
| A write of whole blocks | Shared among whole-block changes |
| A read | None |

A hold is taken whole or not at all: on a conflict the engine releases what it took. A change that
finds a block held by an incompatible hold waits in its engine and tries again after 20 µs (about one
direct write of a block, which is about as long as the holder has left). The wait holds no thread:
the engine arms a timeout on its own ring. **A single-queue image takes no hold**: holds start when a
second engine attaches. (A Cloud Hypervisor drive shares its image at open, so its engine holds blocks even with one queue;
the result is the same.) Within one engine, requests start in arrival order; a read waits only for
started changes it overlaps, a change waits for any started request it overlaps, and a request that
must wait stops the ones behind it (head-of-line). Two writes of one block from two queues are ordered
by the guest: the device answers each separately, and the guest's own ordering decides which lands
last, as on real hardware.

## The ring and buffer ownership

| Parameter | Value |
|---|---|
| Ring depth | 128 entries per engine, one for each request; no polling thread, no registered files, no restriction |
| Engine-owned memory of a request | None, or the two edge blocks of a partial one (8 KiB); an engine keeps four such pairs for its next partial requests |
| Ring of the calling thread, for what is no request (a header, a page of the chain index at its first touch, a seal, the child of a cut) | 2 entries, one call at a time; it takes no completion of a request |
| Largest request that uses retained guest memory and allocates nothing | 64 MiB |
| Retained request slots of the VMM adapter | 128 |
| Recently allocated-ahead chunks remembered | 32 |

- The engine submits reads and writes as `IORING_OP_READV` and `IORING_OP_WRITEV` straight into
guest memory. The VMM retains guest memory (a reference to its mapping) for each request until the
kernel completes it, so a request's buffer stays valid after the guest's queue moves on, and a
restore or a shutdown cannot unmap it under the kernel.

- An edge block is owned by the request until its completion is reaped; it is never reused while a
submission names it.

- The engine's ring registers no restriction: it submits a timeout for its retry, and no other process shares it. (Firecracker's own block engine,
which serves a drive with no copy-on-write file, restricts its ring to read, write, readv, writev and fsync on fixed files.)

- The engine enters the kernel only with submissions queued, or to wait in a drain. The completion
queue has twice the ring's entries, more than an engine has in flight, so it never overflows.

- The engine's completion eventfd is the device's notifier: the VMM's event loop wakes on it. The VMM
reads it before it takes the first completion of a wake and never after the last, so no completion
goes unseen. The engine writes it itself for a request that ended with no operation (an order flush,
a read of zeros).

- **No engine sleeps on a queue's thread.** A change that waits for another queue's blocks has a
timeout on the ring, and a kernel that takes no submission is asked again at the next wake. The
VMM's thread filters allow the engine no sleep.

- With no slot free, a request stays in the guest's available ring and counts as throttled; it is
taken again when a slot frees.

## Errors

| Condition | Engine behavior | Guest sees |
|---|---|---|
| A completion shorter than asked | **The request fails alone with `EIO`**; nothing is resubmitted. Its blocks stayed held, so nothing overlapping started, and a data write changes the map only when it completes | `VIRTIO_BLK_S_IOERR` |
| `EAGAIN` on a completion | Issued once more with `IOSQE_ASYNC` (some kernels answer `EAGAIN` for direct I/O on a busy inode); a second `EAGAIN` fails the request | Nothing, or `VIRTIO_BLK_S_IOERR` |
| `ENOSPC` or `EDQUOT` on the payload | Fail the request; the block keeps its old owner (no partial ownership) | `VIRTIO_BLK_S_IOERR` |
| `EIO` from a parent or a device base | Fail the request | `VIRTIO_BLK_S_IOERR` |
| A failed sync flush | The engine is fatal: every waiting and later request fails | `VIRTIO_BLK_S_IOERR` |
| A write of the seal (its map pages or its sealed byte) that completes with an error or short, such as `ENOSPC` on a map page in a hole | The seal fails and the update is refused; the engine runs on, the writer stays marked changed, and the next seal writes again. The cut or pause is refused with nothing lost | Nothing to the guest |
| A kernel that refuses the engine's submissions for now (`EAGAIN`, `EBUSY`, `ENOMEM`) | They stay queued and are given again at the next wake. After 100 ms, or at once for any other error, the engine is fatal: the requests the kernel never took fail, those it holds end by themselves, and nothing starts any more | Nothing, or `VIRTIO_BLK_S_IOERR` |
| The same for a call on the thread's own ring (a seal, a page of the index) | Asked again for 100 ms, then the call fails and nothing is in flight. A call the kernel took is waited for until it completed, so its buffer is never freed under it | A read whose index page failed: `VIRTIO_BLK_S_IOERR`; a seal: the update is refused |
| A failed zero (its map write or its punch) | That request alone fails; the engine runs on. A zero records its blocks before its map write and its punch, so a failed zero reads as zero | `VIRTIO_BLK_S_IOERR` for that request |
| A request that names memory outside the guest | Refused before submission | `VIRTIO_BLK_S_IOERR` |
| A malformed descriptor chain (indirect table not 16-aligned, wrong length, nested indirect) | The request is refused | `VIRTIO_BLK_S_IOERR` |

A base must be exactly the disk's size: a raw base file of another size, or a device base whose
`BLKGETSIZE64` differs, is refused at open. A full filesystem never corrupts a delta: a write either
allocates and completes, or fails with the block's ownership unchanged.

## Cancellation and shutdown

- **Settle.** Before a seal or a switch, the VMM settles the drive: it drains the engine's
completions for a bounded time ([chains.md](chains.md#bounded-drain)), then publishes every completion to the used
ring. A request still held after the bound refuses the seal or the switch, and the drive keeps
its writer ([chains.md](chains.md#bounded-drain)). A seal or a switch is refused while the engine is
fatal or holds any request that is pending, started, or completed and not yet taken.

- **Reset.** The guest may use its memory again once a device reset is answered, so the VMM drains the
engine first: requests that did not start fail and never run, those that run end by themselves.

- **Shutdown.** An engine that drops discards what did not start and waits for every operation the
kernel holds before the ring's memory is freed; the retained guest memory is released after the engine.

- **Process death.** A VMM that dies leaves the writer with its allocations and recorded zeros.
The next open rebuilds the map from them ([format.md](format.md#ownership-map)).

## Multi-queue drives

A drive with `num_queues` > 1 (at most 4, and not above the guest's vCPUs) runs one engine per queue,
each on its own worker thread, over one shared image. A drive with one queue runs its engine on the
VMM's own thread. Queue 0 opens the image; the others attach to it and share its files and its map. On
Cloud Hypervisor the drive itself opens the image and every queue attaches; the drive's engine only
takes part in updates and has no ring for requests.
Shared changes hold their blocks ([Range concurrency](#range-concurrency)).

A seal or a switch of a multi-queue drive:

1. The VMM pauses every worker (each settles its queue, bounded as above) and waits for all of
them, so the cost is the slowest worker's.

2. The VMM hands the update to each worker. Firecracker is told a path alone, and tells a seal from a switch by asking
whether the path is the file that the engine serves: by the engine's descriptor, never by the path it was opened by. The
engine of a queue that is a switch behind holds the writer the drive left, whose name a cut removed
([chains.md](chains.md)); it answers a switch to the drive's own writer, which the image takes as its seal.
An engine that still runs a request is refused the join. Each engine joins a shared gate: one atomic word holds the
count of engines attached (bits 0 to 19), the count of engines joined (bits 20 to 39), and the flags applying,
mutated and superseded above them. Creating an engine attaches it and dropping it detaches it. An update begins only
when every attached engine has joined; a lone engine that is not the drive's only engine refuses the update. A
switch's child word starts as (engines attached, engines attached − 1). Ending an update that sealed clears mutated;
one that failed keeps it, so the next seal writes again.
The last engine to join applies the change; a switch seals again if any engine changed the writer
after the seal. It opens the child while the queues wait: a child that nobody wrote to is proven
empty by one `SEEK_DATA` after its header, whatever its size (0.7 ms for the whole switch of a disk of
1 GiB and 2.3 ms for one of 256 GiB, each with 200 blocks written since the last cut, M-392); one
that holds anything there is read as a reopen reads it, and refused if it owns a block.

3. The VMM resumes every worker; each leaves the update before its next request, and on Firecracker as it resumes. An
engine that has not left holds every file of the chain that the drive left open: on a queue that stays idle, a fold of those
files would free nothing.

4. A held request on any engine refuses the update, and the drive stays as it was.

The gate lives only in the VMM's memory. The only durable step of a seal or a switch is the writer's seal, which the applying
engine writes as its map pages and then the `sealed` byte; a switch's child image and each engine's move to it are memory. A
VMM that dies with the gate partly joined therefore leaves no partial switch: the writer is unsealed (unchanged, or with some
map pages written) or sealed, and the child holds at most the writes of engines that had moved to it
([chains.md](chains.md#recovery)).

Workers mark guest pages dirty from their own threads, so the dirty record is taken word by word
atomically ([node/memory/capture.md](../memory/capture.md#the-device-dirty-record)).

## Allocate-ahead

A writer created with `allocate_ahead = k` allocates chunks of 2^k blocks as unwritten extents
(`fallocate` with `FALLOC_FL_KEEP_SIZE`, through the ring). Only a direct payload allocates ahead, and
only a write **smaller than one chunk** triggers it, into chunks that hold no `data` block and are not
among the 32 chunks this engine allocated last. A failed allocation is ignored: the write allocates
its own blocks. Unwritten extents own nothing, so they read as `inherit`, and a rebuild must not take
them for data ([format.md](format.md#ownership-map)). A chunk lets the first writes of several queues
into one region run together, and keeps a region's extents contiguous. The default chunk is
`local_cow.allocate_ahead_kib` (32 KiB); it costs at most about 7% more disk on measured images,
where the guest writes no more of a chunk. Allocating ahead for large writes lowered their rate and
raised their tail, so large writes allocate their own blocks. Evidence (sandbox-lab), M-79: random writes at QD32
on four Cloud Hypervisor queues ran 477 MiB/s (p99 7.2 ms) with none, 423-430 at 8 KiB, 919-952 at 16 KiB,
1,237-1,242 (p99 1.0-1.1 ms) at 32 KiB and 1,273 at 64 KiB, for a worst extra disk of 1, 3, 7 and 14 %; one
Firecracker queue 742 against 899. Allocating ahead for every write cut fresh 128 KiB sequential writes from
3,360-3,540 to 3,311-3,327 MiB/s and raised their p99 from 8.0-8.5 to 12.3-13.3 ms. The range is 8 to 1,024 KiB, a
power of two, or 0 for none.

## A partial write over a remote inherited block

Where the base is a served read-only device ([roots.md](roots.md#served-bases)), an inherited block
may not be on the node yet. A partial write reads the inherited boundary block from the device,
which the remote process fills on demand:

| Rule | Statement |
|---|---|
| Ordering | The write waits for the inherited block's read; it holds the block exclusive meanwhile, so no other change of the block runs |
| Backpressure | The read takes a demand place in the remote process's scheduler ([artifacts/remote-reads.md](../../artifacts/remote-reads.md#the-request-scheduler)); the guest's queue slot stays held, so a guest that writes many cold partial blocks is slowed by its own misses only |
| Deadline | The read waits at most `remote_read.guest_read_deadline_secs` (30) |
| Error | A read that fails or passes its deadline fails the write with `VIRTIO_BLK_S_IOERR`; the block keeps its old owner |
| Full-block writes | Never read the base: a full-block write and a write to an owned block stay local and never wait for the remote process |
| Remote process restart | Inherited reads wait in the kernel until the new process takes the device back; full-block and owned writes go on |
