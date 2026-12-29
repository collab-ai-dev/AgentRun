# Storage: decisions and difficulties

| Field | Value |
|---|---|
| Status | Informative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The architecture-defining decisions of local copy-on-write disks (one writer in the VMM over an immutable base, ownership by allocation, no fsync, no reflink, allocate-ahead, tiered folds and a mapped chain index, queues and transport, the tail fold at the depth ceiling), and the analysis of the problems that cost most to get right |
| Owner area | decisions |
| Depends on | [decisions/README.md](README.md#how-to-read-a-record), [node/disks/README.md](../node/disks/README.md), [provenance.md](../provenance.md#measurements) |

Evidence is sandbox-lab's records DR-65, DR-167, DR-399, DR-417, DR-420, DR-426, DR-427, DR-432, DR-443 and DR-473, and its issues 440, 453, 483, 506, 515, 535 and 536.
Most of its measurements ran on a shared lab host; the records do not count them as qualification.

## Decisions

### ST-1. One local writer for each guest disk, in the VMM, over an immutable base

| Field | Record |
|---|---|
| Problem | A read-only server cannot lose an acknowledged write; full-block and owned writes must never wait for another process |
| Baseline | The VMM's own copy-on-write engine writes a delta file over a chain of sealed deltas and an immutable base; a served (remote) base is read-only and never sees a guest write, zero or flush ([node/disks/README.md](../node/disks/README.md)) |
| Alternatives | A writable upper in the remote process, served over ublk (a sparse file, a 2-bit bitmap and a journal): it held a device lock across checkpoints with every read behind it, made a handoff's source stop seconds long, and kept every cut, fork, round and recovery protocol twice. qcow2 inside Cloud Hypervisor (piloted: allocating random writes far slower than the delta engine). SPDK's blobstore (polling and process-wide pools, against density). dm-snapshot, dm-thin, NBD and vhost-user-blk are weighed in no record |
| Cost | Inherited reads and first partial writes still read the base; each VMM keeps its own map in memory |
| Failure | A terminal base failure ends the VM; a remote process restart stalls inherited reads only |
| Evidence | DR-399, DR-417, DR-432 (one writer for both forms, chosen by the owner); issue 453 |
| Qualification | The local disk acceptance of [implementation/acceptance.md](../implementation/acceptance.md#r1-standalone-node) and the rounds differential |
| Reversal | None recorded |

### ST-2. Ownership by allocation; no metadata on a data write; no fsync

| Field | Record |
|---|---|
| Problem | A first touch of each block must not serialize on a metadata write (a byte a block was about a million serialized writes for 4 GiB); every completed request must survive the VMM's death |
| Baseline | A writer's payload allocation records which blocks it owns; only zeros write map bytes (their own bytes, before any punch); a reopen rebuilds the map from the allocation and the recorded zeros ([node/disks/format.md](../node/disks/format.md#ownership-map)). Nothing syncs on the I/O path; a host power loss is outside the contract |
| Alternatives | A map byte written at each first touch; a journal; `fsync` at each flush |
| Cost | Correctness rests on filesystem semantics the node probes at start: the fragment size, `SEEK_DATA` and `SEEK_HOLE`, punch, direct I/O alignment, and FIEMAP's unwritten flag |
| Failure | A crash keeps every completed write and every recorded zero; a zero whose punch had not run before a crash reads its old data, which is the state before an unacknowledged zero |
| Evidence | DR-65; the engine's design in issue 483 |
| Qualification | Recovery tests of the engine; **kill-point tests, which sandbox-lab never built** (its issue 532), are owed by [implementation/fault-injection.md](../implementation/fault-injection.md) |
| Reversal | A product promise of durability across a host power loss |

### ST-3. No reflink and no `copy_file_range`

| Field | Record |
|---|---|
| Problem | Creates and restores must not serialize on one source file |
| Baseline | No create and no local resume clones a disk or a memory image; a restore lays a published disk out as its image and one delta of the layers above it; copies go through `splice` or a buffer ([node/disks/roots.md](../node/disks/roots.md)) |
| Alternatives | `FICLONE` of a base for each sandbox: clones of one source serialize on its inode, and a filesystem answered `ENOSPC` to a clone at low use |
| Cost | Copies cost their bytes where a clone would cost metadata |
| Failure | — |
| Evidence | DR-426 (amended 2026-11-15), reversing DR-08, DR-174 and DR-195 |
| Qualification | The restore burst of [implementation/benchmarks.md](../implementation/benchmarks.md) on a filesystem without reflink |
| Reversal | A filesystem whose clones do not serialize on the source |

### ST-4. A 32 KiB allocate-ahead chunk for small writes

| Field | Record |
|---|---|
| Problem | ext4 takes the inode lock exclusively for an allocating direct write, so the first writes of several queues serialize |
| Baseline | A direct payload allocates chunks of 32 KiB as unwritten extents at a write smaller than a chunk, into chunks that hold no data ([node/disks/operations.md](../node/disks/operations.md#allocate-ahead)) |
| Alternatives | No allocate-ahead; 64 KiB chunks (3 % faster for twice the extra disk); 16 KiB (later sequential writes 17 to 19 % slower); allocating ahead for large writes (lower rate, longer tail); a payload file for each queue (faster, but a format change everywhere) |
| Cost | About 1.00 to 1.07 times the written bytes on disk |
| Failure | An allocated-ahead block never written must read as unowned: a rebuild by `SEEK_DATA` alone takes it for data once a read cached it (ST-D2) |
| Evidence | DR-420: random first writes of four queues at depth 32 on Cloud Hypervisor 1,237 and 1,242 MiB/s against 477, p99 1.0 to 1.1 ms against 7.2 ms; one queue on Firecracker 899 against 742 (issue 483 evidence `allocate-ahead-2026-11-03`, shared host) |
| Qualification | The first-write bench of [implementation/benchmarks.md](../implementation/benchmarks.md) and the allocate-ahead rebuild probe |
| Reversal | A filesystem whose allocating direct writes do not serialize |

### ST-5. Tiered folds in place and a mapped chain index

| Field | Record |
|---|---|
| Problem | Captures add a delta each; attaching a deep chain read every map, and a chain past its depth limit refused captures |
| Baseline | A capture folds the deltas of its lowest level that holds four into one of the next level, in place, before it publishes; a chain index maps each block's owner and is mapped read-only at attach ([node/disks/chains.md](../node/disks/chains.md)) |
| Alternatives | Background merges (a capture depended on merges keeping up, and holds became unrestorable). ST-9 allows them for one kind of chain alone, where neither holds |
| Cost | Tiered folds copy about 1.88 times the bytes written (DR-427); a fold reads one run at a time |
| Failure | A fold writes a new file; names only gain; an engine keeps reading the files it holds open |
| Evidence | DR-427 |
| Qualification | A model test that folds stay within their bound; the chain maintenance bench (M-35) |
| Reversal | None |

### ST-6. A publication at the depth ceiling folds its tail

| Field | Record |
|---|---|
| Problem | A chain at the portable depth ceiling must still publish |
| Baseline | The newest layers fold into one so the chain keeps one slot; a running round prepares the fold for the stop ([node/disks/chains.md](../node/disks/chains.md#depth-limit)) |
| Alternatives | Refusing the publication (an availability loss: a long-lived sandbox could no longer checkpoint); a background compaction alone, with no fold at the ceiling (a sandbox whose writes outran its compaction could no longer checkpoint). The design keeps both: the background compaction near the ceiling ([node/disks/chains.md](../node/disks/chains.md#chain-compaction)) and the fold at it |
| Cost | Each later publication at the ceiling rewrites its tail layer again: about 21 ms a MiB of decoded source (M-35) |
| Failure | — |
| Evidence | The source's publication code at the checkpoint; M-35 |
| Qualification | A publication test at the ceiling |
| Reversal | A measured rewrite cost at the ceiling that the background compaction does not keep chains away from |

### ST-7. A queue for each vCPU, indirect descriptors and large segments

| Field | Record |
|---|---|
| Problem | One queue bounded a guest's I/O; large requests used many ring entries |
| Baseline | A writable drive takes a queue for each vCPU (at most 4), offers indirect descriptors and 254 segments ([vmm/firecracker.md](../vmm/firecracker.md#local-cow-engine)) |
| Alternatives | One queue (Firecracker's upstream default); offloading reads to the kernel's worker pool (one queue's latency up 23 %, CPU doubled) |
| Cost | One worker thread a queue beyond the first |
| Failure | Queues share one map: holds keep partial writes from racing ([node/disks/operations.md](../node/disks/operations.md#range-concurrency)) |
| Evidence | DR-443: four workers at depth 32 of 4 KiB random overwrites reached 470,388 and 465,999 IOPS with four queues against 204,640 and 201,577 with one (shared host, `sandbox-bench-local-disk`); issue 506 |
| Qualification | The device bench |
| Reversal | None |

### ST-8. One data directory on each disk, each a shard of its templates and guests

| Field | Record |
|---|---|
| Problem | A cold burst of creates read every byte from one disk: on a node of two disks, 1,259 MiB from the data directory's disk and 8 MiB from the second, because a hard link does not cross a filesystem and every store a restore links stayed on one |
| Baseline | One data directory on each disk, each a shard of its templates and guests; a template's home is the shard whose snapshots hold the fewest bytes when it arrives; builds, restores and pauses of the template stay there; placement reads a measurement refreshed every 5 s; disk pressure judged over the data directories together ([node/disks/roots.md](../node/disks/roots.md#data-directories); D-48, D-49) |
| Alternatives | A home by a hash of the digest (spreads by chance: 13 and 7 of 20 as readily as 10 and 10); by decoded bytes (a shared 9.4 GB base layer drew every template to the other disk); by the least used fraction of the filesystem (every arrival went to the emptier disk: 2,151 MiB read from one disk, none from the other); by template count (an 8 GiB and a 1 GiB template are not one load); one filesystem striped over the disks (fails as one disk; rejected by the owner); a copy of a hot template on every shard (rejected by the owner) |
| Cost | A burst of one template reads one disk. A base a snapshot or pin keeps from another disk is copied once for each. A lost data disk loses the templates and checkpoints homed on it |
| Failure | A shard above `refuse_above` takes no new VM; a start tied to it is refused retryably; the system directory's disk fails as the whole node |
| Evidence | DR-473, DR-167 (amended); issue 536: two disks each read about 3,245 MiB in a cold burst over 20 templates (M-285) |
| Qualification | The two-disk burst of [implementation/benchmarks.md](../implementation/benchmarks.md): each disk reads its homed templates' share |
| Reversal | A host whose disks differ so much in speed that a home by bytes overloads the slower |

### ST-9. A chain that keeps disk versions is folded behind the answers

| Field | Record |
|---|---|
| Problem | A disk version is taken while the guest runs, in a few milliseconds, as often as each minute. A fold inside the call (ST-5) would add the copy of up to the whole disk to a call that has to stay under the guest's notice, and a version store has no capture that could carry it |
| Baseline | For the chains of a version store alone, one thread of the node folds behind the answers: for garbage, for depth and for the bound of files, by a pure choice over the newest chain ([node/disks/versions.md](../node/disks/versions.md#folds)). The stores have turns of one fold each, so a large disk costs a small one the wait for one fold. The fold writes a new file and takes the newest name of the files that it joined, so no version and no record changes. Every other chain keeps ST-5: a capture folds in place before it publishes |
| Alternatives | A fold inside the take (the call would last as long as the copy, and a take each minute could never rest); no folds (a chain is full after 31 versions, and space of dropped versions never comes back); the fold of ST-5 at each capture (a version store has none) |
| Cost | A take can meet a chain whose folds are behind: it is refused as retryable and asks again. The running VM has a chain of its own that must stand on the folds of every disk that keeps versions, or it fills up while the store's stays short. The bound of the folds (28 files) lies below the bound of the engine (32), so three takes fit while one fold is written. One thread folds for the whole node, and how far it is behind is a metric |
| Failure | What ST-5 rejected background merges for does not hold here. A version is the name of one file and its hold is the store itself, so a fold that is late or that fails leaves every version readable; a take never waits for a fold, it is refused at the bound. A fold that dies leaves its partial file in `merging/`, which the start removes |
| Evidence | The measurements of the design that this follows: 150 to 480 versions of one sandbox with a real guest, 400 in a store with the real engine, 17,280 by the pure functions |
| Qualification | A model test that reads every version and every clone after each step, with folds between them; takes in a row past what a chain has room for, with nobody waiting for a fold, of which none fails for another reason than "the versions are being folded" (test `takes_in_a_row_are_refused_for_nothing_but_folds_that_are_behind`); a real guest whose two disks take 36 versions in a row, on each VMM |
| Reversal | Folds that fall behind in ordinary use: more than one fold thread, before any fold moves into the call |

### ST-10. A data disk that keeps versions holds the tenant's work

| Field | Record |
|---|---|
| Problem | A scratch disk held only what can be made again (build caches, downloads), so every capture that may move left it out without a word. A data disk whose versions are kept exists for its content: the same capture would lose the work of an agent as the side effect of a pause |
| Baseline | A scratch disk that keeps versions is a data disk. A capture, a fork, a move or a create that would lose it is refused by name, before anything is written down or stopped, with the way that works in its message: only a pause to memory that stays on its node keeps the disk ([node/disks/versions.md](../node/disks/versions.md#calls-that-would-lose-the-disk)). A template of the root alone never claimed the disk and is allowed. A scratch disk without versions keeps its old rule |
| Alternatives | Archive the data disk with the sandbox (the archive would need every version or drop them; a durable version is the way to another node already); a quiet change of an archiving pause into a local one (the tenant asked for a pause that survives its node, and learns the difference when the node is gone); a warning in the answer (an agent does not read it) |
| Cost | A sandbox with a data disk cannot be archived, moved, forked or replicated; an evacuation names it as unmovable. A plain pause under a policy that archives is refused, and the message names `node_local` |
| Failure | A door that does not ask loses the disk silently. The verdict is one pure function over every kind of capture, and a new kind does not compile before it has an answer |
| Evidence | — |
| Qualification | A test that walks every kind of capture and every door, and after each refusal finds the guest running and the list of versions unchanged |
| Reversal | A way to carry a data disk with its versions to another node in one capture |

## Difficulties

| Problem | Why it is hard | What went wrong in sandbox-lab | The answer | Test | Residual risk |
|---|---|---|---|---|---|
| Crash consistency with no fsync | Ownership must be derivable from what the filesystem keeps | — | ST-2: allocation is data; a zero records its own map bytes before it punches; a reopen rebuilds | Engine recovery tests | No kill-point tests in sandbox-lab; power loss outside the contract |
| ST-D2. Unwritten extents | `SEEK_DATA` reports an unwritten extent as data once a read has cached its pages | A rebuild would take an allocated-ahead, never-written block as owned zeros and hide the parent's bytes | The rebuild drops unwritten extents through `FS_IOC_FIEMAP` with `FIEMAP_FLAG_SYNC`; a start-up probe reads an unwritten chunk into the cache and checks the rebuild | The allocate-ahead rebuild probe | Shown on ext4 only |
| Zeros of two queues in one map page | Map writes are not atomic across queues | Whole-page map writes let two queues' zeros erase each other's bytes | Each zero writes only its own blocks' map bytes | A test of two queues' zeros in one map page surviving a seal | — |
| Partial writes across queues | A read-modify-write races another queue's write of the block | Multi-queue was first refused; a stripe-lock prototype was dropped; tests had driven every engine on one thread | Holds alone and whole, a 20 µs retry, at most 31 engines an image | A test of queues on threads of their own losing no sector | The 31-engine ceiling |
| Failure isolation | One failed request must not end a disk | Any failed request failed the engine, so a full filesystem ended the disk | A request fails alone; only a failed sync flush, or a seal write whose wait fails and may still be in flight, is fatal; a seal write that completes with an error refuses the seal and the engine runs on | Review tests | A failed sync ends the drive (no AgentRun disk uses sync) |
| Locks and file lifetime | `io_uring` drops file references after its last completion; a forked child holds descriptors until it execs | A seal right after a VMM exit was refused; a switched child was not locked, and two engines could write one delta | A 1 s lock retry; the child locked at the switch | Switch tests | Registered files would keep a lock past a close |
| A bounded cut | A drain on the VMM's thread stalls the guest's other devices | Firecracker drained without bound and stalled the network | Settle within 150 ms or refuse | A test that a bounded drain answers at its bound | Cloud Hypervisor keeps upstream's drain, up to 30 s, as sandbox-lab does (the owner's decision of 2026-11-30) |
| Performance against native | Every block has an owner lookup; allocations take filesystem locks | Cloud Hypervisor's random writes at depth 32 ran far below raw; direct-I/O overwrites in Firecracker ran about a third below stock; an A/A run of unchanged code moved up to 19.8 % | Allocate-ahead, queues, segments; through the guest's page cache the gap was within 2 % | The local disk bench on a quiet host (owed) | Unqualified on a quiet host; Firecracker's gap unexplained |
| Read-ahead in the guest | Read-ahead dirties pages a write did not touch | An 8 MiB read-ahead halved 4 KiB buffered writes | Each disk reports an optimal I/O of half of 1 MiB | The guest I/O bench | — |
