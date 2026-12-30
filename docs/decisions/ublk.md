# ublk devices: decisions and difficulties

| Field | Value |
|---|---|
| Status | Informative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The architecture-defining decisions of the ublk devices the remote process serves (ublk over other block transports, one device a checkpoint shared by its restores, a device stock, kept devices, marks, ring threads, the descriptor order and recovery), and the analysis of the problems that cost most to get right |
| Owner area | decisions |
| Depends on | [decisions/README.md](README.md#how-to-read-a-record), [node/ublk-devices.md](../node/ublk-devices.md), [node/remote-process.md](../node/remote-process.md) |

Evidence is sandbox-lab's records DR-74, DR-78, DR-79, DR-175, DR-185, DR-231, DR-330, DR-375, DR-378, DR-390, DR-392, DR-408 and DR-456, and
its issues 096, 445, 453, 554, 556, 557 and 558. Numbers are from its shared lab host.

## Decisions

### UB-1. ublk, not NBD, TCMU or FUSE, for bytes the node does not hold

| Field | Record |
|---|---|
| Problem | A guest must read a remote or layered base through the kernel's block layer and page cache, and the device must survive its server's death |
| Baseline | A ublk device served by the remote process from lower layers and remote ranges ([node/ublk-devices.md](../node/ublk-devices.md)) |
| Alternatives | NBD (a network protocol with its own flush and reconnect semantics); TCMU (needs an upstream service); FUSE (never on a block path); a fault loop in user space (a device read cost about 0.11 ms against 0.28 ms for the fault loop on a 2 GiB guest, DR-79) |
| Cost | Kernel behaviors of the ublk driver that the node must work around (UB-D1 to UB-D4) |
| Failure | Recovery keeps a device's requests across a server restart only with both recovery flags (UB-6) |
| Evidence | DR-74, DR-78, DR-79, DR-82 |
| Qualification | The ublk tests on Linux of [implementation/test-strategy.md](../implementation/test-strategy.md) |
| Reversal | A driver feature that removes the recovery dependency, or a measured better transport |

### UB-2. One memory device for each checkpoint, shared by its restores

| Field | Record |
|---|---|
| Problem | Restores of one checkpoint on one node must share one page cache |
| Baseline | One device a checkpoint or base; every VM that restores it maps it ([node/memory/README.md](../node/memory/README.md)) |
| Alternatives | A device for each VM (the page cache holds the checkpoint once a VM) |
| Cost | A cross-tenant timing channel through the shared page cache (accepted); a source read that fails ends every VM on the device |
| Failure | See Cost |
| Evidence | DR-79, amended by DR-408 |
| Qualification | The restore burst of [implementation/benchmarks.md](../implementation/benchmarks.md) measuring host memory |
| Reversal | None |

### UB-3. A stock of added devices, kept devices, and one control ring

| Field | Record |
|---|---|
| Problem | Adding and starting a device serializes on host-wide kernel locks: a burst of starts waits on them |
| Baseline | Devices are added ahead of demand into a stock of each shape; where the driver resizes, 128 disk devices and 128 memory devices are kept started ahead of demand from the process's start, and a served disk's device stays started for the next disk of its shape after its VMM is reaped; every control command rides one ring ([node/ublk-devices.md](../node/ublk-devices.md#the-device-stock)) |
| Alternatives | An add on each start; a flat-file clone for each restore (waited 1.2 to 1.3 s at the median in a burst of 1,000, and once gave guests a disk of zeros) |
| Cost | A stocked device costs its queues' requests, a character device and its ring: about 0.1 MiB for one queue of 64 tags and 0.25 MiB for four. A started device kept ahead or between two disks costs the host about 1.5 MiB (M-297): 256 of them about 0.4 GiB on an idle node. Where the driver resizes, no added device of the memory or disk-base shape is stocked from the start, so a burst of more than 128 distinct checkpoints or images adds each further device on its path (not measured) |
| Failure | `START_DEV` took 350 to 380 ms at the median at 1,000 concurrent starts, on the kernel's one `kernfs` lock (DR-375); `ENOMEM` from per-CPU allocations hit about a tenth of a burst (retried) |
| Evidence | DR-231 (`ADD_DEV` 1,078 and 2,268 ms at p50 and p99 in a burst, on the driver's control mutex), DR-375, issue 445 |
| Qualification | The device bench of [implementation/benchmarks.md](../implementation/benchmarks.md) at 1,000 starts |
| Reversal | A driver without host-wide serialization of add and start |

### UB-4. A few ring threads and one read pool, not a thread for each queue

| Field | Record |
|---|---|
| Problem | A thread a queue made about 5,000 threads in a burst of 1,000 restores (4,713 of the process's 5,081) |
| Baseline | 64 ring threads serve every queue, and their reads run on one pool of 64 threads; the batch commands stay off ([node/ublk-devices.md](../node/ublk-devices.md)) |
| Alternatives | A thread a queue; sizing the pools by CPU count (the code fixes them: a host's CPUs do not say how many devices it serves) |
| Cost | Queues share threads; a slow read holds a pool thread |
| Failure | — |
| Evidence | DR-390: at 1,000 restores the remote process's peak fell 15 to 17 % and it ran 1,894 to 3,311 threads at the read-back instead of 5,231, with no restore slower (issue 445, lab host). DR-390 amended: at 1,000 restores of 128 checkpoints whose parts the node holds, the last guest was ready after 502 to 513 ms with 64 ring threads against 564 to 638 ms with 16, for 48 more threads (M-298). The batch commands beside 64 ring threads were no faster (DR-392 amended, M-300) |
| Qualification | The device bench |
| Reversal | None |

### UB-5. A mark on each device, and a sweep only under the mark's lock

| Field | Record |
|---|---|
| Problem | Devices outlive the process that made them; a sweep must never delete a device another live process serves |
| Baseline | Each device carries its process's random mark in `ublksrv_flags`; a sweep deletes a device only under its mark's file lock: an unstarted one by its mark, a started one where a record of the node names its mark and its disk's sequence number ([node/ublk-devices.md](../node/ublk-devices.md#device-marks)) |
| Alternatives | Sweeping by age or by ID |
| Cost | One file lock a mark; two small records in memory for each start and stop |
| Failure | A started device that no readable record names is never swept (a leak until the host resets) |
| Evidence | DR-330 |
| Qualification | Sweep tests with two processes |
| Reversal | None |

### UB-6. Block devices on the lowest descriptors, recovery with reissue, and a teardown that runs every step

| Field | Record |
|---|---|
| Problem | A dying remote process must release what its replacement needs before a block device's last close, which may wait for a read only the replacement answers |
| Baseline | Block devices sit on the process's lowest descriptors (a dying process releases them last); the node lock is a record lock; a new process takes devices back by the recovery sequence, sends no device a second recovery, and stops one that it failed to recover after telling its members; a teardown stops while queues serve, joins, deletes, and runs every step even after a failure ([node/ublk-devices.md](../node/ublk-devices.md#recovery-by-a-new-remote-process)) |
| Alternatives | A helper process that holds descriptors; unsharing the descriptor table; `UBLK_F_USER_RECOVERY_FAIL_IO` (absent on the kernels measured) |
| Cost | The release order is the kernel's behavior, not a contract |
| Failure | Without the reissue flag a recovered device drops the guest's writes that were at the dead server |
| Evidence | DR-175, DR-185 |
| Qualification | A drill that kills the remote process while a device's last close has a read in flight |
| Reversal | A kernel contract for the release order |

### UB-7. The node sets a memory device's read-ahead

| Field | Record |
|---|---|
| Problem | A guest's fault reads around itself the read-ahead its device had when its VMM opened it, and a host's tuning raises every disk to megabytes some time after the disk is added |
| Baseline | The remote process sets 128 KiB with the block layer's ioctl as it presents the device, and again during the first 1.6 s on a device it started for the restore ([node/ublk-devices.md](../node/ublk-devices.md#the-read-ahead-of-memory-and-image-devices)) |
| Alternatives | The host's window (4 MiB: bursts 50 to 220 ms slower with devices started ahead); writing `read_ahead_kb` (freezes the queue on kernels from 6.14); 16, 32 and 512 KiB and 4 MiB (slower in the measured bursts, M-299) |
| Cost | One more open of each memory device, on a reserved descriptor, until the device stops |
| Failure | A refused set leaves the host's read-ahead; the restore goes on |
| Evidence | DR-378 and DR-456 (amended 2026-11-26), issue 557 (M-299) |
| Qualification | The burst of 1,000 restores over 20 and 128 checkpoints with devices started ahead |
| Reversal | A kernel that lets a mapping choose its own read-around for a file it did not open |

## Difficulties

| Problem | Why it is hard | What went wrong in sandbox-lab | The answer | Test | Residual risk |
|---|---|---|---|---|---|
| UB-D1. Recovery after the server dies | The driver notices a dead server only by a periodic monitor, seconds later; the dead ring holds the character device | `START_USER_RECOVERY` answered `EBUSY` while the dead ring held the device; a queue thread that dropped `CAP_SYS_ADMIN` made `STOP_DEV` and `DEL_DEV` fail with `EPERM`, and 3,057 devices leaked | Wait for `QUIESCED` or `DEAD` (12 s), retry `EBUSY` (5 s), clear the capability only around arming | ublk tests on Linux; a test that a queue thread keeps the capability it needs | Recovery is the kernel's behavior, not a contract; not shown on every supported kernel |
| UB-D2. A dying last opener | A block device's last close can wait for a read only a replacement answers | A dying last opener hung in the kernel and its lock outlived it; an uninterruptible close pinned the mm | Lowest descriptors; a settle in user space of at most 30 s; `O_DIRECT` only | A drill that kills the process mid-close with a read in flight | — |
| UB-D3. Serialized control commands | Add and start take host-wide locks | `ADD_DEV` queued on the driver's mutex; `START_DEV` waited on `kernfs`; `DEL_DEV` could wait forever on one kernel; a start's partition scan read the first sectors | A stock, kept devices, one control ring, `UBLK_F_NO_AUTO_PART_SCAN`, a delete on a thread of its own | The device bench at 1,000 starts | `ENOMEM` of `START_DEV` has no known cause |
| UB-D4. A rejoined member | A replacement must not start a second device under a live VMM | A reopened member founded a new device under a live VMM; the stock raced its refill (3 of 5 runs failed) | A reopened member only rejoins; the stock takes kept devices before its refill starts | Tests that a reopened member rejoins and starts none | — |
