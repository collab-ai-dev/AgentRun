# Local disks

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | How a guest's disks are built on a node: one local writer over an immutable base, the two root modes a start chooses from, the page map of the disk area, its invariants and its settings |
| Owner area | storage |
| Depends on | [node/disks/format.md](format.md), [node/disks/operations.md](operations.md), [node/disks/chains.md](chains.md), [node/disks/roots.md](roots.md), [node/admission-and-capacity.md](../admission-and-capacity.md) |

## The model

**Every guest disk has one local writer over an immutable base.** A guest writes only its own local
delta. The base is either a complete flat file the node holds (a published image or a decoded
chain) or a read-only device that the remote process serves lazily over a chain. No disk is cloned:
every guest over one image reads it through one page cache, and a delta costs an inode and the
blocks its guest writes.

| Page | Holds |
|---|---|
| [format.md](format.md) | The byte layout of a delta, its map, its chain index and the device descriptor, with worked examples |
| [operations.md](operations.md) | The engine a VMM runs: reads, writes, zeros, flush, concurrency, the ring, errors |
| [chains.md](chains.md) | Seal, cut, holds, pins, folds, rebase, the depth limit, recovery and release |
| [roots.md](roots.md) | Root shapes, drives, images, served bases, filesystems, data directories and their shards, the disk guard |
| [versions.md](versions.md) | Disk versions: what a version is, the version store, folds behind the answers, rules, space, a reset of the host, the calls that would lose a data disk |

## Root modes of a start

The control process plans a start in two stages before it creates anything: a resolve stage reads
what the node holds and pins the start to immutable content; a pure planner turns that and the node
facts into ranked candidates and named rejections ([node/admission-and-capacity.md](../admission-and-capacity.md#planning-a-start)).

| Mode | Meaning | Reserves |
|---|---|---|
| `local_delta` | A delta of the guest's own over a flat file the node holds. No range request on any read. | One realization pin |
| `served` | A delta over the shared read-only device of the chain, through ublk | A device membership, queues, outstanding I/O, merged index bytes, sparse cache bytes, range permits |

| Start | What the node holds | Candidates, in order |
|---|---|---|
| Boot of a template | A current realization, and every lower realized | `local_delta`, then `served` |
| Boot of a template | No usable realization | `served` |
| Restore of a checkpoint whose disk chain is laid out on this node | The chain in the checkpoint's hold | `local_delta` over the hold's chain |
| Restore of a checkpoint whose disk is a published chain | The chain manifest | `served`; or `local_delta` over the image and one sealed delta once the node lays the chain out ([roots.md](roots.md#laying-out-a-published-disk)) |

The planner ranks a local root before a served one. It refuses a served root for a restore without a
sealed chain, because the template image lacks every write of the guest. It refuses a served root on
a node without a qualified block reader and ublk front end.

## Invariants

1. Every guest disk writes to a local delta; a served plan adds a shared read-only base. The VMM owns
writes independently of the process that serves inherited reads.

2. A restore reads the disk its checkpoint holds, never the template image.

3. A sealed delta never changes, and nothing rewrites a file a running process reads.

4. A discarded block stays owned and reads as zero; a block never falls through to a parent after a
discard.

5. A local writer publishes ownership by its allocation after the data is written; ordinary guest I/O
adds no persistence barrier.

6. Only a decode this node ran makes a realization, named by its assembly digest; a realization
decode reads only complete local objects.

7. A layout is judged from its files, never from a process mark.

8. The disk guard never evicts authoritative data, except the checkpoint of a paused sandbox whose
tenant archives nothing, at high pressure, after every archive that could free the bytes.

9. Room is accounted by filesystem; a full root refuses with its own retryable error.

10. Multi-disk means one data directory on each disk, each a shard. No disk is striped, no template is copied to
another shard, and nothing moves between shards.

## Failure behavior

| Failure | Behavior |
|---|---|
| The remote process restarts | Inherited reads of served bases wait in the kernel until the new process takes the device back; full-block and owned writes stay local and go on; no served root is planned until it serves |
| A backing answers nothing for `remote_block.device.worker_stall_secs` (120) | The node's keeper ends the VM; several hung at once are left 60 s for a process restart first |
| A writer cannot store a write or a zero | The guest gets an I/O error; the block keeps its owner |
| A served base fails for good | The VM is ended; acknowledged writes are in the local writer |
| A realization decode fails | The image stays unrealized; starts use a served root |
| A host reset | No file the node wrote is trusted: every store is emptied at the first start ([roots.md](roots.md#data-directories)). A realization is decoded again once the node holds the objects; a checkpoint with no stored publication is lost |
| A filesystem above `refuse_above` | Admissions that add bytes there are refused; running guests continue |
| A data directory's filesystem is above `refuse_above` | No new VM, template, closure or part goes there while another shard has room; a start tied to it is refused (`root_full`, retryable) |
| A data disk is lost | The templates and checkpoints homed on it are lost; the other shards serve on. The system directory's disk fails as the whole node |

## Settings

| Key | Default | Effect |
|---|---|---|
| `node.data_dirs` | `[node.system_dir]` | One directory on each disk the node uses; each is a shard, with its delta root `deltas/` ([roots.md](roots.md#data-directories)) |
| `capacity.disk.usage_refresh_secs` | 5 | How often the control and remote processes measure each data directory's filesystem |
| `local_cow.allocate_ahead_kib` | 32 | Chunk allocated at a writer's first write into it: a power of two from 8 to 1024, or 0 |
| `local_cow.settle_wait_ms` | 150 | The bound of the drain at a cut of a running Cloud Hypervisor drive; Firecracker's is a constant of the VMM, 150 ms |
| `local_cow.fold_fanin`, `hold_most` | 4, 16 | Fold tiers (2 to 30) and the deepest hold (1 to 30) |
| `remote_block.serve_held_images` | `false` | Boot on the device that serves the disk's chain a template whose files the node holds too ([roots.md](roots.md#a-boot-over-served-devices)) |
| `remote_block.lower_dax` | `auto` | Attach overlay images as DAX pmem |
| `remote_block.lower_device.max_devices` | 256 | Shared image devices at once |
| `remote_block.device.worker_stall_secs` | 120 | The hang bound of a backing |
| `remote_block.playback` | `on` | Play back the first reads recorded of a disk, and of its images, where a start founds their devices |
| `remote_block.playback_budget_mib` | 0 (1 GiB) | The most played back of one disk or image |
| `capacity.disk.evict_above`, `high_above`, `refuse_above`, `evict_to` | 0.85, 0.90, 0.95, 0.75 | Disk watermarks |
| `capacity.disk.node_reserve_mib` | operations guide | What the guest volume keeps out of what it sells |

All keys are in [operations/configuration.md](../../operations/configuration.md#storage).
