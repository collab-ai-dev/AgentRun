# ublk devices

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | Every ublk device of the remote process: the device stock, device marks and the sweep, the host's room, the driver's capabilities, control commands, a device's start, a queue's end, batch queues, a device's stop, a paused guest's device, disk devices kept started, devices started ahead, and queue counts |
| Owner area | node |
| Depends on | [node/remote-process.md](remote-process.md), [vmm/host-qualification.md](../vmm/host-qualification.md) |

## Purpose

Every memory device, served disk base and shared image device of a node is a ublk device of its remote
process. This page says how the process gets a device for a start without paying the driver's host-wide
add on the start's path, how it keeps the devices it adds from outliving it unseen, and what a start
costs.

## The device stock

A start takes a ublk device the process **added ahead of demand and never started**: the Linux 6.8
driver adds one device at a time for the whole host, and a stocked device keeps that wait off the
start's path. The start gives the device the size and attributes of its disk and goes on from its
parameters. **Measured** (M-77): in a burst of 1,000 restores the add step took 1,078 / 2,268 ms (p50 / p90), with 4,482 of
4,514 s off-CPU on the driver's one control mutex, and `START_DEV` 93 / 263 ms; a bench of 1,000 devices took 132 ms at the
median to add alone and 848 / 1,342 ms to start fully. The high watermark rose from 2,048 to 4,096 after 305 of a burst
of 1,000 restores found no stocked device.

1. One stock per **shape**: queue count, queue depth, largest transfer. Recovery and data copy are the
process's for every device it adds.

2. A kind's count is the devices the process keeps ready for it in all: `pool.ublk.disk.low_watermark` (128)
and `pool.ublk.memory.low_watermark` (128). A device serves every guest of its image or of its checkpoint, so
a count is the images a node starts at once, not its guests. The floor of a shape's stock is its kind's count
less the devices the process keeps started ahead of demand for that kind ([Devices started ahead](#devices-started-ahead)):
0 where it starts them ahead, the count where it does not. The memory device's shape has its stock from the
process's start only where its floor is above 0. Every other shape gets its stock at its first start, or at
the process's start for the shape of a device it takes over. Where the disks' base shape and the memory
device's shape are the same, they share one stock, whose floor is the sum of both floors.

3. A start that finds none adds its own device under the process's mark and raises its shape's target
by one.

4. One refill thread per shape adds devices up to the target while the host holds fewer than
`ublks_max` less a reserve of an eighth of it (at least 256). A refill reads the host's count at most
every 250 ms while the host is below the limit less twice the reserve, and before each add past
that. **Refills yield to starts**: they add one device at a time while a device starts and for 100 ms
after the last start, unless a stock is below its urgent floor (a sixteenth of its floor, 1 to 64),
because a start's `START_DEV` registers its disk under the locks an add takes. An add over 20 ms and
four times slower than the fast ones holds the refills back. A shape no start asked for 300 s falls
back to its floor. A failed add backs off.

5. `pool.ublk.high_watermark` (4,096) is the stocks' total. A shape grows into what the other shapes' targets
leave, and never into another shape's floor. The total bounds what the driver's limit, the process's
descriptors and the host's memory give to added devices.

6. A start ahead of demand takes a stocked device where its shape's stock holds one, and else adds its own. It
is no demand: it counts no hit and no miss, and raises no target.

7. A stocked device's record (`<system_dir>/device-stock/<id>`) holds the mark it carries. A start removes
the record before it takes the device.

8. At stop, the process stops refilling and leaves its stock in the kernel with the records. At start,
it takes the lock of each mark its records name (looking again 5 times, 20 ms apart, at a lock a
fork's descriptor copy may still hold), takes into its stock each recorded device that still carries
the mark, was never started and has the flags it stocks, and keeps the mark's lock for life. A
`device-sweep` thread deletes the rest, so neither a stop nor a start waits for a deletion.

9. A teardown sends `ReleaseStock` before it stops the process: delete each stocked device and its
record at once, stock none until restart, and stop every lower no execution is a member of.

10. A stopping process waits at most 1 s for its refills. An add the exit cuts off carries the mark, and
the next start's sweep deletes it.

A stocked device costs its queues' requests, its character device and the ring it is commanded
through: 80 to 105 KiB for one queue of 64 tags and 195 to 275 KiB for four, two descriptors, and no thread
(measured over 3,000 devices added 64 at a time, M-77). At start
the process warns where its stocks could take the reserve a refill leaves to starts, or where the
driver's limit is below 8,192.

## Device marks

A device that was added and never started belongs to the driver: the kernel deletes nothing when the
process that added it dies. So each remote process proves it lives:

1. At start, before its first add, the process mints a random mark and creates its file in
`pool.ublk.mark_directory`, one tmpfs directory for every node of the host: it creates the file
under another name, locks it with `flock`, and renames it into place without replacing, so no sweep
finds it unlocked. It holds the lock for life. A process whose host qualifies ublk refuses to start
where it cannot mint one.

2. Every device it adds carries the mark: a random non-zero u64 written into the device's `ublksrv_flags` at `UBLK_CMD_ADD_DEV`, which the kernel
keeps and reports in `GET_DEV_INFO`.

3. The sweep lists `/sys/class/ublk-char/ublkc<N>`, reads each device's information with `GET_DEV_INFO`, and treats a device as unstarted when its
state is `UBLK_S_DEV_DEAD` and its `ublksrv_pid` is 0 or less. It deletes an unstarted device only where its mark's file exists **and** its lock can be
taken, which proves the holder gone, and deletes under that lock. It removes the file once every
device of the mark is gone. A device whose mark has no file is never touched; a started device is
never the sweep's.

4. Each deletion waits while a start runs and for 100 ms after the last, as a refill does: the driver takes deletions one at a
time host-wide. A pass waits 5 s for that in all; where the starts never pause, each device left then waits 100 ms at most and is
deleted beside them, since dead devices count against the host's limit (design goals, not measured). The refill deletes a surplus
by the same rule.

5. Nothing waits for a lock. While a predecessor's mark is still held (a release of a block device's
last open can wait for reads only a successor answers), the sweep runs again up to 8 times, 15 s
apart.

## The host's room

A `device-room` thread counts the host's devices once at start, and every second while a device of this
process starts or the room is low. The room is **low** when the host holds its limit less 64 devices or
more. Each beat carries it. While it is low, the control process leaves the memory device out of the
facts its placement offer reads: a restore that reads remote memory is refused as infeasible here and
retried on another node. The driver's limit is read once, at start.

## The driver's capabilities

Decided once at start from the driver's feature word. A process whose configuration serves a device
requires `ublk` and refuses a host without it; one that serves none does not probe it.

| Capability | Setting (default) | Without it |
|---|---|---|
| Worker recovery | `remote_block.device.worker_recovery` (`auto`) | A device whose server dies fails its I/O; the remote process cannot restart under its guests |
| User copy | `remote_block.device.user_copy` (`auto`) | Each queue holds a buffer for every tag |
| Batch I/O (Linux 7.0) | `remote_block.device.batch_io` (`off`) | One command per tag on the queue's ring thread; needs user copy |
| Update size | `pool.ublk.update_size` (`auto`) | A kept disk device serves only a disk of its own size, and no device is started ahead of demand: the kinds' counts are kept added |
| `cachestat` | `pool.ublk.cachestat` (`auto`) | No disk device is kept started, after a disk or ahead of demand; every disk start starts its own, and the disks' count is kept added |

`auto` uses the capability where present; `on` refuses a host without it; `off` never uses it.

## Control commands

Every device's add, parameters, start, recovery, stop and delete ride the process's **one control ring**,
driven by one `ublk-control` thread; a caller hands its command over and waits. The 6.8 driver answers
`EAGAIN` to a control command handed over without leave to block, so `io_uring` runs each command on a
worker of the control thread's io-wq, at most `remote.device_control_workers` (four per CPU). A device
holds no ring and no descriptor of its own to be commanded through. The control thread keeps the
credentials of its creator; no ring thread issues a control command.

## A device's start

1. Add the device or take a stocked one; publish its parameters.

2. Where the driver offers `UBLK_F_NO_AUTO_PART_SCAN`, ask for it. Otherwise each queue arms on the ring
thread that serves it, which **clears `CAP_SYS_ADMIN` from its own effective set before the queue's
first fetch and sets it again after**, so the driver counts no queue as privileged and the kernel
adds the disk without scanning partitions. A thread cleared of the capability is never one a
runtime's blocking pool can inherit from: a pool thread made from it would have `STOP_DEV` and
`DEL_DEV` refused with `EPERM`, which leaves devices on the host after a teardown.

3. `START_DEV`; devtmpfs makes the node before it returns, so the start checks the node once and fails at
once where it is not there.

4. A `START_DEV` that answers `ENOMEM` (the kernel's per-CPU allocator empty in a burst; nothing in the
kernel log) leaves the device added and unstarted: the start asks again up to 5 times, 20 ms more
later each time, before the error is the start's. Without the retry, two of three cells of 1,000 restores lost 114 and
124 restores to it (the bound is a design goal).

5. Answer the started device first; then, on a device of one hardware queue (the only kind the block
layer gives an elevator), ask for no elevator, which freezes its queue while the node hands the
device to the VMM. Measured: the switch costs 65 ms at the median of a cold burst of 64 restores (about a tenth of a
restore) and pays for itself, since under `mq-deadline` a one-queue disk served about a third fewer 4 KiB reads at QD8;
a partition scan, which the add skips, cost 17.8 ms on average.

The start logs each step's time (add, parameters, arm, start, node), its queue count, and the requests
the kernel sent inside `START_DEV` (0 where the scan is skipped).

## A queue's end

A queue ends when the driver aborts its fetches as the device stops, when its supervisor ends it, or
when its ring fails. Every end closes the ring on the process's one closing thread (opening and closing
a ring wait on the mmap lock; a ring thread that waited there would hold every queue it serves). The
driver may still copy into the buffer of a tag it holds after the close returns, so a ring closed while
the driver holds a tag keeps its buffers for the rest of the process. A read that panics on the device
pool is answered `EIO` and raises the device's failure; under user copy the queue goes on.

## Batch queues

With the driver's batch commands (Linux 7.0), the ring thread holds the queue's one multishot fetch;
each completion carries up to 128 tags in a provided buffer; a pass serves its tags and commits every
answer in one commit; a read that ends on the pool commits on the thread it ends on, through that
thread's own ring; a stopping device answers its last requests, then ends the fetch with
`IO_RES_ABORT`. Off by default, and measured: at 1,000 restores with 64 ring threads, the batch commands were faster in
one burst of four and slower in two at the mean (M-300). They save a pooled read's wait for its ring thread, 245 to 264 µs,
and move the copy and the commit onto the pool, whose reads then wait 199 to 232 µs for a thread against 148 to 167 µs.

## A device's stop

Every stop runs on a thread of its own and takes a **turn**, whoever asked (a retired image, a memory
device, an expired kept device, a teardown). A stop takes a disk out of sysfs under the lock a
`START_DEV` registers under, and waits for RCU grace periods:

1. At most 16 devices stop at once.

2. While a device starts, one device stops at a time.

3. A stop waits at most 5 s for its turn, then goes ahead: a device whose requests nothing answers
would hold its turn without end.

A close of a memory backing is the one case a caller waits for: it answers once its device is gone,
within its grace.

**Every open goes before a close.** `DEL_DEV` waits for every open of the block device, so a close asked while one is held
waits out its grace and leaves the device behind it. A run's VMM is gone before its backings close, and the control process
closes its own descriptor of a root device before it asks. Each teardown logs its steps' times (the turn, `STOP_DEV`, the
queues' joins, `DEL_DEV`) at debug.

**A device's record goes before the device.** The kernel gives a freed ublk ID to the next device it adds, so on every way a
device stops (a close, a failure, an aborted or panicking backing task, a failed step after the start) the record naming its ID
is removed **first**, on the thread that stops it, and only then come `STOP_DEV` and `DEL_DEV`: a crash between the two leaks an
unnamed device and never takes another tenant's. Keeping a disk base started removes the old record, fences the backend, then
writes the kept record (`started-disks/<id>`) through a record job handed the supervisor, so a cancel cannot recycle the device
while a record naming it is still being written. A kept device's record goes only **after** the device is gone, so a process that
dies between the two leaves the record for its successor's sweep. Every start (with its elevator switch), recovery and stop runs
on a dedicated thread, never on the serving runtime's blocking threads: their kernel waits are answered by reads that run there,
and a pool filled by these calls would deadlock. A device held across awaits between its start and its owner is stopped on its
own thread if dropped.

## Failure of a shared device

A memory device, a served disk base and a shared image device each serve many executions. A shared device
whose queue fails, or whose server ends, **tells its members before it stops**: its state moves to `ended`
before its record's last write and before the stop, so a member's VMM, which keeps an open of the device
until it hears, is ended by its keeper (`end_reason: backing_lost`), and **no new start joins a stopping device**. A later end is never
turned back into `presented`. The delete of the device waits for every open, so telling first is what lets
the delete finish. A single failed read of a memory device fails that request with an I/O error and the
device serves on; a failed read of a served disk answers the guest an I/O error.

## A paused guest's device

**A paused guest holds no device.** Its hold keeps the record of the device beneath its deltas (the
chain, with no device number and no lease), so once its VMM is gone the device retires as any other. A
resume takes the chain from the record and a backing, which joins a device of that chain, takes a kept
one or starts one. A device binding is never copied: a device kept started for the next image keeps its
number, so a copy past its lease would open another tenant's disk.

## Disk devices kept started

An immutable disk device can stay started for another source after all memberships and descriptor
leases end. A start handed one skips `START_DEV` and the elevator switch; the release before it skips
`STOP_DEV` and `DEL_DEV`.

1. The pool proves no execution or captured chain retains the device incarnation; a membership change
invalidates a concurrent probe. Only a disk base is kept: an overlay image's device stops when its
last member leaves.

2. Its record becomes a kept-device record under `started-disks/`, naming the mark of the process that
added it.

3. The backend is **fenced**: every request answers an error, and no read caches the last disk.

4. The device's page cache is dropped and read with `cachestat`; a device with any page left is stopped.

5. It is kept under its shape (size, block size, queues, depth, largest transfer, discard, read-only).

6. A start of that shape takes the device kept last and binds the disk to the backend.

7. Where the driver resizes (`update_size`), a start that finds no exact shape takes the device kept
last whose shape differs only in size, resizes the fenced device on a thread of its own (reading the
size back), and binds the disk; a refused resize retires the device and the start starts its own.

| `update_size` | The driver advertises resize | It does not (6.8) |
|---|---|---|
| `auto` (default) | Resized | Exact shapes only |
| `on` | Resized | The remote process refuses to start |
| `off` | Exact shapes only | Exact shapes only |

`pool.ublk.disk.started_high_watermark` (1,024) bounds the started disk devices across shapes, those started ahead and
those kept after a disk together, oldest stopped first. `pool.ublk.disk.started_idle_secs` (600) stops a device kept
unused that long (both design goals). It never stops a device a shape keeps ahead of demand: of each served shape, the
`pool.ublk.disk.low_watermark` devices kept last stay, because the thread that keeps them ahead would start another for
each one stopped, under the lock a restore's `START_DEV` takes. **Keeping them is measured**: a device's start took 350 to
380 ms at the median at 1,000 at once, on the kernel's one `kernfs` lock (the block layer registers a directory for every
CPU of every hardware queue); a second burst of 1,000 started no disk device and restored 35 % faster at the median. A
started device costs the host about 1.5 MiB (M-297): 0.7 to 0.8 MiB of slab the kernel does not reclaim, 0.6 MiB of other
slab, 0.14 MiB of the remote process, and no thread. `ReleaseStock` stops every kept device, 16 at once. A stopping process
leaves its kept devices with their records; the next deletes each recorded device that still carries the record's mark
and whose server is gone.

### Devices started ahead

1. Where the driver resizes a started device (`pool.ublk.update_size`), the process keeps devices started ahead of demand
over a fenced backend. Nothing reads them, so they hold no page cache.

2. **Disks.** Where it also keeps disk devices (`pool.ublk.cachestat`), it keeps `pool.ublk.disk.low_watermark` (128)
devices started for the immutable disk bases from its start, in the base pool's resolved shape and data-copy mode,
with 4 KiB blocks. It keeps as many for each other read-only shape without discard once it, or the process before it,
served that shape (`started-disks/served-shapes.json`). A device whose block size or flags only a start knows, such as a
writable disk's, is never started ahead: a started device changes its size and nothing else.

3. **Memory.** Where restores page memory through a device, the process keeps `pool.ublk.memory.low_watermark` (128)
memory devices started from its start, in the memory device's shape. A restore's memory takes one before it starts a
device, resizes it to its image and binds its chain to it. A memory device is never kept after its guests: it stops
when its last member leaves, and the thread starts another.

4. A device is started at 1 GiB until a start of its shape names a size, then at the size its shape last had.

5. One thread for each kind starts one device at a time, and only while no start runs, because a start ahead takes the
`kernfs` lock a restore's `START_DEV` waits on. It records the device under the device's own mark before anything that
can wait, keeps it, and writes the served shapes when they change. With no shape short it looks again after 1 s; after
a failed start ahead it waits 10 s.

6. A taken device skips `START_DEV` and the elevator switch. A memory device taken so is presented in 2 to 8 ms at the
median, against 14 to 25 ms where 20 restores start theirs at once and 69 to 89 ms where 128 do (M-299); no measured
burst ends sooner for it, because the last guest waits for its pages, not for its device. Disk devices started from the
start cut a create's device wait from 1.0-1.8 ms to 0.1 ms at the mean (M-301).

7. An idle node that resizes holds 256 started devices, about 0.4 GiB of host memory.

8. A process that ends without a release leaves its kept devices started, with their records, and the next one sweeps
them: at most 6 passes, 5 s apart, since a killed VMM may still have a device open. A release, which ends the node for
good and removes the records that prove whose a device was, stops this process's devices 16 at once and then waits for
that sweep to end before it answers, so a process that was killed, started and told to release at once leaves none. What
the sweep could not delete is logged with its device IDs.

Where the driver resizes, no added device of the memory or disk-base shape is stocked from the start: a burst of more than
128 distinct checkpoints or images adds and starts each further device on its path, and is not measured at these counts
([Limits](#limits)).

### A memory device's read-ahead

1. A guest's fault in a mapping of a memory device reads around itself a window as large as the read-ahead the device had
when the guest's VMM opened it, unless the VMM reads a page at a time. A file already open keeps its read-ahead.

2. The remote process gives each memory device its read-ahead, `remote.memory_read_ahead_kib` (128 KiB; 0 means 128), as it
presents the device, before any VMM is told of it. It uses the block layer's `BLKRASET`, in 512-byte sectors, which waits
for nothing; a write of the device's `queue/read_ahead_kb` freezes its queue on kernels from 6.14, and the process never
makes it. The call needs `CAP_SYS_ADMIN`.

3. The process opens the device for this on one of its reserved block-device descriptors, and sets the read-ahead inside
that open, before any caller holds the open, on a thread that runs opens. A device that refuses is closed again.

4. A device the process started for this restore is new to the host, whose tuning may still set it, so the process sets it
again 25, 100, 400 and 1,600 ms after it presented the device. A device started ahead of demand was added long before,
and the process sets it once.

5. A refused set is logged, unless the device is closing or the process is stopping, and the device serves with the host's
read-ahead: the set is best effort and never fails a restore.

6. The process keeps the open until the device stops, and closes it as the device's last open, after the guests are gone
and before the delete, which waits for every open. Stopping the device first ends the task that sets it again.

7. The process sets no read-ahead on a disk base or an image device. The read-ahead is the device's, so it survives a
restart of the remote process.

Evidence (sandbox-lab): historical measurement M-299: 20 checkpoints of 50 guests a device had their last guest ready at
339-368 ms with 128 KiB, 368 ms with 16 KiB, 423 ms with 512 KiB and 403-455 ms with the host's 4 MiB; at 128 checkpoints,
802 ms against 987-993 ms.

## Queue counts

| Device | Queues | Why |
|---|---|---|
| A served disk base | `remote_block.lower_device.queues`, else `remote_block.device.queues` | Executions share it; each start reserves the whole shape without a sharing lookup |
| A memory device | `remote_memory.device_queues` (4) | Every restore of its checkpoint shares it, and prefault reads through it beside guests' faults. Measured against 8 (M-54): every difference inside the noise (a single restore 580 against 545 ms, p 0.63; 16 distinct checkpoints 398 against 426 ms) while the remote process peaked at 244 against 313 threads, so it stays 4. One queue with one thread took 760 ms and four queues with 8 threads 380 to 425 ms (M-99). Prefault runs 8 at once for each device and 32 for the node: the node bound cut the peak threads from 344-371 to 245-277 at a prefault median of 7.6-10.0 s against 6.0-6.4 s, which the owner accepted |
| A shared image's device | `remote_block.lower_device.queues`, else the disk's bound | Every execution over the image shares it |

## Device shape and parameters

| Setting | Default | Rule |
|---|---|---|
| `remote_block.device.queues` | 4 | Each queue serves all its tags at once and holds a full set of buffers, so the bound keeps a large guest from pinning a queue's buffers on every core |
| `remote_block.device.queue_depth` | 64 | Tags a queue |
| `remote_block.device.max_io_bytes` | 256 KiB | The largest transfer |
| A shared image's device (a lower), under user copy | Depth 256, at most 4,096 | Deep enough that warm reads do not queue behind cold misses many guests send at once |
| `remote_block.device.worker_stall_secs` | 120 (60 to 3,600) | How long a queue may hold a request before the device is judged stuck |

These values are design goals, not measured. The parameters a device publishes before it starts:
logical, physical, optimal and minimum I/O sizes all equal its block size; `max_sectors` is the largest
transfer over 512; no chunk boundary; discard and write-zeroes of at most the largest transfer, at the
block's granularity, one segment a request; a read-only device carries `UBLK_ATTR_READ_ONLY`, any other
`UBLK_ATTR_VOLATILE_CACHE` (a flush then costs one round trip to the queue). A device sets
`UBLK_F_USER_COPY` where offered (data moves by `pread`/`pwrite` on the character device, so a queue
holds no buffer per tag), `UBLK_F_BATCH_IO` for batch queues ([Batch queues](#batch-queues)), and
`UBLK_F_NO_AUTO_PART_SCAN` where offered.

## Recovery by a new remote process

**Recovery needs both `UBLK_F_USER_RECOVERY` and `UBLK_F_USER_RECOVERY_REISSUE`.** Without the first the
kernel fails a device's I/O the moment its server's ring closes; without the second it fails exactly the
requests that were at the server when it died, which are the guest's writes in flight, and the device
would come back having dropped them. A driver that offers both is the `worker_recovery` capability; a
node without it cannot restart the remote process under its guests.

A new remote process takes a started device back in this order:

1. Read the device's state and wait until it is `QUIESCED` or `DEAD`, at most 12 s in steps of 50 ms: a
driver may notice a dead server only by a periodic monitor, seconds after its death.

2. Require the same queue count, depth and largest transfer the device was created with: the kernel keeps
the descriptor area's layout of its creation, and a replacement that armed another shape would read
another queue's descriptors.

3. `START_USER_RECOVERY`, retried on `EBUSY` every 20 ms for at most 5 s, while the dead server's ring
still holds the character device.

4. Arm every tag of every queue.

5. `END_USER_RECOVERY` with its own PID; the kernel then reissues the held requests to it.

**A failed recovery leaves the device quiesced, never deleted**: deleting it would turn a failed attempt
into the loss of the guest's disk that recovery exists to prevent. A later attempt may still take it.

**Up and down.** A device comes up as: add, publish its parameters, arm every queue, then start. It goes
down as: stop **while every queue still serves** (the kernel completes the requests in flight before it
aborts the queues' fetches; a queue that had returned would leave them unanswered and the stop waiting),
then join the queues, which end on the abort, then delete. Every step of a teardown runs even when an
earlier one failed, because a half-removed device outlives the process and the next node to want its
identifier finds it taken.

## Limits

| Limit | Effect | Where it is tracked |
|---|---|---|
| A device a dead process had started (quiesced, its server's pid set) is never swept: a successor that recovers a started device does not take its mark's lock; a kept disk device is the exception | A leak until host reset | [decisions/open-questions.md](../decisions/open-questions.md#started-device-sweep) |
| A process that dies between removing an immutable device's record and writing its kept record leaves an unrecorded started device | A leak until host reset | The same |
| On a driver that does not resize (6.8), a started device fits only its exact shape, so no device is started ahead and the kinds' counts are kept added | Each start starts its device on its path | [decisions/open-questions.md](../decisions/open-questions.md#device-starts-in-a-burst) |
| Where the driver resizes, no added device of the memory or disk-base shape is stocked from the start | A burst of more than 128 distinct checkpoints or images adds and starts each further device on its path; not measured | The same |
| A served image device mapped as a pmem device keeps the host's read-ahead | Outside a burst's advice a guest's fault reads that window around itself into the device's page cache; not measured | [decisions/open-questions.md](../decisions/open-questions.md#image-device-read-ahead) |
