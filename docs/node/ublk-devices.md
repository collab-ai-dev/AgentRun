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
finds it unlocked. It holds the lock for life. The process makes the directory with mode 0755, and refuses one that everybody may write: who can lock or
remove a mark there decides which started devices are deleted. The file states the process's ID, and the path, the device and the inode
number of the node's system directory, where the records are by which a next process serves its devices again. A process whose host qualifies ublk refuses to start
where it cannot mint one.

2. Every device it adds carries the mark: a random non-zero u64 written into the device's `ublksrv_flags` at `UBLK_CMD_ADD_DEV`, which the kernel
keeps and reports in `GET_DEV_INFO`. The driver drops a flag that it does not know and reports no error, so the add
compares the flags it asked for with those the driver answers: a device that lacks one (a recovery flag above all) is
deleted and refused. A start reads the parameters back in the same way: size, block size and the read-only attribute.

3. One thread, `device-sweep`, sweeps what gone processes left. It begins after the process took every device that its
records name in hand or gave it up ([Recovery by a new remote process](#recovery-by-a-new-remote-process)), and does three
things one after the other:
   - **Started devices, by their records** ([Records of started devices](#records-of-started-devices)). A device is stopped
and deleted only where `GET_DEV_INFO` shows the recorded mark, sysfs shows the recorded disk sequence number, and the
mark's lock can be taken. Each stop has a thread of its own, and the sweep waits 10 s for it: a delete waits for whatever
has the device open.
   - **Started devices of a node that is gone for good, by their marks.** A cell that is torn down and a node that is retired
take their records with them. So where a mark's file names a system directory that was removed, and the mark's lock can be
taken, the sweep of any other node's process stops and deletes every device of the mark. A directory was removed where its filesystem is there and the
path is free or leads to another inode. A filesystem that is not mounted, and any error, prove nothing: the device stays. This part
runs again each hour while the process serves, and counts what it finds in `agentrun_remote_gone_nodes_devices_total`.
   - **Unstarted devices, by their marks.** It lists `/sys/class/ublk-char/ublkc<N>`, reads each device's information, and
treats a device as unstarted when its state is `UBLK_S_DEV_DEAD` and its `ublksrv_pid` is 0 or less. It deletes one only
where its mark's file exists **and** its lock can be taken, which proves the holder gone, and deletes under that lock.

   It removes a mark's file once no device of the host carries the mark. A device whose mark has no file is never touched, and
neither is a started device that no record names while its node's directory stands.

4. Each deletion waits while a start runs and for 100 ms after the last, as a refill does: the driver takes deletions one at a
time host-wide. A pass waits 5 s for that in all; where the starts never pause, each device left then waits 100 ms at most and is
deleted beside them, since dead devices count against the host's limit (design goals, not measured). The refill deletes a surplus
by the same rule.

5. Nothing waits for a lock. While a predecessor's mark is still held (a release of a block device's
last open can wait for reads only a successor answers), the sweep runs again up to 8 times, 15 s
apart.

## Records of started devices

A started ublk device that no process serves holds up every `sync` of the host, so **from before `START_DEV` until after
`DEL_DEV` at least one record names it**. The records are in the node's run directory, which is in memory: a full disk stops
no recovery, and no record outlives the host's devices.

| Record | Names | A new process |
|---|---|---|
| `<run_dir>/shared/<kind>/<name>/device.json`, beside a `spec.json` that says what the device serves | A device that serves members | Takes it back and serves the same bytes |
| `<run_dir>/started-disks/<id>` | A started device in any other state: `starting`, `waiting` (kept started), `recovering`, `stopping` | Stops and deletes it |

1. A device goes from one record to the other with the new one written first. A process that dies between the two leaves
both, and the device is then only stopped.

2. **A device is known by more than its ID**, which the kernel gives to the next device it adds. Each record holds the mark
that the device was added under and its disk's sequence number (`/sys/block/ublkb<N>/diskseq`), which the kernel gives no
two disks of one boot. A device whose mark or sequence number differs is another's, and the record goes without a command.

3. **An ID has one owner in the process**, from before the first command that can change its device until the device is
deleted and its record is gone. A start that is given an ID whose last owner still removes its record waits for it, 5 s at most.

4. No device is started, taken back or stopped where its record cannot be written. A stop is tried again each second.

## The host's room

A `device-room` thread counts the host's devices every second while a device of this process starts for a
guest or the room is low; the stock counts them once at start and as its refills add. The room is **low** when the host holds its limit less 64 devices or
more. Each beat carries it. While it is low, the node offers no served root and no memory device to
placement, and a start that would open a backing of the remote process is refused at once as retryable
(`node_fault`), to be placed on another node. One whose memory and disks the node holds, or may lay
out, runs. A device that nobody waits for is started ahead only where a refill might add one.

## The driver's capabilities

Decided once at start from the driver's feature word. A process whose configuration serves a device
requires `ublk` and refuses a host without it; one that serves none does not probe it. Where `remote_memory.userfaultfd` is not
`off`, a process starts on a host without the driver too, and presents no device: a [pager](memory/layers.md#when-a-pager-serves)
serves its guests' memory and its disks are laid out. Only what says that there is no driver counts as that: no control file, a
file with no driver behind it or one that takes no command, and a driver without user copy. After any other failure to
reach the driver the start is refused, since devices that an earlier process served may wait for this one.

| Capability | Setting (default) | Without it |
|---|---|---|
| Worker recovery | `remote_block.device.worker_recovery` (`auto`) | A device whose server dies fails its I/O; the remote process cannot restart under its guests |
| User copy | No setting: every device needs it | The process serves no device |
| Batch I/O (Linux 7.0) | No setting: not built, and never used | One command per tag on the queue's ring thread |
| Update size | `pool.ublk.update_size` (`auto`) | A kept disk device serves only a disk of its own size, and no device is started ahead of demand: the kinds' counts are kept added |
| `cachestat` | `pool.ublk.cachestat` (`auto`) | No disk device is started ahead of demand; every disk start starts its own, and the disks' count is kept added |

`auto` uses the capability where present; `on` refuses a host without it; `off` never uses it.

## Control commands

Every device's add, parameters, start, recovery, stop and delete ride the process's **one control ring**,
driven by one `ublk-control` thread; a caller hands its command over and waits. The 6.8 driver answers
`EAGAIN` to a control command handed over without leave to block, so `io_uring` runs each command on a
worker of the control thread's io-wq, at most `remote.device_control_workers` (four per CPU). A device
holds no ring and no descriptor of its own to be commanded through. The control thread keeps the
credentials of its creator; no ring thread issues a control command.

A caller sees no trouble of the ring that passes. A command the ring has no room for waits in the thread, in order;
an `io_uring_enter` that the kernel refuses for now (`EAGAIN`, `EBUSY`, `EINTR`) is asked again after the completions
that are ready were taken, or after 1 ms where none was. Any other error is a **broken ring**: each command in it is
answered `EPROTO`, since whether it ran is not known, and one new ring carries the commands that follow. Where that one
breaks too, or none opens, the process can start, stop and take back no device any more. Its devices serve on; its beats
then say that it presents no device, so no start comes to it, and it feeds its watchdog no longer, so the service manager
restarts it and the next process takes the devices back.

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
layer gives an elevator; only a node set to one queue has any), ask for no elevator on a thread of
its own, as the write waits for the queue's requests in flight (`agentrun_remote_ublk_elevator_switches_total`). Measured: the switch costs 65 ms at the median of a cold burst of 64 restores (about a tenth of a
restore) and pays for itself, since under `mq-deadline` a one-queue disk served about a third fewer 4 KiB reads at QD8;
a partition scan, which the add skips, cost 17.8 ms on average.

The start logs each step's time (parameters, open, arm, start, node), its queue count and how often it asked again.

## A queue's end

A queue ends when the driver aborts its fetches as the device stops, when its supervisor ends it, or
when its ring fails. What it leaves, the map of its descriptors and its hold on the character device, goes on the process's
one closing thread, and the thread that starts a device maps the descriptors of its queues: a map and an unmap wait for the
locks of the process's address space, and a ring thread that waited there would hold every queue it serves. A queue that the
driver armed only in part fails its device's start; it keeps its place on its ring thread until the stop of the device aborts
the fetches that the driver has. A read that panics on the device
pool is answered `EIO` and raises the device's failure; under user copy the queue goes on.

**An error of the ring.** A ring thread serves queues of many devices, so one error reaches many guests. An error of
`io_uring_enter` that goes away (`EAGAIN`, `EBUSY`, `ENOMEM`: the kernel had no memory for a request or no room for a
completion, and took nothing) is waited out: the thread takes the completions that are there and enters again after 1, 2, 4
and at most 50 ms. Any other error breaks the ring, and so does one that lasts 5 s. `EBADR`, a lost completion, is among them:
it may have been a guest's request that nobody would ever answer, and a device with such a request cannot be stopped while the
ring stands. The thread then takes no queue any more and raises the failure of each of its devices with the reason. A panic of
the thread ends it in the same way. The next device's
start puts another thread in its place; no queue moves to it, because the driver binds a queue to the thread that armed it.

**A broken ring's requests are answered until the device was stopped.** The stop of a device waits for each request that the
driver handed out. Up to Linux 6.14 the driver takes a ring's requests back as the ring closes; from 6.15 on it does so as the
last descriptor of the character device closes, and the process keeps one until the stop is done, so neither would ever end.
Each ring thread therefore has a **spare ring**, made with the thread, since what broke the first may be a want of memory. Once
its ring broke the thread commits `EIO` to every tag of its queues over the spare one, again after 1 ms and at most 16 ms. The
driver refuses that for a tag that has no request (`EBUSY`), so a request whose completion was lost has its answer too. A queue
ends as its device's stop is done and somebody waits for the queue, and the thread with its last one. Both rings stay open until
then: as a ring closes, an older driver takes its requests back on a thread of the kernel, which must not meet an answer to the
same request. Where the spare ring breaks too, both close at once.

## Batch queues

**Not built**: every queue takes one command per tag. The design, for a driver with batch commands (Linux 7.0): the ring
thread holds the queue's one multishot fetch;
each completion carries up to 128 tags in a provided buffer; a pass serves its tags and commits every
answer in one commit; a read that ends on the pool commits on the thread it ends on, through that
thread's own ring; a stopping device answers its last requests, then ends the fetch with
`IO_RES_ABORT`. It would be off by default. Evidence (sandbox-lab): at 1,000 restores with 64 ring threads, the batch commands were faster in
one burst of four and slower in two at the mean (M-300). They save a pooled read's wait for its ring thread, 245 to 264 µs,
and move the copy and the commit onto the pool, whose reads then wait 199 to 232 µs for a thread against 148 to 167 µs.

## A device's stop

Every stop runs on a thread of its own and takes a **turn**, whoever asked (a retired image, a memory
device, an expired kept device, a teardown). A stop takes a disk out of sysfs under the lock a
`START_DEV` registers under, and waits for RCU grace periods:

1. At most 16 devices stop at once.

2. While a device starts, one device stops at a time.

3. A stop waits at most 5 s for its turn, then goes ahead: a device whose requests nothing answers
would hold its turn without end. Each such stop is logged and counted
(`agentrun_remote_ublk_late_stops_total`).

A close of a memory backing is the one case a caller waits for: it answers once its device is gone,
within its grace.

**Every open goes before a close.** `DEL_DEV` waits for every open of the block device, so a close asked while one is held
waits out its grace and leaves the device behind it. A run's VMM is gone before its backings close, and the control process
closes its own descriptor of a root device before it asks. Each teardown logs its steps' times (the turn, `STOP_DEV`, the
queues' joins, `DEL_DEV`) at debug.

**The record by which a device is taken back goes before the device.** On every way a device stops (a close, a failure, an
aborted or panicking backing task, a failed step after the start) the thread that stops it writes the record that the device is
being stopped, removes the record by which a new process would take it back, and only then sends `STOP_DEV` and `DEL_DEV`. The
first record goes after the device is gone. A crash anywhere on the way leaves a device that the next process stops, and never
one that it takes for another tenant's ([Records of started devices](#records-of-started-devices)). Every start (with its elevator switch), recovery and stop runs
on a dedicated thread, never on the serving runtime's blocking threads: their kernel waits are answered by reads that run there,
and a pool filled by these calls would deadlock. A device held across awaits between its start and its owner is stopped on its
own thread if dropped.

## Failure of a shared device

A memory device, a served disk base and a shared image device each serve many executions. A shared device
whose queue fails, or whose server ends, **tells its members before it stops**: its state moves to `ended`
before its record's last write and before the stop, so a member's VMM, which keeps an open of the device
until it hears, is ended by its keeper (`end_reason: backing_lost`), and **no new start joins a stopping device**. A later end is never
turned back into `presented`. The delete of the device waits for every open, so telling first is what lets
the delete finish. **The device's failure is told as it happens**, whatever raised it: a command that failed, a broken ring, a
panic in a read on the ring thread, in the device I/O pool or in a task that holds no thread, or a queue that the driver ended
though nobody stopped the device. The first reason is kept, and the control process logs it with the end of each run. The
remote process ends the device at once; the keepers of the control process look every second. A single failed read of a memory device fails that request with an I/O error and the
device serves on; a failed read of a served disk answers the guest an I/O error.

## A paused guest's device

**A paused guest holds no device.** Its hold keeps the record of the device beneath its deltas (the
chain, with no device number and no lease), so once its VMM is gone the device retires as any other. A
resume takes the chain from the record and a backing, which joins a device of that chain, takes a kept
one or starts one. A device binding is never copied: a device kept started for the next image keeps its
number, so a copy past its lease would open another tenant's disk.

## Disk devices kept started

**For the same bytes.** The device of a disk base, or of an image that several disks share, stays started when its last member
leaves: at most `pool.ublk.disk.started_high_watermark` of each of the two kinds, for `pool.ublk.disk.started_idle_secs`
(0 keeps none), the one unused longest going first. The next open of the same key joins it: no device command, its first
reads made, its pages in the host's cache. Nothing of another chain can show, so nothing has to be proved about its page
cache or its openers.

- It reads under the copies its founder was granted. While it has a member, that member's run claims every copy of the
objects it names; with none, a copy may be deleted. So an open joins an unused device only where it names the same copies,
and founds one of its own where it does not.
- It gives way: to a founding that finds its kind full (`remote_block.lower_device.max_devices`), when the host holds nearly
as many devices as its driver allows, to `ReleaseStock`, and to the end of the process, which stops it first. A process that
was killed leaves it, and the next one stops it with everything else that no backing names.
- `agentrun_remote_idle_devices` counts them, `agentrun_remote_idle_devices_joined_total` the opens that joined one.

**For another chain: not built**, because nothing yet proves that no VMM still has the device open (step 1). What is
built besides is the devices [started ahead of demand](#devices-started-ahead). The design:

An immutable disk device can stay started for another source after all memberships and descriptor
leases end. A start handed one skips `START_DEV` and the elevator switch; the release before it skips
`STOP_DEV` and `DEL_DEV`.

1. The pool proves no execution or captured chain retains the device incarnation; a membership change
invalidates a concurrent probe. Only a disk base is kept: an overlay image's device stops when its
last member leaves.

2. Its record becomes one under `<run_dir>/started-disks/` ([Records of started devices](#records-of-started-devices)), and
the record by which a new process would take it back goes.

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

5. One thread for each kind starts devices, one at a time over both kinds, and only while no guest's start runs or ended
less than 100 ms ago, because a start ahead takes the `kernfs` lock a restore's `START_DEV` waits on. A start ahead is
no guest's: the next one follows it at once, and no stop, deletion or refill makes way for it. One that took 100 ms or
more says that the kernel's locks are taken, and the next rests for as long. Starts that never pause hold a thread up for 5 s:
then it starts one device beside them and waits anew (`agentrun_remote_device_ahead_beside_starts_total`), so a node that never
rests still keeps devices ahead. The thread records the device under the device's own mark before anything that
can wait, keeps it, and writes the served shapes when they change. With no shape short it looks again after 1 s; after
a failed start ahead it waits 100 ms, twice as long after each failure that follows, and at most 10 s.

6. A take passes over no failure: a kept device whose queue failed while it waited is stopped, and its start adds its
own (`agentrun_remote_device_ahead_failed_total`), as one whose resize fails is.

7. A taken device skips `START_DEV` and the elevator switch. A memory device taken so is presented in 2 to 8 ms at the
median, against 14 to 25 ms where 20 restores start theirs at once and 69 to 89 ms where 128 do (M-299); no measured
burst ends sooner for it, because the last guest waits for its pages, not for its device. Disk devices started from the
start cut a create's device wait from 1.0-1.8 ms to 0.1 ms at the mean (M-301).

8. An idle node that resizes holds 256 started devices, about 0.4 GiB of host memory.

9. A process that ends without a release leaves its kept devices started, with their records, and the next one's
`device-sweep` thread stops them. A release, which ends the node for
good and removes the records that prove whose a device was, stops this process's devices 16 at once and then waits for
that sweep to end before it answers, so a process that was killed, started and told to release at once leaves none. What
the sweep could not delete is logged with its device IDs.

Where the driver resizes, no added device of the memory or disk-base shape is stocked from the start: a burst of more than
128 distinct checkpoints or images adds and starts each further device on its path, and is not measured at these counts
([Limits](#limits)).

### The read-ahead of memory and image devices

1. A guest's fault in a mapping of a memory device, or of an image it maps as a pmem device, reads around itself a window as large as the read-ahead the device had
when the guest's VMM opened it, unless the VMM reads a page at a time. A file already open keeps its read-ahead.

2. The remote process gives each memory device its read-ahead, `remote.memory_read_ahead_kib` (128 KiB; 0 means 128), and each
device that serves an image, a recording one too, `remote.image_read_ahead_kib` (4,096 KiB; 0 means 4,096), as it
presents the device, before any VMM is told of it. It uses the block layer's `BLKRASET`, in 512-byte sectors, which waits
for nothing; a write of the device's `queue/read_ahead_kb` freezes its queue on kernels from 6.14, and the process never
makes it. The call needs `CAP_SYS_ADMIN`.

3. The process opens the device for this on one of its reserved block-device descriptors, and sets the read-ahead inside
that open, before any caller holds the open, on a thread that runs opens. A device that refuses is kept open all the same:
a block device whose last open closes loses its page cache, and with it what was read ahead of the VMM's own open.

4. A device the process started for this restore is new to the host, whose tuning may still set it, so the process sets it
again 25, 100, 400 and 1,600 ms after it presented the device. A device started ahead of demand was added long before,
and the process sets it once.

5. A refused set is logged, unless the device is closing or the process is stopping, and the device serves with the host's
read-ahead: the set is best effort and never fails a restore.

6. The process keeps the open until the device stops, and closes it as the device's last open, after the guests are gone
and before the delete, which waits for every open. Stopping the device first ends the task that sets it again.

7. The process sets no read-ahead on a disk base: a guest reads a disk through its VMM's own queue, which this read-ahead does
not concern. The read-ahead is the device's, so it survives a restart of the remote process, and the process that takes a device
back sets it once more.

8. With an image device's read-ahead a guest's fault arrives as requests of the device's largest transfer. A ring serves the small
reads of one queue before its large ones, so a fault does not wait behind a prefault of the same device; across queues the order
of arrival stands, so an image's fault waits for no other device's small reads.

Evidence (sandbox-lab): historical measurement M-299: 20 checkpoints of 50 guests a device had their last guest ready at
339-368 ms with 128 KiB, 368 ms with 16 KiB, 423 ms with 512 KiB and 403-455 ms with the host's 4 MiB; at 128 checkpoints,
802 ms against 987-993 ms. For images, bursts of 20 creates of one application template: with 128 KiB the guests were usable 1.2 to
1.6 s later than with 4 MiB, 1 MiB was as fast to agent ready and 0.5 s later to usable, and 16 MiB was slower. Without a value of its own an
image device has the host's: 128 KiB by the kernel's default, 4 MiB under a common tuning profile, so the same template started
at two speeds on two hosts.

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
holds no buffer per tag) and
`UBLK_F_NO_AUTO_PART_SCAN` where offered.

## Recovery by a new remote process

**Recovery needs both `UBLK_F_USER_RECOVERY` and `UBLK_F_USER_RECOVERY_REISSUE`.** Without the first the
kernel fails a device's I/O the moment its server's ring closes; without the second it fails exactly the
requests that were at the server when it died, which are the guest's writes in flight, and the device
would come back having dropped them. A driver that offers both is the `worker_recovery` capability; a
node without it cannot restart the remote process under its guests.

**A new process takes the devices in hand first, then the backings.** Before it reads any backing's record it lists
`<run_dir>/shared`, looks at every device that a record there names, and enters it in the table of the node's shared devices
under its recorded name. Each backing then joins its devices by the names in its `devices.json` and waits for none of them. A
backing opened later joins a device that was taken back as it joins any other: the process makes a part's map again as it opens
the chain, and reads the copies that the founder read under from the device's specification. The
devices are taken back beside each other on at most 64 threads; a device that is not taken back within 60 s, with the open of
its chain, ends its members, and its keeper ends each VM. **A chain that cannot be read for a reason that may pass ends nobody**
(an origin that is down, a credential that is not there yet: a map, an index or a layer's head that the node does not hold has
to come from there): the device stays as it is, before any command, and is tried again after 1 s, doubling to 30 s, for at most
600 s. Its guests stall meanwhile, and the keeper ends one whose requests wait longer than its own bound. An answer that no wait
changes (no such object, a chain that does not decode, another size) ends the device at once. A device that no backing named goes once every backing was read; where
a backing's records cannot be read it stays, because that backing may use it.

No step here opens the block device: an open of a device whose server died waits for the next server.

A device is taken back in this order:

1. Read the device's state and wait until it is `QUIESCED`, in steps of 50 ms, for the device's own request timeout
(`queue/io_timeout`, 30 s by default) and 10 s more. The driver learns of a dead server at once where it holds a fetch of the
device; where every tag of a queue was being served it holds none, and learns of it from the block layer's timeout of the
oldest request. A device that is `DEAD` was stopped or never started, and the driver recovers it on no ask: it is refused at
once, before any command, and deleted.

2. Require the same queue count, depth and largest transfer the device was created with: the kernel keeps
the descriptor area's layout of its creation, and a replacement that armed another shape would read
another queue's descriptors.

3. Record the device as `recovering`. A device that a process began to take back and did not finish is never taken back again,
only stopped: a second `START_USER_RECOVERY` of one device can take the host's kernel down (seen on 6.8).

4. `START_USER_RECOVERY`, retried on `EBUSY` every 20 ms for at most 5 s, while the dead server's ring
still holds the character device.

5. Arm every tag of every queue.

6. `END_USER_RECOVERY` with its own PID; the kernel then reissues the held requests to it.

7. Remove the record that says `recovering`.

**A killed process lets its devices go before it ends.** The kernel releases the files of a process that ends from the highest
number down, and the last close of a block device waits for the reads in flight on it. The process opens the block devices that
it serves itself (a prefault reads through them) on reserved descriptors, below every ring and every character device. So the
devices are free first, the next process takes them over and answers the reads, and then the killed one ends. **It reads its own
devices through the page cache only.** A thread that waits there can be killed. One that waits in direct I/O cannot: it keeps
every file of its process open, the ring among them, and the kernel gives up no request of a device whose ring is open. Neither
that process nor its device ends before the host does, and `STOP_DEV` waits with them (seen on 6.8, M-394).

**A device whose recovery failed is stopped and deleted, after its members were told.** No second attempt could serve it, and a
started device with no server holds up every `sync` of the host. Its guests end with `backing_lost`.

**Up and down.** A device comes up as: add, publish its parameters, arm every queue, then start. It goes
down as: stop **while every queue still serves** (the kernel completes the requests in flight before it
aborts the queues' fetches; a queue that had returned would leave them unanswered and the stop waiting),
then join the queues, which end on the abort, then delete. Every step of a teardown runs even when an
earlier one failed, because a half-removed device outlives the process and the next node to want its
identifier finds it taken.

## Limits

| Limit | Effect | Where it is tracked |
|---|---|---|
| A started device that no record of its node names stays while the node's system directory does: the run directory was lost, or its record cannot be read | A leak until that directory goes or the host resets, which holds up the host's `sync` | A sweep by the mark alone would stop a device that a node with an unreadable record still serves |
| A process that dies between `START_USER_RECOVERY` and the end of the recovery costs the device's guests | They end with `backing_lost` | A second recovery is not safe on the kernels measured |
| On a driver that does not resize (6.8), a started device fits only its exact shape, so no device is started ahead and the kinds' counts are kept added | Each start starts its device on its path | [decisions/open-questions.md](../decisions/open-questions.md#device-starts-in-a-burst) |
| Where the driver resizes, no added device of the memory or disk-base shape is stocked from the start | A burst of more than 128 distinct checkpoints or images adds and starts each further device on its path; not measured | The same |
