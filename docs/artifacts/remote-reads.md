# Remote reads

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | How a node reads bytes it does not hold: source classes, local reads, the sparse cache, single crossing of a chunk, response pieces, miss widening and sequential streams, readahead, the request scheduler, source plans and racing, hedging one origin, stalled bodies, secondary limits, peer discovery and provider choice, holders a restore is told, a restore's files, invariants, failures and settings |
| Owner area | artifacts |
| Depends on | [artifacts/formats.md](formats.md#publication-chunk-and-sparse-chunk-record), [node/remote-process.md](../node/remote-process.md), [contracts/peer-transport.md](../contracts/peer-transport.md), [control-plane/facts.md](../control-plane/facts.md#peer-discovery) |

## Two transfer paths

| Path | Unit | Consumer | Sources |
|---|---|---|---|
| Publication bootstrap | One publication root or one canonical document | A restore of a published closure | Peers, the durable origin |
| Byte range | 16 KiB publication chunks of one object | A guest's block or page fault, a fill, a restore's files | Local classes, peers, the durable origin, an OCI registry |

A node moves artifacts between nodes **only** by these two paths, both drawn from one fetch engine in
the remote process. No control-plane process carries artifact bytes.

## Source classes

| Class | Local | What it is |
|---|---|---|
| Complete local object | Yes | A complete object file in the hydration or publication store |
| Sparse local chunks | Yes | Chunks this node fetched before, each with its CRC32C record |
| Peer | No | Another node that holds the object complete and pinned |
| OCI registry | No | A registry blob read by range |
| Object storage | No | The durable origin, each request signed |

**A source is trusted.** The broker checks a response's extent and length and hashes no object; a
fill checks a whole object against its digest only where `hydration.verify_digest` is set. The sparse
cache detects local disk corruption with its own checksum. A format that checks what its reader reads
(a compressed frame's checksum, a chain object's own CRC) needs no chunk checksum on its reads.

## Origins

A node configures its read origins in two arrays: `[[remote_block.origin]]` for a root's reads and `[[remote_memory.origin]]` for a
memory backing's. Each entry is tagged by `kind`, and an unknown field is refused:

| Kind | Fields | A read |
|---|---|---|
| `complete-local` | `root` | One file a digest in a directory of complete objects |
| `oci-registry` | `base_url`, `repository`, `authorization_path?` | `GET {base_url}/v2/{repository}/blobs/sha256:<hex>` |
| `object-storage` | `base_url`, `prefix` (empty), `authorization_path?` or `signing {region, credentials}` (not both) | `GET {base_url}/{prefix}sha256%3A<hex>` (the `:` percent-encoded, as S3 clients send it) |
| `peer` | `endpoint_id` (64 hex), `node_instance_key` (`<node>/<instance>`), `direct_addresses` (none) | One exchange of at most the lesser of the deadline left and 5 s; needs this node's range identity; probed every 10 s; never in the discovery pool |

An origin kind this build does not know, arriving on the wire, refuses the broker. `authorization_path` is read whole at every
open and every admission, trimmed, and sent as `Authorization`; it is written to no record and prints as nothing, and a file
that cannot be read refuses the open. Signing is SigV4 for service `s3` over `host`, `x-amz-date`, `x-amz-content-sha256` (of the
empty payload), `x-amz-security-token` where present and every other `x-amz-` header a request carries; the path is decoded then encoded once, the query is signed, `Range` is
not. One credentials provider for each signing origin is shared by every broker, warmed when made, and a pending credential
costs no attempt. Only `206` with an exact `Content-Range` is accepted; a refusal is told apart by its code
([publication.md](publication.md)): one of the credential has the provider fetch another, and the read asks again with it; one of
the object or of the clocks fails the attempt as not retryable, the source leaving the plan for that fetch;
`408`, `425`, `429` and `5xx` mean "not now"; anything else "not here".

**The durable origin as a read origin.** `s3` reads as `object-storage` (base URL by path addressing,
`{scheme}://{authority}{base_path}/{bucket}`, or virtual-host addressing, `{scheme}://{bucket}.{authority}{base_path}`; the
origin's own signing); `filesystem` reads as `complete-local` over its blob directory. Under
[D-2](../decisions/register.md#deviations-from-sandbox-lab) an origin object is a physical copy, `objects/<name>.<copy>`
([artifacts/publication.md](publication.md)), so every grant that reads one (a memory or root open, a lower device, a fill's
object, a hot range, a flatten, a fetch into the node) carries the copy the publication root names, a registered template's
objects the copy its registration names; a peer read needs none, and an object with no known copy is read only from local classes
and peers.

**Order.** A root reads the publication store's objects (as `complete-local`), then the configured origins, then the durable
origin; **a memory backing reads the configured origins, then the publication store, then the durable origin**; duplicates are
dropped, the first kept. Inside a broker one complete-object source for each hydration directory comes first and the
discovery pool of peers last (only with dynamic peers and an open peer endpoint). A fill leaves out the objects a
`complete-local` origin already holds whole.

**Read admission.** At a backing's first open the remote process freezes its sources as
`{version: 1, sources (at most 64), routing, dynamic_peers}`, each source a credential-free identity (`local {root}`,
`object_storage {base_url, prefix}`, `oci_registry {base_url, repository}`, `peer {endpoint, instance}`), and stores it in the
backing's record. At a reopen and at each broker build every identity must match exactly one configured origin ("no longer
configured" or "ambiguous" otherwise) and the routing is checked again; a refusal fails the reopen, the backing ends and the
keeper ends the VM. A shared immutable device's key is the first 16 bytes, in lowercase hex, of a SHA-256 over the JSON of
(source, manifest, read admission), so backings admitted differently never share a device.

## Local reads

A read that the node answers by itself reads the extent as asked, not whole chunks:

| Where the bytes are | The read |
|---|---|
| A complete object whose descriptor is open | One read of the extent; no chunk, flight or cache write |
| The sparse cache, for a self-checked format | One read of the extent, after the span's records unless the process knows every chunk is present (one bit per chunk per open entry: 8 KiB per GiB of an open object) |
| The sparse cache, any other object | One read of the records and one per run of present chunks, each checked against its CRC32C |

**A read of bytes that the process knows it lacks asks no disk.** Once a look has read an object's records, the process knows
each chunk that is not there, and a read of such chunks alone goes to its source at once: it takes none of the waiting-read
permits, which reads of a slow disk may all hold (test
`a_read_of_bytes_known_absent_is_fetched_while_every_waiting_permit_is_held`). A memory request whose pages lie in several
generations asks for its runs together, 8 at once at most, not one after the other.

**Which objects check themselves** the process finds by itself, when it opens a layer: a ZFile that is its whole object, whose
two records and jump table carry a CRC32C, whose every block carries one, and which has no byte between them. The opener marks
the object for every backing, fill and playback of the process, for as long as any of them reads it; what they fetch from then
on is recorded as `FMTC`, with no checksum computed. The mark never comes from a request. Records written before it stay `CHNK`
and are read like the others. Records or a jump table that the opener refuses are read again as below.

**A layer reader** asks for the touching frames of a read's blocks as one extent of at most 4 MiB, without the blocks that the
decoded cache keeps. A frame that fails its checksum is withdrawn and [read again](#bytes-that-fail-their-check) alone.

A local read runs on the asking thread with `RWF_NOWAIT`. Where the kernel would wait (a dropped page,
a write on a filesystem that serializes them), the read moves to a blocking thread, at most
`remote.waiting_read_threads` (64) at once; the rest queue as tasks and hold no thread. The brokers of
all backings share one descriptor per complete object for as long as any of them reads it; an object
not found is taken as absent for 500 ms, by all of them, so a fetch of an object
the node does not hold costs no `open`. A background read of a local complete object takes no scheduler
place: the background classes share places with remote requests, and a start's local metadata would
otherwise wait behind other guests' playback.

A **warm** (a playback's or a hot fill's) asks the sparse cache which chunks of its extent are present:

1. Where the process holds the entry open and its records for the span are in memory, the warm answers
from them where it runs.

2. Otherwise one **look** for the object reads the whole object's records (a few KiB) on a blocking
thread, and every warm of that object waits for that one look. At most 4 looks run at once, each for
another object, under permits of their own, so a look queues behind no cache write and no guest's read
queues behind a look.

3. The warm then answers again; where the records left memory again, it reads its own span's records
under a look permit. A look that fails counts the chunks as absent, and the warm fetches them.

4. The warm marks the present chunks as warmed and fetches only the rest. A miss's widening and the
readahead keep the look that never waits: each runs after a read's own look, which opens the entry.

## The sparse cache

One directory per object name with three files: `data`, `records`, `lock`. A chunk is present when its
record is valid ([artifacts/formats.md](formats.md#publication-chunk-and-sparse-chunk-record)). The writer writes the data,
then the record: a crash between them leaves an absent chunk. **Nothing in the cache is synced.** The
writer writes a run in pieces of at most 256 KiB, so a read of the same entry that a buffered write
holds back waits for one piece at most. **Many processes share the directory**: an open entry holds a shared `flock` on
`lock` (tried without waiting; finding it held exclusively is a miss, not a wait) and stamps its modification time at
open and at close, which is the order eviction follows; after locking, the opener checks that the inode it locked is still
the path's. A broker holds the entry of each object it reads from its first read until the broker goes (its backing closes,
its fill ends); the last broker of the process to let an entry go closes it, so the disk guard may take it. **An object that a
fill brought whole into the hydration store is kept once**: 2 s after the file is in place (a backing remembers for 500 ms that the
store lacked it) its entry is closed and removed, also under brokers that hold it, which read the file from then on; an entry
that a read or another process has open is tried again after 10 s and after 60 s, and then left to the disk guard. The evictor takes only exclusive locks it gets without waiting, renames the entry to a tombstone
(`.evicting-<name>-<suffix>`) and then removes it, so an opener that raced it finds nothing rather than half an entry;
later passes remove leftover tombstones. After locking, it checks like an opener that the lock is still the entry's: another
evictor may have taken the entry and a writer made it anew. An entry with no lock (its maker ended) goes once it is 10 minutes
old. An entry that cannot be removed is counted and logged, and the pass goes on with the next. No failure at the start turns
the cache off: a directory that cannot be made or swept is tried again by every write. An open is tried 3 times; an absent entry is remembered for 500 ms; a cache I/O
failure is a counted miss. A cache write reserves nothing: one that meets a full disk
fails, is counted, and the read still answers; the disk guard's watermarks bound the cache. The cache
has no tenant dimension: two tenants that read one object share its chunks. Accounting keeps
`faulted_bytes` (what callers asked) apart from `fetched_bytes` (what chunk expansion moved);
bandwidth uses the second.

## A chunk crosses once

1. A read joins a fetch already in flight for its chunks: each object keeps one table of its flights,
one entry per run, found from any chunk of it. The table is the remote process's, by the object's name and size: every backing,
fill and playback that reads the object shares it, with the object's streams and its readahead triggers (as many of each as its
readers need, up to 16 readers). What belongs to one backing stays with it: its sources, credentials and peers, its counts, its
place in the scheduler and its first window. A fetch outlives the backing that began it while another's read waits on it, so
whoever joined it gets its bytes.

2. A fetch stays in flight until its run is in the sparse cache; a read that arrives meanwhile takes the
delivered bytes from the flight. A run's bytes are published in order and only grow (a retry extends only past what earlier
attempts published), so a **guest's** read that joins waits only for the chunks it lacks and takes them as they arrive;
where the flight ends without a result, the bytes already arrived are still answered. Background work (playback, a fill)
that joins waits for the whole run. Evidence (sandbox-lab): a paged VMM's snapshot load 80 to 50 ms; eight restores of
distinct checkpoints p50 663/648 against 821/1,024 ms; handing parts to background work too made read-back twice as slow
(M-343). A guest's run whose write found the write-behind room full is not
written, and its flight goes at once.

   **A fetch ends once it is for nobody**: the reads that waited on it left without a byte (a deadline, a VM that is gone), or
   the last holder of its backing's broker is gone, and no other read waits on it. Its place and its connection go back then and
   not after its attempts. One of which half has arrived runs on into the cache.

3. A read takes the object's count of released flights before it looks in the cache; when a flight that met its run
left the table before it claims the run, it looks again before it fetches. The table remembers the runs of the last 64 flights
that left; past them the read looks again.

4. A read whose bytes failed their format's check **withdraws** the span: a flight whose write has not
begun leaves the table and its run is never written; one whose write runs answers nobody any more and stays in the table until
the write is over, so that no other run is fetched and written over it meanwhile. The withdrawal waits for that write, and so do
a second withdrawal and the reads that find the flight, each until its own deadline; the chunks are withdrawn from the cache before
and after the wait. The end of the write clears what it wrote, also where whoever withdrew it has gone.

5. **A read never fails with another backing's sources.** Where a flight of another backing fails (a refused credential, a
missing copy), the read looks again and claims what it still lacks from its own sources, inside its own deadline. Where such a
flight brings no byte for the 5 s of one attempt, a guest that waits on it withdraws it and fetches the run itself;
the other backing's readers then join that fetch.

### Bytes that fail their check

Where a frame of a layer or of a memory generation fails its CRC32C, the reader hands the span back with its check. A plain read
would race the same sources once more, and a peer with a damaged copy, near and fast, would win once more. So:

1. The span is withdrawn, and the sources are asked **one at a time**, the origin first, each into a buffer that no other
read sees. No local class and no flight takes part. A read of one attempt takes a place of the scheduler for itself.

2. Bytes that pass the check are answered, and written to the cache behind the answer. Bytes that do not leave a **peer**
out of this read. The origin, for which nobody stands in, is asked again after the wait of rule 4: the same bytes a second time
mean that its copy is damaged, and it is left out; other bytes were damaged on their way, and it is asked on, until the
read's own deadline.

3. A flight keeps a note of which source brought which of its bytes, and the table keeps it with the last flights that left. A source
that brought the whole failed span within the last 5 s is asked last. Where several brought it, none is held to have; where a
complete local file answered, the note does not count.

4. A source that answers "not now" is asked again after 10 ms, doubling to 250 ms, until the read's own deadline. An origin
that is down is asked last, in its turn.

5. Readers of the same span share one such read: a damaged frame of a template is met by every guest over it at the
same moment. Each waits until its own deadline; one whose reader left is taken over by the next.

6. Once other bytes passed, each **peer** whose bytes were refused is not asked for the object for 60 s; one that served two
objects damaged within 10 minutes is passed over for all of them for 10 minutes.

7. Where every source's bytes are refused, the read fails with the format's own error, which is no outage. It is not known
then whether the bytes or the check are wrong, so no peer is passed over.

A whole copy of an object (a fill's file) is mended the same way: the damaged range is read again until its bytes differ
from the damaged ones, and the copy is checked again. `format_failures` counts the spans read again so, and
`format_failures_unrecovered` those that no source had right, or none in time.

**Response frames.** A run keeps the frames of its answer as the HTTP client made them, in order; nothing
copies or joins them, except frames below 4 KiB: 32 of them in a row become one buffer, so that a source that sends little at a
time costs neither an entry for each nor the receive buffer each is a slice of. The cache write gathers the frames into writes
of at most 256 KiB. What they hold is bounded by what may be in flight (the demand ceiling, the window budget, the
background budget) and, once they arrived, by the write-behind rooms.

## Miss widening and streams

| Rule | Value |
|---|---|
| A foreground miss widens forward to the end of its aligned window | 256 KiB |
| Sequential streams kept per object | 8 |
| A miss at a stream's end, or at most four chunks past it, continues the stream | — |
| A continuing miss widens by the first window once, then by twice the stream's last window | Up to `remote_read.stream.max_window_bytes` (4 MiB) |

The run's flight records the bytes its claiming read lacks; the request gives its demand place back
when those bytes arrive, and the rest of the window streams on under no place. A claim counts as a run of
a stream only when the read goes on to fetch it: a claim that the second look answers from the sparse cache
records nothing to the object's streams, so a sequential reader keeps its doubled window.

**Only a disk's (lower) broker widens.** A memory backing's broker, a fill's and a file fetch's pass a window of 0: a memory
device's faults have their own playback ([node/memory/README.md](../node/memory/README.md)). **The values are measured**:
a 256 KiB window read files in order 9.25 to 14.55 times faster than none, at a byte amplification of 7.8 to 18.7 on random
4 KiB reads (M-71); doubling to 4 MiB read 16 MiB in order in 529 ms against 2,332 ms with a fixed 256 KiB window, where a
fixed 4 MiB window was faster still (398 ms) but moved 25 times the bytes on random reads (M-72). The 8 streams and the slack
of four chunks are design goals.

## Readahead

When `remote_read.stream.readahead_percent` (0: at once) of a doubled window has arrived, the broker
asks for the window after it as a background flight (`remote_read.stream.readahead = false` asks none).
The first guest that waits on it joins and promotes it. A window ahead asks for the next only after a
guest reached it, by waiting on it or by taking bytes of it that are here, so the readahead stays one window ahead of the reader and stops with it; it ends at
the object's end and at the first chunk the cache holds or another flight fetches. A window ahead is
twice as long as the last window of its stream, up to `remote_read.stream.max_window_bytes`, and is
recorded as the stream's last window before anyone can join it: 256 KiB, 256 KiB, 512 KiB, then 1, 2,
4 and 4 MiB ahead, although a reader that finds each window on its way never misses again. A window ahead that
closes with no guest there arms a trigger at its first chunk: a guest's cache hit that meets the window asks for the
next one, so a slow reader keeps one window ahead. A cache hit with no trigger pays one atomic
load. Asking at once is measured: 64 MiB read in order in 927 ms against 1,739 ms with no read-ahead, 1,231 ms
asking at half the window and 987 ms at a quarter, with the same bytes moved (M-73).

## The request scheduler

Every broker of the remote process (memory and root alike) draws its source requests from one
scheduler.

| Class | Requests | Floor |
|---|---|---|
| Demand | A guest is blocked on the read, or a start on its bootstrap (the headers and indexes of its chains) | No budget; the demand ceiling |
| Startup | A restore's playback, origin fetches a start waits for | 8 at start; follows the origin (rule 11) |
| Memory fill | Fills of memory chains | 64, or what the budget has beside the other floors |
| Disk fill | Every other fill: disks, images, flattens | 1 |
| Publish | Uploads of publication objects | 1 |

1. Demand never queues behind another class and counts against no budget. Every guest-blocking request
on the node takes a place under `remote.demand_ceiling` (1,024); past it, demand waits for demand in
order. A request a second guest joined starts outside it.

2. A guest-blocking request holds its place until the bytes its read lacks have arrived.

3. The four other classes share `remote.background_budget` (128) requests in flight. A request moves
at most 4 MiB. A playback warm keeps no bytes once its run is cached: its slots hold markers.

4. A class below its floor may always start one more, budget permitting. The floors together fit the
budget, or the node file is refused: while guests read and every class waits, each class still gets its
floor. **Memory fills have a class of their own**: a guest on a memory device faults on every page its
chain does not hold here yet, so in a burst, when some guest always reads, eight fills of eight
requests go on, and the disks, which a guest reads far less of, wait.

5. While any demand request is in flight or any guest is blocked on a read (its own request, a joined
request, or a backoff between two attempts), no class starts past its floor.

6. A freed slot goes to the highest waiting class, except the slots a waiting lower class's floor keeps.

7. Inside a class, a freed slot goes to the next broker, round robin: every backing and every fill
job reads through a broker of its own, so a restore whose playback has hundreds of requests waiting
delays another restore's first one by one request. Guests' requests go in arrival order. A background
read a start waits on (the image-reads document, a file it cannot do without) goes first, in arrival
order. **A start's bootstrap is demand**: a memory backing's bitmaps and frame indexes and a block
device's headers and indexes are a few chunks, and nothing of the guest runs before they are here. In
the startup class a burst of restores would read them at that class's floor while any guest reads.

8. A background request a guest comes to wait on is **promoted** to demand; a demand read joins a
request in flight for the same range. A promotion restarts an attempt only where the foreground plan
asks another source or another way. A fill's request that a start comes to wait on, and that has no
place yet, waits for one of the startup class instead.

9. **Write-behind rooms**: runs waiting for their cache writes are bounded to 256 MiB for guests' runs
and 128 MiB for background runs. A guest's read is answered when its bytes arrive and a task writes
the run after; with no room, the run is not written and the next read fetches it again. A
background run is written before its fetch answers. It gives its place back once the room took it, so
no place stands idle for a write; with no room it keeps its place until written,
so the background fetches no faster than the disk takes runs. A background run that a guest joined takes the background's room
too, and with none it is not written: it left the background's places, which would have bounded it.

10. **Window budget**: what a doubled window adds past the first window, and each window ahead that is longer than it, share
`remote.window_budget_mib` (512) while on the wire: a window ahead takes its share with its place, and none while it waits for
one. A miss always fetches its first window, which takes none. A doubled window and a window ahead with no room are cut to the
first window. Nothing waits for room.

11. **The startup floor follows the origin**: every 200 ms (`FLOOR_INTERVAL`) it reads the p10
and p50 of the busiest origin's times to a first byte, and moves the floor only where it held a
waiting startup request back while a guest read: a cut to 50 % where the p50 is past 300 % of the
lowest p10 within 5 s, held for 2 s; otherwise a raise by 25 %. The floor stays within
`remote.startup_floor_min` (4) and `remote.startup_floor_max` (64, or what the other floors leave of
the budget: 62 by default). Each move is logged.

A waiter wakes on the release that makes room, not on a timer. No request is cancelled to make room.
A backing's broker retires when its last holder drops it; a fetch it ran on a task of its own ends with
it unless another broker's read waits on it or half of its run is here. The remote process keeps one decoded block cache for every
backing (`remote.decoded_cache_mib`, 128, S3-FIFO, aged every 60 s: a block no read touched for two
ages goes). It keeps no fetched chunk in memory: a read finds a chunk in a flight or in the sparse
cache. **A decode is shared through the cache and never waited for**: a reader whose frame arrived looks for each block
once more right before it decodes it, so of N guests that waited for one frame only those that go on at the same moment decode
the block, each for itself, and the first of them keeps it. Waiting for another reader's decode would cost more than it saves:
a block of 16 KiB is checked and decoded in 6.2 us, and a thread that waits runs again about 10 us after it is told (M-393).
A reader that decodes a chain once, whole, keeps at most 1 MiB of it (a design goal, not measured). **Measured**: the class floors 8, 1, 1 against 32, 4, 1 while fills were one class (M-70; the memory fills' floor is a design goal, not measured); the decoded cache at 128 MiB served a second sandbox's
same reads at 94 % hits against 19 % at 16 MiB, at half the CPU (M-97); the write-behind bound
against no bound (34.7 GiB held at 100 restores without it, RM-3 of [decisions/remote.md](../decisions/remote.md)). The
demand ceiling, the write-behind rooms, the window budget's size and the thread counts are design goals, not measured.

## Source plans

A fetch turns one logical read into a bounded number of physical attempts. A plan refers only to
sources the admitted caller supplied.

| Field | Meaning |
|---|---|
| `primary`, `secondaries` | The source launched first; other admitted sources in order |
| `mode` | `single`, `ordered` or `race` |
| `max_active_attempts` | 1 or 2 |
| `max_total_attempts` | 1 to 1,024 lifetime starts |
| `reserved_failover_attempts` | Starts kept for failover |

**The built-in plan** (no route configured): local classes first, with no arbiter and no network
reservation; the first object-storage source is primary; peers are secondaries, at most 31, one per
provider identity; a foreground read races the primary and one secondary; a background read is
`ordered`; a single remote source uses `single`. Its numbers: `max_active_attempts` 1 for a single source, else 2;
`max_total_attempts` 8; `reserved_failover_attempts` 1 when there are secondaries, else 0. With
`remote_read.background_peer_first`, a background
read of an object a peer is known to hold leads with the peer, and the origin follows; a guest who
comes to wait promotes it to a race: the peer's request goes on, and the origin is asked beside it. The plan is made anew then,
so a provider that is passed over for background reads only is asked too. A read that waits for several flights promotes all of
them at once.

**A race takes one of 32 places of the process.** In a burst of restores every read would else be sent twice, just when the
origin and the peers are the busiest. A read that finds no place asks one source alone: the first peer whose measured latency is
under the origin's median time to a first byte and that was not outrun lately ([provider choice](#provider-choice)), else the origin. The second source is asked once the first was silent for as long
as a hedge waits (100 ms where the origin has no times yet), and takes over at once where the first fails. `races_held_back`
counts such reads, and those that asked an outrun peer behind the origin. The 32 places are a design goal, not measured.

No setting routes a read: its sources are those of its backing, and their order is the built-in plan's.

## Hedging one origin

Each HTTP origin keeps its recent times to the first byte, shared by every broker: a histogram of 112 buckets, each a
quarter of a power of two of microseconds wide (buckets 0 to 3 hold 0 to 3 µs; bucket `b` from 8 on holds
`[(4 + b % 4) << (b / 4 − 2), (5 + b % 4) << (b / 4 − 2))` µs), up to 2^28 µs. Recording is one atomic add. Two halves of
1,024 samples take turns, so a quantile reads the last 1,024 to 2,048 requests; a quantile needs at least 64 samples and
answers the upper end of its bucket. Only ranged reads that the origin served are in it: an upload's answer comes after its
body, so a node that publishes would hedge later and cut the startup floor. A request that its hedge overtook before its
first byte counts with the time it had waited, so the slow tail stays in. Unless
`remote_read.hedge.enabled = false`, a guest-blocking read with one source asks the origin again once
the request has been **silent** (no byte since its last byte, or since its start) for the origin's
`remote_read.hedge.quantile` (0.95) of those times, at most half the attempt timeout. The hedge asks
only for what the first attempt has not delivered, from the chunk where its bytes stop; the flight keeps
each byte once by offset; the silent request stays in flight. Each pass may hedge once. A body that is slow but keeps arriving is
never silent. Each pass of a read that a guest waits for earns `1 - quantile` of a hedge where it asks the origin, also in a
race, and the engine holds at most eight. The quantile is at least 0.5: below it more than every second request would go twice. An
origin needs 64 requests before it hedges. A read that races the origin against peers hedges the same
way when its peer is not in play. A background read hedges only once a guest waits on it. **Hedging at the p95 is measured**:
with every 50th request 1.5 s late, p99 1,532.7 ms without and 74.3 ms with, for 6 hedges in 302 requests ([decisions/remote.md](../decisions/remote.md#rm-4-hedge-one-origin-on-silence-give-up-stalled-bodies)). The 64 samples and the eight held are design goals.

## Stalled bodies

A request whose body delivered no byte for `remote_read.body_stall_percent` (50) of the request's timeout is given up
as retryable; the connection closes, so the origin stops sending, and the request goes whole to the next attempt. A
stall bound under 1 s gives nothing up, and a request has a little less than its attempt: with attempts of 5 s a
percent up to 20 gives nothing up, as 0 does. Above 100 is refused. A give-up spends a token that completed requests
earn (five in a hundred, eight held); a stall with no token waits for its attempt's deadline. **Measured**: with every
50th body stopping, p99 was 5,042.3 ms giving nothing up and 2,574.1 ms giving up at half the 5 s attempt timeout;
with the p95 hedge as well, about 116 ms (M-74).

## Retries

| Rule | Value |
|---|---|
| "Not now" (a timeout, a broken connection, `408`, `425`, `429`, `5xx`, an early end of body) | A guest's read retries until its deadline: nobody asks again for it. Background work gives up after 8 attempts, and whoever wants it asks again. A flight that a guest joins takes the guest's rule |
| "Not here" (`404`, `416`, a wrong interval or length, a bad redirect) | Never retried at that source: the source leaves the plan for the rest of the fetch |
| Passes | Each pass tries the plan's sources cheapest first; between passes a backoff of 10 ms doubling to 1 s, half of it drawn at random. A pass holds neither its scheduler place nor its grant during the backoff |
| Promotion to demand | Restarts the backoff and cuts a sleep short |
| An attempt | Ends at the read's deadline or 5 s, whichever is first; a request is at most 4 MiB |
| Deadlines | A foreground read 30 s, from the read on, its wait for a scheduler place included; a background read 120 s, from its first place on. A deadline covers every retry. A read whose fetch ran on a task of its own waits 250 ms past its deadline for that fetch's reason |
| Not ready, busy | A source whose credential is still being fetched, a peer whose granted reads this node has all in flight, and a peer that answers busy spend no attempt |
| A joined flight fails | The read takes the bytes that came and fetches the rest itself, within its own deadline. Only a flight whose every source refused the object for good ends the reads that joined it from the same backing: they would hear the same |
| The error | Names each source that was asked, with its last real answer and its attempts; an attempt cut off by time does not replace an answer |

**An origin that is down.** Every reader of the process shares one state for each origin. It is down after 20 requests in a row
failed "not now" over at least 1 s; any other answer, a `403` or `404` too, shows that it works. While it is down a read asks its
other sources; a read that has none waits with no scheduler place, one of the waiting reads tries the origin each second, and the
first answer lets the others go over 200 ms. The state only delays: it fails nothing, and a read waits no longer than its
deadline. `agentrun_origin_down` shows it. These values are design goals, not measured.

## The origin's HTTP client

HTTP/1 only, one request on a connection at a time, over rustls with the host's native roots. A new connection tries the other address
family after 50 ms (a client library's default of 300 ms was paid on every new connection to a gateway whose name carried an address
that never answered). The receive buffer is 4 MiB, set explicitly (unbounded, a busy connection grew to the kernel's 32 MiB ceiling, and
setting it cost nothing measurable in 100-restore cells). It is set only where `net.core.rmem_max` grants all of it, which the host setup
raises it to: the kernel cuts a larger request without an error, and a buffer that was set does not grow, so a cut one would be smaller
than the kernel's own. Elsewhere, or where the limit cannot be read, the kernel sizes the buffer and the process logs a warning once. A response is at most 64 MiB. Only a `206` answers a ranged GET: a `200` is
refused before its body is read, `Content-Range` must be there and name exactly the interval asked, and a clean body of the wrong
length is a refusal. At most 5 redirects; the credential is dropped on a redirect to another origin.

## Losing requests

A race, or a hedge, leaves a request that lost once the run is whole. No reader waits for it. Cancelling it closes its HTTP/1
connection, and the next request pays a new handshake, so a small rest is read to its end:

| Limit (no key sets one) | Value |
|---|---|
| What a losing request may have left, whether or not its answer came | 256 KiB |
| How long it is read on | 50 ms |
| Fetches whose losers are read on, at once | 32 |

Any other loser is cancelled. A loser that is read on holds no place of the scheduler. **Losing bytes are discarded before any
checksum, decode or cache write.** `losers_drained`, `losers_cut` and `discarded_bytes` count them
([operations/metrics.md](../operations/metrics.md)). A losing peer's latency counts whole where its answer was
read to its end, and not at all where it was cancelled. The three values are design goals, not measured.

## Peer discovery

A node learns which peers hold an object, and which nodes are members, from the control plane, off the
read path ([control-plane/facts.md](../control-plane/facts.md#peer-discovery)):

1. The remote process states a **provider inventory** (the manifests and chain documents it holds any
complete object of; a publication teaches it its encoded objects under each chain's document) and
its **interests** (below) as node-local records. It states the inventory
200 ms after a change, at most every 2 s, and every 30 s with no change. What it states and what its provider serves
come from one list of directories: the hydration store, the publication store, `<data>/published`, where imports from
peers are installed, and the directory of each template that the node file declares (`manifest_path`), whose objects alone are
taken from there. It looks for the manifests and roots every second and for the documents every 10 s, in a task of its own,
reading the first bytes of each new file; directories in which no name came or went are not looked through again for a minute.
A node that holds more than a statement names states 1,024 of each list, and the next statement moves on
by half of them.

2. The control process carries the inventory in its node facts; each API server replica keeps a
bounded replica-local index of the inventories it sees.

3. The control process posts the interests with the node credential (2 s timeout) every 2 s, and at once when the remote
process records a digest that the last post did not name, two such posts at least 200 ms apart; the API server checks the caller's peer key is the one its facts reported, and answers
hints per interest and one page of members.

4. The control process writes the hints and members as node-local records; the remote process reloads
them on an inotify wake and every 2 s.

| Bound | Value |
|---|---|
| Digests per inventory list | 1,024 |
| Inventory validity | At most 120 s |
| Providers per replica index | 2,048 |
| Hints per interest | 8, rotated across equal providers |
| Interests per request | 64 |
| Digests tracked as interests | 2,048; the one read longest ago goes first |
| Members per page | 128 nodes, up to 256 keys |
| Member, hint and seed expiry | At most 125 s ahead |
| Members kept on a node | 4,096 |

A hint excludes the caller, a draining node, a node with no read permits or buffer, and a node whose
artifact binding for the digest differs. A draining node stops being hinted at once but stays a member
until it holds no live sandbox and keeps no checkpoint, so it can hand its checkpoints to their
targets: until then its provider serves whoever names it, and from then on it answers busy. The control
process tells it which of the two holds, every 2 s. A control process that restarts states no membership before its first discovery answer, so
the remote process keeps the members it trusts until they expire. **No read waits for discovery**:
when discovery fails, admitted origins and unexpired hints stay usable. A standalone node has no
dynamic discovery: it uses an endpoint allow list and configured `peer` sources, which receive bounded
background probes (250 ms each).

**Interests.** A read of a manifest, root or chain document notes its digest when no hint names a holder, or none for more
than 45 s, so a digest that is read all the time is renewed before its hints end. Most digests are held by no other node
and never get an answer, so a post names first the digests that were never posted, the one read last first, and then those posted
longest ago; it changes at most every 250 ms for new digests and every 2 s otherwise. A digest with a holder leaves the
posts, one not read for 120 s is forgotten, and an answer that names no holder ends no hint that still stands. The cell
answers a manifest or a root to the tenant that reads it, so a read that names no tenant is no interest; it is counted. These
periods are design goals, not measured.

### Provider choice

A read picks a provider from its hints by two choices: it draws two distinct candidates from a splitmix64 sequence of its
own and takes the one of lower cost, the first on a tie. A provider's cost is
`(1 + active_bytes / 64 KiB) × max(latency_µs, 1,000) / weight`, where `active_bytes` are this node's bytes in flight to it,
`latency_µs` is an average updated as `old − old / 8 + new / 8`, and `weight` is the provider's stated headroom. Unknown
latency starts neutral at 1 ms, and the bytes in flight keep two readers of one node from stampeding one provider. The remote process keeps one record per provider (endpoint and incarnation) that
every pool shares. A failed read cools the provider down for 1 s, doubling to 30 s; reads that were under way together and fail
count once. A process that is stopped takes a request and never answers, and no read of it fails while the origin is quick: the
origin's bytes end the race. So a provider that began to answer none of 8 guests' reads in a row before the origin had brought them
whole is *outrun* for the same times: a guest's read asks it once the origin was silent for as long as a hedge waits, or fails, and any
answer of it ends that. The 8 is a design goal. A provider that
answers busy is passed over for 100 ms and counts as no failure; a busy answer to a background read
passes it over for background reads only. One that does not hold the object (`not_held`) is not asked for that object
for 10 s, serves its others meanwhile, and counts as no failure. A holder of a chain is asked for each of the chain's objects by
its name, one that its writer named too: that one has no digest, and its reader checks each frame of it, as it does over an origin.
A provider that nobody asked for 10 min is forgotten. A node has at most the reads in flight to one provider that
the provider last granted it, and 8 before the first
answer; a read past it is answered busy by the node itself, with no round trip. Every answer states the grant, so a lone
reader of an idle provider has 32 in flight; a provider that grants none is asked by one read at a time.

A background read that leads with a peer (`remote_read.background_peer_first`) is not answered busy: it waits for its place
there, over a busy pass too, and goes to the origin once the provider served no read for 250 ms, or after 1 s in all. A restore names a whole memory at once, and
without the wait all but its first eight reads would go to the origin. Once the provider answered a background read busy, these
reads hold no more in flight than it had admitted then, and one more for each read it served since. A guest who comes to
wait for such a read does not wait for the place: the read asks the origin at once. A provider that failed is not waited for. A
fork's second node read 85 to 99 % of its 284 MB from the first so, and 9 % without the wait ([M-375](../provenance.md)).

### Holders a restore is told

A fork child on another node than its source reads a checkpoint the source holds:

1. The source's publication status names the node and the peer route its remote process states.

2. The coordinator names it in the ready descriptor of each child it sends to another node.

3. Before the restore reads anything, the control process sends `SeedPeers` to the remote process: the
holders, the manifest digest and each chain's document digest, for 120 s (8 digests and 8 peers a
seed; 256 digests held).

4. Discovery offers the seed's peers from the first read. A seed is a hint: the holder admits the child
on membership, and a route that moved fails the read over to the origin.

Evidence (sandbox-lab): with seeds, children on the node that did not hold the checkpoint read 48 % and
52 % of 1,042 MiB from the holder in two runs, against 36 % and 41 % without seeds
([provenance.md](../provenance.md#measurements), M-9).

## A restore's files

A restore lays out the files of a closure, the layers of a disk the node assembles, and a tools image it
lacks. Each file of a checkpoint names the source its holder is found by, the checkpoint's manifest; a fetch that names no
tenant to read for, as a tools image's or a template's, asks the origin alone.

1. Each distinct object is read once, whatever number of files names it, 4 objects at once for one fetch and 32 for the
process. Files that only later starts need hold at most half of the 32, so a start's files never wait behind those alone.

2. A startup-class broker reads the object in extents of 4 MiB, from the origin and the holders in the order of
[a background read](#source-plans): nobody waits for one byte of a file, and a race would send every extent twice. Files of at
most 1 MiB take the urgent lane.

3. It assembles the object in a file beside the first that names it, leaves runs of 64 KiB of zeros out of it, renames it into
place, and copies it for each other file that names it: a link would let one file's writer change the others.

4. A fetch that fails, or that its deadline ends, removes what it had not finished. The files in place are whole and stay for
its caller, which fetches only the rest the next time. No file appears once the fetch was answered.

A restore checks a laid-out closure with no lock. The closure stands when this boot of the host laid it out or
verified it, and every blob has the size its manifest names; any number of restores of one checkpoint check that at
once. A restore takes the closure's preparation lock only to lay the closure out, to verify one from an earlier boot,
or to remove one that failed, and it checks again under the lock. A blob at another size fails the check, whatever the
node remembers of the closure. Evidence (sandbox-lab): historical measurement M-291: the resolve of 1,000 restores of
one checkpoint fell from a median of 48-51 ms to 0.3 ms.

Restores that name one tools image the node lacks fetch it once: the first runs the fetch, the others
wait no later than their own deadlines and then find it held; where the first fails, the next waiter
fetches it itself. Every fetch takes a deadline; work with no deadline of its own (a fill, a keeper, a
collection, a publication) waits 30 s for a document.

**A read of a root or a chain document outlives a failure that may pass.** It asks the origin, in one request of the whole
object, and the hinted holders at once, and takes the first answer that hashes to the digest it names.

1. After a timeout, a broken connection or a `503`, the origin is asked again 10 ms later, then after twice as long each time up
   to 250 ms (half of it drawn), until the latest deadline of the document's readers. An origin that is down is asked by one of
   its readers each second.
2. A holder has 1 s, and at most two are asked one after another. While the origin has not answered, the holders are looked up
   and asked again a second later, each with twice the time up to 5 s.
3. What a holder answered goes into the record that reads of blocks choose their providers by: one that failed, was busy or
   lacks the document is passed over by both.
4. A reader that joined a fetch which failed for a reason that may pass reads once more on its own.
5. The node keeps each root it read as a file under its digest (`published/read-roots/`, at most 256 MiB, the first written
   out), so after a restart of the control process the restores of the checkpoints it knew read none again.

**The root carries what a cold restore reads before its guest runs**: the chain documents, the
checkpoint's manifest, the closure's other files and the memory chain's bitmaps and frame indexes, up to
4 MiB. A cold restore reads one object from the origin before admission, and its memory backing reads
none: the remote process writes the bitmaps and frame indexes of a root it read into the hydrated store before it answers the root, each
under its content name once its bytes hash to it, so the backing that opens next, later restores, a restarted process and the node's peers find
them there. Evidence (sandbox-lab): in a burst of 1,000 restores of distinct checkpoints, the resolve took
739 ms at the median against 4,837 ms before roots carried these objects
([provenance.md](../provenance.md#measurements), M-8).

## The record of first reads

A startup checkpoint carries the order its first restore read its pages in, and, where its build mapped them from
served devices, its images' blocks, so that a later start or a hot fill fetches them in that order:

| Chain | Recorded by | Format and bound | A start (playback) | A hot fill |
|---|---|---|---|---|
| A startup checkpoint's memory chain | The build's one recording restore over its memory device, until the guest's reads settle (growth of at most 1/64 over 2 s; at most 30 s) | The pages in first-read order in the manifest's prefetch list, at most 16,384 extents | The memory device's playback warms the plan, cut at `remote_memory.playback_budget_mib` (1 GiB) | Cut at `hydration.hot_memory_cap_bytes` (128 MiB) |
| A startup checkpoint's disk chain | Nothing: its writable disk carries no recorded order | What a first mount reads of the filesystem (the superblock, the group descriptors, each group's bitmaps and the used part of its inode table, at most 64 MiB) where the disk stands on a plain image, else the list of the chain it stands on; except over a build whose boot stood on a served root: the blocks that boot read, as any cut over a served disk ([node/disks/chains.md](../node/disks/chains.md)) | That list, where there is one | That list, where there is one |
| Any other disk chain cut over a served disk | The device of the disk the guest ran on: the blocks it served to all the guests over it, in order, until the cut; a read that failed is not one | The chain's prefetch list; a cut with no record keeps its base's | That list, by the start that founds the disk's device | That list |
| An overlay root's images | The build's recording restore, where the build node's VMM maps a served device as a pmem device: each image mapped from a recording device of the remote process, read until the memory's reads settle | The image's blocks in first-read order in the build's image-reads document, at most 16,384 runs an image ([artifacts/formats.md](formats.md#image-reads-document)); elsewhere none, and the image's own hint (its filesystem metadata) stands | A start over a served image device plays back that image's record, else the image's own hint | A `hot` node that does not hold the image decoded warms its record, cut at `hydration.hot_image_cap_bytes` (256 MiB) |

Both readers resolve a page to its rank in its generation's packed pages, in frames of 64 KiB, and a block to its
layer's blocks of 16 KiB. They widen each extent to whole chunks, sort the extents by offset in each object, and
join two only where they touch or overlap, up to 4 MiB; no gap is joined. Each joined extent is one request,
placed where its earliest read stood. Evidence (sandbox-lab): historical measurement M-304: the AIO template's
record is 217 to 245 runs of one object (54.9 to 56.5 MiB); a playback makes 193 to 245 requests where 14 would
carry it, and holding the whole record saved nothing at a 1 ms origin and 3.2 s of 15.0 s at 30 ms, so no record is
coalesced further.

**A build records its overlay images' first reads where its VMM maps a served device as a pmem device**
([decisions/open-questions.md](../decisions/open-questions.md#first-reads-of-overlay-images)). The recorder's restore then asks the
remote process for one backing of the images alone, each image a recording device read from the decoded image the build node holds
(the recording costs no fetch), and the VMM maps each device where the image's file stood. The recorder's closure must serve no disk
(its one root backing serves the images); a backing that cannot be opened records no image and costs the memory's record nothing. Each device keeps the read record any served disk keeps;
the settle samples the images' records with the memory's, and each image's record is published once the guest's reads settle. The
build writes the images it read into one image-reads document, which its root names; an image it read nothing of is left out, and a
build that read no image names none. A node whose VMM maps images as drives (Cloud Hypervisor, and Firecracker where its pmem-DAX start
proof failed) records none, and those images keep their own hint: a first start across nodes fetches each of their reads from the
origin as the guest faults. A record that cannot be read costs only that image's warm or playback: a hot fill makes no job of it, and a
start plays the image's own hint.

**A start plays its disk and all its images back together.** Only a disk and images whose devices this start founds are
played: a start that joins a device finds it played by its founder. The remote process reads the image-reads document first, ahead
of the startup class's queue, resolves each image's record, and the disk's prefetch list, through its chain to the bytes of its
layers (at most `remote_block.playback_budget_mib` of each, 1 GiB by default), and warms all requests, the disk's first, into the
sparse cache in the startup class, 128 at once at most; the scheduler decides how many are on the wire.
A guest's read of a range on its way joins that request and promotes it. The playback decodes nothing and reads no device: the
first guest that reads a block decodes it, once for the node. One image after another through its device, eight reads at once,
carries some 260 requests a second from an origin 30 ms away, and a guest reaches most of an application's reads before that
playback does. Evidence (sandbox-lab): with image records and hot data, bursts of creates from an origin 30 ms away took agent
ready at the median from 434-692 to 161-311 ms over one template and from 576-956 to 348-688 ms over 20. An image whose request
fails, or whose device stops, asks for nothing more, and the others go on. `remote_block.playback = "off"` plays back neither disks
nor images.

**A startup checkpoint's writable disk carries no recorded order.** The recorder restores the checkpoint over its own
disks and records only its memory. The overlay's writable disk holds the upper and work directories and next to nothing
else: a restored guest finds what it read of it in the captured page cache, and reads its files from the images. Evidence:
on bare-metal x86_64 KVM, Firecracker and Cloud Hypervisor alike, a recorder's restore over that drive served whole read
none of its blocks, while its memory record held 21 to 22 runs of about 19,000 pages
([decisions/open-questions-node.md](../decisions/open-questions-node.md)).

### Playback

A restore of memory fetches a **plan** behind its guest. `remote_memory.playback` chooses the plan:

| Value | Plan |
|---|---|
| `off` | None; the switch that turns playback off |
| `newest_generation` | The newest generation's own data runs: what the execution the checkpoint was sealed from wrote |
| `recorded` | The manifest's prefetch list ([The record of first reads](#the-record-of-first-reads)). A resume or a fork on the node that captured the checkpoint takes the record that its hold keeps instead: the chain under it is the one the captured run stood on, whose list another guest recorded |
| `recorded_or_newest` (default) | That record, or the prefetch list, where it holds extents, otherwise the newest generation's data runs (for a first checkpoint, its whole base) |

The plan is cut, in order, at `remote_memory.playback_budget_mib` (0 means 1 GiB), the last extent truncated. A restore
whose first reads are being recorded plays back nothing (it would record its own playback), and neither does a pager that
replaces another. A part device's plan is clipped to the part. The plan of the device below a part leaves out the pages that
the part owns, and is cut at what the part's plan leaves of the budget. The device and the fault loop play back the same plan.

Playback has two halves. **Fetching** starts when the backing opens, before the VMM restores, while the link is idle.
**Installing** puts what was fetched in the guest: a memory device's prefault follows the fetch read by read
([node/memory/layers.md](../node/memory/layers.md#the-memory-device-as-a-source)); the pager's fault loop installs from arming,
in windows of 256 pages in plan order, up to the broker's background streams (128) windows at once. In each window it skips
served pages, resolves spans bounded by region and slot, **leaves zero spans to the guest's faults**, fetches data spans at
background priority under the fault deadline, and installs each piece with `UFFDIO_COPY` under the removal check (`EEXIST`
marks the page served and goes on; `ESRCH`, or `EAGAIN` with nothing copied, stops the span). A deadline ends only its window; any other error
stops playback with a warning and never ends the pager. Playback ends with its loop. A reader with its own budget keeps at
most min(streams, 16) times its largest read in flight; its reads are the plan's spans joined per object up to the broker's
largest fetch.

`remote_memory.playback_install` is unset by default: installing then follows the source (on unless `off`), except that a
fault-loop restore whose chain's data objects are all whole in the hydration store does not install, since there the copy
before the answer costs more than the faults it saves. Without install the fetched bytes stay in the node's cache. Evidence
(sandbox-lab): in a fault-loop restore, 451 ms with install against 1,199 ms without, cold; 177 ms against 37 ms with every
byte local; a device's prefault, warm, took its read-back from 292 to 226 ms. False buys density where it applies: the copy
into a guest is per guest, the bytes under it shared by the node.

**The read record** a restore keeps is lock-free: one atomic add and one store per read, a slot holding the first page in 48
bits and the count in 16 (a longer read is recorded as its first 65,535 pages), 16,384 slots in segments of 512 allocated as
needed; a full record costs one load. It is normalized before it is kept: first-read order, each page once, clipped to the
image, adjacent runs joined, at most 16,384 extents.

## Invariants

1. A complete object is published only whole: at its size, after its chunks' checks, and after its
digest where checked. Partial bytes never satisfy a complete lookup.

2. The primary source never waits on a secondary limit.

3. Losing bytes never enter a checksum, decode or cache write.

4. A provider serves only objects it holds complete and pinned, each by its own name, to a current
member, whatever source a request names.

5. Discovery and membership refresh run off the read path.

6. Control-plane processes never carry artifact bytes.

7. A chunk in flight or in the sparse cache is not fetched again unless a reader withdrew it.

8. No guest's read waits on a disk write, a budget, or a control-plane round trip.

## Failures

| Failure | Behavior |
|---|---|
| A peer is unavailable or refuses | The attempt fails; another source in the plan answers within the deadline |
| A restore's file arrives at another size | The fetch fails; every file it began is removed |
| A source's signing credential is still being fetched | Not ready: retried within the read's deadline; no attempt is spent |
| Every source fails | The read fails as unavailable, retryable; a restore's fetch removes its staging |
| A write meets a full disk | A cache write counts a failure and the chunk is fetched again; a fill or a restore's fetch ends with an error |
| A complete local object's file cannot be opened or read (a bad sector, too many open files) | The error is no answer: the read goes on to the cache and the sources, and the store lets the file go for 10 minutes, so a warm fetches what it lacks. Counted in `local_read_errors`; the first error and each that doubles the count are logged |
| A cached chunk fails its CRC32C | The record is cleared and the chunk is fetched again within the read's budget |
| A span fails its format's own check (a frame's checksum) | The span is withdrawn (flights and records) and read again from **remote sources only**, each asked alone under the check ([Bytes that fail their check](#bytes-that-fail-their-check)); only checked bytes are cached. A complete store that holds the object open lets its file go for 10 minutes at the withdrawal (every read asks it first, so the bytes came from it; counted in `local_damaged`). A complete local copy of the object is then compared, and renamed aside and removed if it differs; the next fill brings it back. A format that checks itself gets no CRC check beside its own |
| Discovery is unavailable | Origins and unexpired hints; members expire within 125 s |
| A member expired, or joined or started again and is not in the provider's view yet | The provider answers busy; the consumer passes it over for 100 ms. A read with that one peer to ask (a handoff's round, a hold with one holder) asks again after 50 ms, doubling to 500 ms, until its deadline |
| A root disagrees with the admitted artifact, manifest or chain | The read fails; it is never accepted from another source |
| A guest's read fails or passes `remote_read.guest_read_deadline_secs` (30) | A served disk's block request answers an I/O error and the device serves on; a page fault (a pager, a mapped pmem device, a memory device under guest memory) cannot return an error, so the VM ends. A pause waits for a fault in progress, for up to the deadline |

## Settings

| Key | Default | Effect |
|---|---|---|
| `remote_block.range_provider.enabled` | `true` | Serve ranges to peers |
| `remote_block.range_provider.bind_addr` | `0.0.0.0:0` | The peer endpoint's TCP listen address |
| `remote_block.range_provider.concurrency_limit` | 8 | The fewest reads in flight a provider grants one consumer |
| `remote_block.range_provider.max_read_bytes` | 4 MiB | Bytes per range read |
| `remote_block.range_provider.limits.max_requests` | 32 | Serves in flight |
| `remote_block.range_provider.limits.background_percent` | 50 | The share of serves background reads may hold |
| `remote_read.hedge.enabled`, `.quantile` | `true`, 0.95 | Hedging one origin |
| `remote_read.background_peer_first` | `false` | Background reads lead with a known holder |
| `remote_read.stream.max_window_bytes` | 4 MiB | The longest stream window (a chunk multiple, 256 KiB to 4 MiB) |
| `remote_read.stream.readahead`, `.readahead_percent` | `true`, 0 | Readahead |
| `remote_read.body_stall_percent` | 50 | Stalled body bound |
| `remote_read.guest_read_deadline_secs` | 30 | A guest's read deadline; 0 is refused |
| `remote_memory.playback` | `recorded_or_newest` | What a memory restore plays back ([Playback](#playback)) |
| `remote_memory.playback_install` | unset | Whether playback installs; unset follows the source, off for a local fault-loop chain |
| `remote_memory.playback_budget_mib` | 0 (1 GiB) | Bytes one restore plays back |
| `remote_memory.prefetch_pages` | 0 (64) | The pager's span |
| `remote_memory.pager_recovery` | `true` | A replacement remote process takes a pager's guest over ([node/memory/layers.md](../node/memory/layers.md#takeover)) |
| `remote.demand_ceiling` | 1024 | Guest-blocking requests in flight |
| `remote.background_budget` | 128 | Background requests in flight |
| `remote.window_budget_mib` | 512 | Window bytes on the wire |
| `remote.chain_index_mib` | 1024 | The indexes of all open disk chains ([the memory bound](../node/remote-process.md#memory-bound)) |
| `remote.decoded_cache_mib` | 128 | Decoded block cache |

## Open work

A foreground read races a hinted peer whatever the peer's past: a node whose peers never win sends one more request for each
guest miss, and nothing stops it. `discarded_bytes` against `fetched_bytes` shows what that costs. A read that joins a flight past the bytes the flight delivered waits for the prefix; how such a join is
served is not decided ([decisions/open-questions.md](../decisions/open-questions.md#far-joins)). The
time and the provider's CPU of a peer read over HTTP/2 on TLS are not measured
([decisions/open-questions.md](../decisions/open-questions.md#peer-transport-cost)).
