# The remote process

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The remote process: its unit and start order, its threads and runtimes, the remote channel, backings and their records, the keepers, fills and hydration, hot data, publication steps, the durable origin client, document fetches, the request scheduler, health, restart and the whole-process memory bound |
| Owner area | node |
| Depends on | [node/README.md](README.md), [contracts/node-channels.md](../contracts/node-channels.md#the-remote-channel), [node/ublk-devices.md](ublk-devices.md), [artifacts/remote-reads.md](../artifacts/remote-reads.md), [artifacts/publication.md](../artifacts/publication.md) |

## Responsibility

The remote process serves every guest's remote memory and remote root on its node, fills objects
into the hydration store, carries out publication steps, moves every byte to and from the durable
origin, serves ranges to peers, and draws every origin and peer read from one scheduler. It makes no
lifecycle decision, admits nothing, carries no sandbox traffic, and keeps no durable node state beyond
its backings' records. The control process judges its backings.

## Unit

| Setting | Value | Reason |
|---|---|---|
| `Type=notify` | `READY=1` once the channel socket is bound | The channel answers from then on, first as `recovering` |
| `Restart=always`, `RestartSec=100ms`, `StartLimitIntervalSec=0` |  | Every remote-backed guest stalls while it is down |
| `TimeoutStopSec` | 6 s | A stop's three bounded steps take at most 5 s |
| Descriptor store | 1, preserved | The socket outlives the process; a dial waits in the backlog |
| `WatchdogSec` | 20 s | Fed only while it makes progress |
| Memory | `MemoryMin=4G`, **no `MemoryMax`, no `MemoryHigh`** | Its death stalls every guest, and a high mark would throttle the threads that serve reads |
| `OOMScoreAdjust` | -500; `LimitCORE=0` | Sandboxes die before it; a core would hold ublk rings open |
| `TasksMax` | `infinity` | It checks its own thread bound at start |

## Start order

A process whose host qualifies ublk makes itself non-dumpable before all else: `LimitCORE=0` does not bind a core handler
that the kernel pipes to, and for as long as a core is written the process holds its rings, so every guest it serves waits.

1. Take the descriptors systemd kept.

2. Compute the most threads the configuration lets it run; refuse to start where `kernel.pid_max`,
`kernel.threads-max` or `pids.max` of its cgroup or an ancestor is lower.

3. Claim the hydration directories, `published/`, the peer imports and the records of backings and stocked
devices for this boot of the host ([node/disks/roots.md](disks/roots.md#data-directories)), before the ruleset
confines the process to them. The control process claims the first three too: the second finds them claimed. Then take the
`userfaultfd` of each guest that an earlier process paged ([memory/layers.md](memory/layers.md#takeover)), give up
`CAP_SYS_PTRACE`, and enter the process's own ruleset ([security/isolation.md](../security/isolation.md#the-rulesets-of-the-node-processes)).

4. Lock `<run_dir>/remote.lock` with a POSIX record lock; another holder refuses the start (two
processes would serve one address space twice). The kernel drops a record lock as it closes a dead
process's descriptor table, before any file's release runs.

5. Raise the descriptor limits to what it needs: the lowest 16,384 for block devices, 128 per sandbox
`max_sandboxes` admits, and 4,096 besides; refuse where the kernel refuses. Size its descriptor table for them while it
still has one thread: a table that grows later stands every thread still for a grace period of the kernel's read-copy-update,
and a ring thread that waits for its table to grow holds every queue it serves. Mark itself an I/O flusher
(`PR_SET_IO_FLUSHER`).

6. Build three Tokio runtimes: serving (`remote.serving_threads`, 16), background
(`remote.background_threads`, 2, 10 nice values lower) and the device reads' (`remote.device_read_threads`, 64, threads
named `remote-reads`), whose workers run the memory devices' reads that must fetch and which no fill, fetch or publication
shares.

7. Reserve the lowest free descriptors for block devices (16,384), each naming `/dev/null` until a
device is put on it with `dup3`, so every descriptor it opens later is above them.

8. Refuse to start where a live backing record of another channel major exists. Mint its device mark
([node/ublk-devices.md](ublk-devices.md#device-marks)).

9. Bind `<run_dir>/remote.sock` (mode 0600) or take the kept socket; send `READY=1`.

10. Bind the peer endpoint ([contracts/peer-transport.md](../contracts/peer-transport.md)) and record
it.

11. Open the device stock, take every shared device an earlier process left in hand, then reopen its
backings ([Health and restart](#health-and-restart)).

12. Serve.

**What no guest's device needs keeps the process from no start.** A process that exits because a port is taken starts again
and fails again, and every guest of the host waits. So only the steps above it that a device needs refuse a start; the rest is
named in the log and tried again by itself:

| Part | Where it does not open |
| --- | --- |
| Peer endpoint | Bound again after 1 s, doubling to 60 s; `agentrun_remote_peer_endpoint_up` is 0 and no record names the endpoint. The node still reads from its peers |
| Range identity | One that is missing is minted. One that cannot be read stays as it is, and the process reads from no peer and serves none until it starts again |
| Durable origin | A credential file that is missing or is no secret file is looked at again; a directory is made by the next write; trusted roots that cannot be read refuse an `https` origin at its handshake. Only a configuration that no wait repairs refuses the start |
| Publication store, step journal | Each step makes their directories again; one that cannot is refused, retryable |
| Client of the cell | Each call reads the token and the TLS identity again until they can be read |

On a stop: end its fetches (at most 2 s); stop the device stock's refills (at most 1 s); close every
block device it holds while it still serves its devices; exit without tearing down any device. It
refuses jobs on a block device still queued after 2 s. The next process takes the devices back.

## Threads

**No blocking call runs on an async serving worker**, and no host network monitor runs in this
process. A blocking rtnetlink dump on a serving worker is the suspected cause of a heartbeat stall seen
under a churn of restores (inferred, not reproduced: a later churn showed no stall).

| Work | Runs on | Bound |
|---|---|---|
| A ublk queue's ring loop: take requests, copy each read's answer under user copy, commit answers | A ring thread, beside other queues' loops | `remote.device_ring_threads` (64; 0 means 64). Measured (M-298): at 1,000 restores of 128 checkpoints whose parts the node held, the last guest was ready at 502-513 ms with 64 against 564-638 ms with 16, for 48 more threads and no measured resident memory |
| A queue's reads and their decode (polled once inline on the ring thread within a small budget) that wait on no fetch, and those that must block on no fetch: a decoded image's file on a cold page cache | The device I/O pool | `remote.device_io_threads` (64) |
| A memory device's read the node does not hold every byte of (one it holds is answered on its ring thread): handed off, it fetches every run it lacks, together, holding no room, no buffer and no thread; once its bytes are here it takes room among 192 MiB of such reads' buffers, makes its buffer and decodes, so reads that wait for a source that answers nothing take no room from another guest's. A read whose bytes were here three times and did not serve it (a frame failed its check) fetches with its buffer, in a room of its own of 64 MiB, so no holder of the first room ever waits for a fetch. The whole read ends by the guest read deadline from its hand-off (`remote_read.guest_read_deadline_secs`, 30), answered an I/O error past it; the ring thread copies the answer out and commits it | A task of the device reads' runtime; only a fetch it joins is the serving runtime's | `remote.device_read_threads` (64), which no fill, fetch or publication shares: a guest's fault waits for this read, and on the serving runtime it waited behind work no guest waits for. Measured: at 1,000 restores of 128 checkpoints a read handed off took 6.6 ms on the serving runtime against 0.37 ms answered inline |
| A served disk base's or an image device's read whose chain lacks bytes the node does not hold (the frames or ranges no decoded block keeps and no local class holds), as its ring thread tells without opening a file or making a read that may wait (bytes it cannot tell so count as lacking): handed off as a memory device's is, it warms what its chain lacks through the broker (a warm of bytes held fetches nothing), then takes room among the same 192 MiB by the same deadline, makes its buffer and decodes on the worker from what is held and from the runs its warms waited for, in the sparse cache yet or not; a read whose warmed bytes went before it read them warms again, at most twice. A read whose warm fails fails with the warm's reason, and the warms and the wait for a permit keep to the read's one deadline from its hand-off (`agentrun_remote_device_reads_past_deadline_total` counts those past it), so the guest's error comes by the deadline and a fetch never holds a permit. Only a read that its warms did not serve (a frame that failed its check, bytes out of the page cache, also where a run beside them is not written yet) or one of a layer with no object to warm reads on a blocking thread of the serving runtime under a permit of the reads the kernel would make wait (below), waiting for it as a task until its deadline, its buffer in the same room of 64 MiB; that thread makes the read's own looks into the sparse cache and takes no second permit, and the read may fetch a frame again: never on a device I/O pool thread, which no read that may wait on a fetch holds | A task of the device reads' runtime, as a memory device's read; its last resort a blocking thread of the serving runtime | The same runtime and the same room: a read that waits on a fetch holds no thread, and the queues' depth bounds the tasks (each holds its tag). `agentrun_remote_device_reads_waiting{kind}` counts them |
| Starting devices ahead of demand, and stopping what gone processes left ([ublk-devices.md](ublk-devices.md#device-marks)) | One thread for each kind kept (memory, disk), one device at a time and only while no start runs, and one sweeping thread that ends when its sweep does | 3 |
| Taking the devices of a gone process back at the start ([ublk-devices.md](ublk-devices.md#recovery-by-a-new-remote-process)) | Threads of their own that end with the last recovery | 64 |
| Opens, closes and takeovers of backings: their records directories and records, their devices, the block devices' descriptors | The block-file pool (threads `remote-block-file-<n>`), made as jobs need them, kept between jobs and ended after 10 s idle. An open, a close or a takeover takes one of 32 places before it is handed a thread and gives it back on that thread as its work ends, not when its answer's task next runs. A founding of a shared device gives its place back for one of 128 founding places where one is free, and keeps it where none is ([Backings and their records](#backings-and-their-records)) | 32 places and 128 founding places: 160 |
| Device control commands (add, parameters, start, recovery, stop, delete) | One control ring, driven by one thread; the kernel runs its commands on workers of its own | `remote.device_control_workers`: 0 leaves the kernel's bound, the fewer of the ring's depth (4,096) and four for each CPU; set once, before the first command |
| Closing a queue's ring and unmapping it | One closing thread | 1 |
| Flights, fetches, read-ahead, HTTP and peer transport | The serving runtime | Its workers |
| Reads the kernel would make wait (sparse cache, complete objects, a local base) | The serving runtime's blocking threads | `remote.waiting_read_threads` permits |
| A warm's look into a sparse cache entry the process does not hold open: one look for an object, which every warm of it waits for ([artifacts/remote-reads.md](../artifacts/remote-reads.md#local-reads)) | The serving runtime's blocking threads | 4 permits of their own: a look queues behind no write, and no guest's read behind a look |
| Measuring the filesystems of the device bases and the hydration store | One thread, every `capacity.disk.usage_refresh_secs` (5 s) | 1 |
| Cache writes after a fetch | The serving runtime's blocking threads | 32 permits for guests' runs, 16 for background runs: a guest's read never queues behind a write |
| Whole-file fetches for the control process | The serving runtime, 4 objects at once per fetch | 32 permits |
| Record jobs (backings' and devices' records) | The serving runtime's blocking threads | 32 permits |
| A memory device's page-cache prefault reads | Threads of their own that share the descriptor table and end when idle | 32 for the node, plus 8 |
| A peer's range, root or document serve | The serving runtime's blocking threads | `remote_block.range_provider.limits.max_requests` (32) |
| Publication steps other than a handoff's | The background runtime, each compressing on its own thread | 16 blocking threads; a step past them queues |
| A handoff's steps | The serving runtime's blocking threads, with the handoff frame pool (`snapshot.encode_threads`) | 4 permits of their own, at most 2 of them for rounds, whose guests run: a stop does not wait for the rounds of others |

Past its permits, a read or a write queues as a task and holds no thread. No library starts a runtime
of its own. No thread count of the process derives from the host's cores (the control ring's kernel workers above are
the kernel's own bound). **The serving runtime's blocking threads** default to the sum of the permit classes they
serve, `waiting_read_threads` + 32 guests' cache writes + 16 background cache writes + 4 background cache looks + 32
whole-file fetches + the peer serves + 32 record jobs + 4 handoff steps, plus 8, and a lower setting is refused: a permit never waits for a thread.
Peer imports run 2 at once, peer fetches 2. The process's thread bound is the sum of its terms: the serving runtime's
workers and blocking threads, the background runtime (its workers and 16 blocking threads), two threads per ring thread, the device I/O pool, the device reads'
runtime (its workers and 8 blocking threads), the control-ring thread, the closing thread, the refill threads (2 + the
fewer of the queues and `max_vcpus`), the threads that keep devices started ahead (one for each of the two kinds and one
that sweeps what gone processes left: 3), the threads that take devices back (64), `snapshot.encode_threads`, the prefault and
block-file threads above, the threads on which opens found several images beside each other (64 for the process; an open that finds none
free founds the image on its own thread), those that stop shared devices (32 for each of memory devices, images and disk bases;
a stop past them waits), and one each for the count of the host's devices, the size of its filesystems, the origin's credentials and
the removal of an earlier boot's stores: 965 threads at the defaults. To them comes one for each memory device that is
played back, while it is, at most `node.max_sandboxes`, on a stack of 512 KiB. The channel to the control process is served by tasks
and has no thread of its own.

**The ring loop.** A queue goes to the ring thread that holds the fewest queues, and counts there from that choice on: queues
that start together spread, and those of one device are armed at once, each on its thread. The first queue of a device builds every ring
runtime it needs, and a set of rings that cannot be built whole is not kept. A ring thread polls a read's answer inline for
at most 100 µs of polls in each turn of its loop (whether a budget that lasts until the thread parks is better is not measured), and serves at most 32 completions of one queue before those of the queues beside it,
so one queue's burst never holds them. It hands its answers to the driver whenever 32 are queued, so the guest of the first
answer of a long batch waits for no more than those, and takes at most 64 answers of handed-off reads before it serves
completions again. Many answers that come while the thread is busy write its wake descriptor once. Under the driver's user copy a request borrows a buffer only while
its data is in the process: a write's from its take to its store, a read's from the moment its answer is here to its commit.
Buffers are sized to the request, rounded up to a power of two from 4 KiB to 4 MiB (11 classes; a larger one is made and
freed at its commit), kept in one shard per ring thread (at most 64) on cache lines of their own, and at most 64 MiB of them
are kept for the whole process. A burst reuses what it allocated instead of allocating and zeroing one buffer per request.
These bounds are design goals, not measured.

## The remote channel

The control process and the remote process talk over `<run_dir>/remote.sock`, a Unix socket, so a
`userfaultfd` and a block device descriptor can cross, and each end checks its peer's uid with
`SO_PEERCRED`. Nothing listens on a network address for it. [contracts/node-channels.md](../contracts/node-channels.md#the-remote-channel)
holds the messages and records.

- Every exchange is one connection: one request frame, then one answer frame, within the bound of its
request ([contracts/node-channels.md](../contracts/node-channels.md)): 5 s, longer for an open, a close, a cancel, a flush and a stock release. Background
work answers `accepted` at once and its outcome later on the same connection.

- An open keeps its connection as the backing's handoff: the backing writes one byte each time it
publishes a record the control process waits on, and the connection closing is the first sign the
backing ended.

## Backings and their records

A **backing** is what the remote process serves for one execution: a memory backing (a memory device
membership, or a pager) or a root backing (a membership of a shared immutable disk device, and the
overlay image devices). The control process opens it with a specification that holds no secret; its
grants name the objects it may fetch, with no byte budget and no concurrency limit of its own: the
scheduler and the backing's permits bound its reads. Origins and credentials are node configuration,
read by the remote process at each open.

| Kind | Directory | Main records |
|---|---|---|
| Memory backing | `<system_dir>/memory-backings/<sandbox>-<execution>` | specification, owner, armed (a pager), progress, device, removals |
| Root backing | `<system_dir>/root-backings/<sandbox>-<execution>` | specification, backing, owner (with immutable base bindings), links to shared progress and read records |
| Shared device: a memory device, a served disk base or an image device | `<run_dir>/shared/<kind>/<name>` | `spec.json`, what it serves and under whose grants; `device.json`, the started device with its mark and its disk's sequence number |
| Started device that serves nobody | `<run_dir>/started-disks/<id>` | Its mark, its disk's sequence number and what was being done with it |
| Stocked device | `<system_dir>/device-stock/<id>` | The mark it was added under |

A backing writes its records before it answers ready and removes them at close. Its `devices.json` names its shared devices,
by which it has the same ones again in the next process. No record is synced.
Each record names the channel version that wrote it.

**Opens and foundings.** An open, a close and a takeover run on the block-file pool ([Threads](#threads)). An open makes its
backing's records directory at once on its own thread, clearing and making it again only where an earlier open left one. A
first open whose shared device another open is founding right now lets its place and its records go, waits for that
founding's end holding no thread (at most 20 s; a founding still running then refuses the open, retryable), and opens
again, joining the device by then standing; a reopen waits in place. One founding runs for each device key at a time, and an open
founds the images it lacks beside each other, each on a thread of its own. A
memory device's founding reads every generation's owned bitmap, zero bitmap and frame index in one ask, and a disk chain
opens over its bootstrap held in memory while it opens: the extents its document carries inline, and every other declared
extent read in one ask. Each first open logs its steps at debug, `a backing's first open ended`: its room (the table's
checks and an earlier entry's close), its wait for a place, its time from its connection's accept to its start, its work,
its devices' share of that work, its answer's wait for its task, and its waits for foundings; each founding logs
`a memory device was founded` or `a disk device was founded`, with its chain's open, its device's bring and whether it
traded its place.

A run's backings close when its VMM exits or its start unwinds. The control process first lets go of what the run holds,
its descriptor of the root device among them, and only then asks: the delete of a device waits for every open of it, so a
close asked while the node held one waited out its 10 s and left the device to be deleted after the answer. A close of a
backing that is opening or closing waits for it and answers `Closed`; an open in that case is refused, retryable. A
close runs in a task of its own and is never dropped: one that waits more than 10 s for its block-file place is logged
and waited for, and its member leaves the device even where the caller gave up; the records go once it ended. The
remote process logs each close's time (its liveness writer's, its device's) and each device's teardown by step (the
stop's turn, `STOP_DEV`, the queues' joins, `DEL_DEV`) at debug.

The **liveness record** holds one count that grows only while a serving unit answers its guest (faults
and pages for a fault loop, requests and pages for a memory device, requests for a disk); it holds no
metric. The path that moves the count wakes the unit's writer, which writes at most once a second and
once more when the unit ends, at once: the end cuts the writer's wait short, so a close does not wait out its interval. A
unit whose guest asks nothing writes nothing. A shared device also keeps a count of its own of the requests it
answered under this process, which every member names alike, the founder gone or not: the keepers judge that one.

## The keepers

The control process judges backings with a memory keeper and a root keeper every second, in this
order:

1. **The remote process is not serving** (down, hung, recovering, another major): nothing is judged;
its guests are stalled, not lost.

2. **A backing hangs while its process serves**: the keepers judge each device a backing reads through
(its disk's base, each image, a memory device and its base), each once however many backings share it.
The `List` answer names each served backing's devices with the requests each answered under this
process; the keeper reads the kernel's count of requests in flight from `/sys/block/ublkb<id>/inflight`,
its file opened once the device's `diskseq` is the one named, kept open and read again from its start.
A count of 0 starts the device's clock again, and so does an answered count that moved. A device that
holds requests and whose answered count does not move for `remote_block.device.worker_stall_secs`
(120) under a root backing, or for `remote_read.guest_read_deadline_secs` plus 30 s under a memory
backing, hangs, and every VM that reads through it is ended, its log line naming the device, its
requests in flight, its count and how long it stood. When more than one device hangs at once, the
keeper waits 60 s for a process restart first, on one clock that a new serving process starts again. A
count in flight that cannot be read leaves that device unjudged for the pass, its clock where it was;
a `List` that is not answered judges nothing. The serving process's own number of open requests is
never the first test: a stuck process may report zero.

3. **A backing ended**, or a serving replacement did not reopen it: the keeper ends the VM.

A backing is lost as well when the serving process lists it no longer although a run of this node still
stands on it (its directory was removed, for example): after three passes in a row under one process its VM is
ended. A backing whose records cannot be read is listed as ended, with its directory in the reason: nobody
will give its guest its device again. What was lost before a control process ever listed it, that process
does not know.

A pass that panics loses nothing: the keepers come back and the next tick passes.

A VM a keeper ends commits `ended` with `end_reason: backing_lost`
([D-61](../decisions/register.md#deviations-from-sandbox-lab)). The keeper takes the VM's handle before the kill, so the VMM's
exit is not recorded as `vmm_exited`; a kill that is not proven leaves the row as it is for the next pass.

A VMM that reads through an ended backing may exit before a pass hears of the end. So the judge of an exit
reads the records of the run's backings before it gives them back, and where one says that it ended, the run
ends with `backing_lost` too. It reads the records and not the backing's connection: that one also ends with
a remote process whose devices the next one takes back, and a run adopted at a restart has none.

A verdict ends only a run whose row runs: a start or a restore holds its sandbox's lock until its row
runs, and the keeper waits out no such lock, so a later pass judges that run once it runs.

Beside the passes, on a thread of their own so that a slow close holds up no judgement, the closes that failed
are asked again, each by its backing's number, and the backings that are left over are closed, eight side by
side and one round at a time. That "no run holds it" is not enough for the second: the
table of runs of a control process that starts again fills while it takes inventory, and a close stops
the device of a guest that may live. So nothing is left over before the inventory ended, nor while the
row cannot be read, nor while the row is of that execution and in a state in which its VM may run
(every state but `archiving`, `killing`, `quarantined` and `terminal_local`). A run holds each of its backings from the moment the node asks for its open, so a pass
never closes a backing whose open runs. It holds them until its VMM exits, whatever its row says: a
handoff's held VM keeps its backings while its row is `paused`, because a rollback runs it again. A run whose VMM a
restart adopted holds them in the same way, though an earlier control process opened them.

## Fills and hydration

**Hydration** fills each object a running guest reads into the node's hydration store, which every
backing reads before any origin. A guest whose objects are filled depends on no origin.

1. The control process derives jobs from what runs: one job per running chain, unless
`hydration.automatic = false` or the chain is read by a sandbox of a startup build asked to fill nothing; one per
held template target at its distribution level; and one for the whole images of each startup build that waits for
them. A job a build waits on goes ahead of every other waiting job, keeps its objects while the build decodes them,
and is answered with the end of its fill; a pass answers it failed at once where the job misses more than the
store's budget ([control-plane/templates.md](../control-plane/templates.md#startup-checkpoints)). No build waits so today: the
pull of its template decodes every image before its VM boots, so the jobs of builds here and below are designed and not written
([decisions/open-questions-node.md](../decisions/open-questions-node.md#the-parts-of-a-startup-build-the-node-does-not-run-yet)).

2. It pins the objects running guests read, so the store's sweep leaves them.

3. It starts a waiting job when one of the store's filesystems is at or below `capacity.disk.evict_above` (for a job that
only warms the sparse cache: the cache's own filesystem is), fewer than `hydration.max_fills` (8) of its kind
run (memory chains are one kind, disks and images the other), the job's last failure is older than 30 s, and
the store has room for the job's missing bytes. **The disk of a running guest waits**
`hydration.disk_delay_secs` (30) from the pass that first saw it run: a burst's link goes to the guests' memory
first. A held checkpoint that asks for the same disk whole ends the wait. **A template that restores map from served
devices** is pulled whole by the same loop, once, `hydration.disk_delay_secs` after the first restore that left it
there, as one fill of a disk with the same number, pressure and retry; after three failures it is left to the
template's next start. It takes none of the origin's pull places, so a boot always finds one.

4. The remote process reads a job's objects one at a time, in the class of its kind (memory fill or disk fill), with 8 extents of 4 MiB
in flight (one object filled at 38.6, 143.7, 259.7 and 431.4 MiB/s with 1, 4, 8 and 16 in flight against a simulated origin; eight holds most of that for a 32 MiB buffer, M-34), into one directory of the store: the one that holds it already; in a store of one directory, that
directory, measuring nothing; otherwise the first its name ranks whose filesystem, as the process's last measurement of it
says, stays at or below `capacity.disk.evict_above` with it, else the first that stays at or below `capacity.disk.refuse_above`
(a filesystem the process has not measured has no room), and **where none has room, the first it ranks anyway**: whether to fill at all is the control process's call, by the node's disk
pressure, and the disk guard then judges. Only a store of no directory refuses. One thread of the
process measures every hydration directory and every device-base directory each
`capacity.disk.usage_refresh_secs` (5 s); no fill and no start measures a disk. A peer import places each object
the same way, and a new device base goes to the delta root its key ranks first by the same rule.

5. It checks each 16 KiB chunk it reads back from the sparse cache against its CRC32C; the whole
object against its digest only where `hydration.verify_digest` is set. The cache keeps no checksum for an object whose format
checks itself, and after a power loss a record can stand over a chunk of zeros. So a copy of such an object is checked before
it goes in place, each frame once against its own checksum and decoding none; what fails is withdrawn, fetched again and
written over, at most 3 times. A copy that stays damaged is cut and the pass fails. A restore's fetch of whole files does the same.
**A pass's protocol**: it gathers the object's missing chunks into its sparse entry (at most 3 rounds, each over what the one
before did not get) and copies the
entry's data file to staging. An object may take 30 minutes and a second more for each 8 MiB; a pass that ends there, or at an
extent that failed, keeps what it assembled. A request for a job whose run was cancelled waits for the run's end and runs anew. The staging name is held under an exclusive lock, which is the cross-process "busy"
answer, and a busy pass fetches nothing. The root is claimed for the host's incarnation, so a file of the right size
is adopted unread. An interrupted assembly resumes: the staging file is cut back to whole chunks and, in digest mode,
its prefix hashed again. Only what the assembly wrote is resumed, each byte of it fetched or checked: a copy of the entry
is marked (`<name>.copying` beside the staging file) from before it begins until its chunks are checked, a claim that
finds the mark cuts the file to nothing, and a copy whose check finds a damaged chunk is cut to nothing before the pass
reads the object again, so a pass that stops early (the origin away, the job cancelled, the process killed) leaves no
unchecked byte that a later pass would take as whole. A digest mismatch discards the file and withdraws its chunks. A publish is tried 4 times; a
read back is at most 1 MiB. A fill waits at most 60 s for restores still settling the object: a memory device whose
prefault reads anything holds its chain's data objects from its founding until the prefault ends, and a start's playback of
images their layers until it ends; a pass that holds its staging name, and a warm, first wait for the object to
settle or for the job's cancel before they fetch anything, and then find in the sparse cache what the restores fetched.

6. It reports each object filled, warmed, held, busy (another job's fill holds it) or failed. A run that ends with no
report, as one that panicked does, leaves its key free and its callers with a retryable failure.

**What the node holds whole is fetched from nowhere.** A fill, a warm, a template's pull and a document's read all look into
every store of complete objects first (hydration, publication, the closures imported from a peer), as a guest's read does.

**An object is named by its content or by its writer.** What a guest wrote carries an assigned name; it is filled, counted, kept and
evicted as any other. Only `hydration.verify_digest` leaves it out, since nothing says what its bytes hash to: its size, the
chunk checksums and its format's own checks stand alone.

**The sweep and the disk guard** take objects no job and no running guest keeps, the longest unused first. A reader stamps an
object's access time when it first uses it, at most once a minute, since a data disk's own access times are up to a day old. A
reader also holds a shared lock on each file it has open: the eviction passes over such a file, whose blocks removing it would
not free, and counts it as in use. The peer provider closes what it served every minute. **What an ended fill left staged**
counts against the budget and goes before any object, and after a day whatever the room; a file whose writer lives is locked and
stays. Nothing staged goes before the first pass after a start, which finds the jobs that resume it.

### The hydration pass

One `hydration` thread runs the passes for the life of the control process; each running fill has a thread of its own,
blocked on the remote call. After a pass the thread waits on its queue until something wakes it or 5 s pass. A sandbox that
started running wakes it with its ID; so do a fill that ended, a pushed template or startup checkpoint that became held, a
build that asks for a fill, and a lay-out that ended. **While starts are hot** (a start of the jail stock is running, or the
last one ended less than 100 ms ago) the thread keeps taking started sandboxes from the queue until 250 ms have passed since
the previous pass *began*, then runs one pass for all of them; while starts are cold, passes are not spaced.

**Jobs are derived again on every pass**, each once by key, in this order:

1. Each attached memory device's running chain (`memory-<chain digest>`), with data from generation 0, or from the part's
first generation for a guest that maps a part over a base it holds whole.

2. Each running guest's disk chain (`rootfs-<digest>`).

3. The jobs startup builds wait on.

4. Each held template target: a `head` or `hot` target its head job; a `disk` or `full` target the whole images, keyed like a
running chain so the two share one fill. A template whose images are all decoded here makes no job; its objects are
*redundant*.

5. The pushed startup checkpoints' jobs ([Pushed startup checkpoints](#pushed-startup-checkpoints)).

A running guest whose chain is left to its origins makes no job, and its whole objects are kept as *read*. A memory job
lists, for each generation newest first, its owned bitmap, its zero bitmap and its frame index, then the data objects newest
first from the generation the job's data starts at; never the VMM state. Bitmaps come first because a replacement pager
bootstraps from them, and newer generations hold the pages written last.

**The queue**: the jobs that waited before keep their places, less those no longer derived or now running; then the jobs of
the sandboxes that just started, in start order; then every other derived job, in derivation order. A stable sort then puts
the jobs a build waits on first, and a job with nothing missing leaves the queue.

**A pass**, in order:

1. Replaces the pins. An eviction asks each object's standing: **kept** (held by a job, or an object of a whole-object job
or of *read*), **redundant** (an object of a template or checkpoint decoded here: no job fills it, and eviction takes it
first) or **ordinary**. Until the first pass after a start every object is kept, so a sweep cannot take what an adopted
guest reads. A job's own holds are counted references and survive a replacement.

2. Collects the fills that finished; one that did republishes the node's template holdings and wakes settling.

3. Sweeps the hot entries ([Hot data](#hot-data)).

4. Cancels every running fill whose job is no longer derived; what it assembled stays for a later job.

5. Answers build jobs: held where complete, failed where the missing bytes exceed the store's budget.

6. Starts nothing while every filesystem of the store is above `capacity.disk.evict_above`, and tells waiting builds why.

7. Counts as committed the bytes already whole in the store of every whole-object job's objects, each once, plus the
missing bytes of the fills that run.

8. Walks the queue. A job is admitted when it is not running, not complete, fewer than `hydration.max_fills` of its kind
run, it is past its retry time and its disk's wait, and committed plus its missing bytes fit the store's budget; a hot job must also be allowed (not lost
within the hour, not let go as idle unless its template has started since, and held already or within
`hydration.hot_budget_bytes`). **A job not admitted keeps its place and the walk goes on**, so no job blocks the queue;
an admitted one adds its missing bytes to the committed count.

A fill that did not finish (an object failed or was busy), ended with no outcome, or whose thread did not start, waits 30 s
before its job runs again. A finished range job counts as held for 15 minutes (a head) or an hour (hot).

The control process reports fills running, jobs waiting, bytes missing, and the bytes filled, the bytes found already
cached and the fills failed, as totals ([operations/metrics.md](../operations/metrics.md)).

### Pushed templates

A node with a durable origin and a remote disk plane runs the distribution owner. A push of template targets is applied only when
its fence and revision advance ([contracts/node-control.md](../contracts/node-control.md#template-targets)); a target named again
with the same content keeps its state and failure count, so a level change starts no pull, except one that raises a target
held at its head to `disk` or `full`: it is no longer held, so it is *wanted* again and pulled whole. A target is *wanted*, *pulling*,
*held* or *failed* with a retry time. Each wake reads *held* from the catalog (it is never remembered: a held target given back
is *wanted* again, and one that becomes held wakes the hydration pass), turns a failed target whose retry time passed *wanted*,
and starts pulls of wanted targets while fewer than 8 pull, each through the same flight a create of that template joins. A
pull ends *held*, *busy* (every pull place taken: back to *wanted*, with no wake of its own, since the place's holder wakes the
owner) or *failed*, which backs off 5 s doubling to 5 minutes. An accepted push, a pull's end, a lay-out's end and the remote
process serving again wake the owner (the last also turns every failed target *wanted*); its only timer is the earliest retry.

**What a pull holds.** A `disk` or `full` target is pulled whole: the template's record, its files and every image decoded. A
`head` or `hot` target is *held at its head*: the pull tells the node each image's chain, holds the tools files the template
pins, and writes the template's record in `template-heads/` beside `templates/`, apart from the templates held whole; it
decodes nothing, and the hydration pass fills its head job. A restore of one
of its checkpoints maps each image from the remote process's image devices and leaves the template's whole pull to the
hydration loop, as a restore over a template the node does not hold does; a boot stands its writer on the device of the disk's chain
beside them ([disks/roots.md](disks/roots.md#a-boot-over-served-devices)). A `head` or `hot` target is pulled whole
where a restore would wait for that pull: the node lacks the remote disk plane, its images are pmem and its VMM maps no
served device as pmem, the template has neither an image nor a disk of a chain, an image's origin is not the node's, or a layer has no copy the pull
names. A template pulled whole loses its head record, and each push lets go of the head records of the templates it no
longer names, but for one that the hydration loop is about to pull whole behind a boot. The node reports a template held at its head from that record
([control-plane/facts.md](../control-plane/facts.md)).

**What a level's jobs hold.** A `head` job holds, for each image of the root (the disk chain and every image under it, each read
under its own manifest digest), every layer's bootstrap extents the document does not carry inline; an `overlay_metadata` image
is held **whole**, since every lookup of a layered root reads it. A running chain's hydration job holds the chain's layers in
chain order, skipping those a held flat base stands for, then each underlying image's layers under its own content address. A
running guest's memory job (`memory-<chain>`) holds every generation's bitmaps and frame indexes and the data of each generation
its device reads; a guest that maps a decoded base under a part of the chain's generations from N on reads none of the data below
N, so its job (`memory-<chain>-from-<N>`) names none and nothing keeps those objects for it. A hot disk job reads the chain's own prefetch list, cut at `hydration.hot_disk_cap_bytes`.

### Pushed startup checkpoints

A node lays out and fills the startup checkpoints the control plane pushes to it
([control-plane/templates.md](../control-plane/templates.md#distribution)), only those of its own class: the checkpoint's CPU
template equals the node's and the node's restore format reads the checkpoint's. A node that cannot state its class takes
every checkpoint as its own, so each is declined with a reason; a checkpoint of another class is ignored and nothing is
kept of it.

Each checkpoint is *wanted* (with a retry time), *laying*, *held* or *ready*, or *declined* with a reason. A checkpoint named
at a new ready revision starts over; one that leaves the push is forgotten. A decline lasts until the revision changes:
no class, another class, a runtime the node cannot restore, an object location that is not a durable origin (it would need a
grant minted for one restore, which a standing push cannot carry), an origin the node does not read, a memory chain without
the remote memory plane, a disk chain without the remote disk plane.

**Lay-out is one at a time**, the earliest due in push order first, in the background lane. A checkpoint this node built
(it holds the local artifact of the same manifest digest) is held at once with nothing to fill. Otherwise the node resolves a
ready descriptor as a restore would, with no grant, and leaves the disk served: settling lays it out once its layers arrive.
A failure, or a panic, returns the checkpoint to *wanted* with a retry 30 s later; the end of a lay-out wakes the
distribution owner, the hydration pass and settling.

A held checkpoint's jobs follow its template's level, all memory jobs first, then disk jobs, then hot jobs:

| Level | Memory | Disk | Hot |
|---|---|---|---|
| `head` | The head job (`memory-head-<chain>`: every generation's bitmaps and frame indexes) | The head job | — |
| `hot` | The head job | The head job | The disk record's blocks, cut at `hydration.hot_disk_cap_bytes`, and the memory playback plan, cut at `hydration.hot_memory_cap_bytes`; the memory one dropped where the memory is decoded. Then each image the build recorded and the node does not hold decoded: its record, cut at `hydration.hot_image_cap_bytes` |
| `disk` | The head job | The whole disk chain | — |
| `full` | The head job and the whole chain from generation 0 | The whole disk chain | — |

A memory chain decoded here as a flat image makes no memory job; its objects are redundant. A held checkpoint is *ready*
when each flat form its ask names is settled: a flat disk where it has no disk chain or its lay-out is not due, a flat
memory where it has no memory chain or the chain is decoded here. Only checkpoints at `full` are candidates for decoding.

A fresh boot of a template reads ahead the disk record of the newest held startup checkpoint of that template (the highest
ready revision, or the chain built here where the node built it), where that chain's lowers begin with the image's own,
digest by digest, and it names a record that differs from the image's own hint
([node/disks/roots.md](disks/roots.md)); a chain that names none, as a startup checkpoint's writable disk does, leaves the
boot the image's own hint.

Jobs are not stored: a restart of either process derives them again, and each object resumes from what
the last pass left. **When the remote process serves again** after a pass of the keepers found none, or another process, the fills, the
pulls of pushed templates and the lay-outs of disks that failed meanwhile are due at once: their waits were for a process that was
away. A failed pull keeps its failure count, so an origin that is still away is asked no more often than before. A publication can also ask a fill into the publication store (complete disk
objects for a tail rewrite), under a reservation the control process makes; such a fill refuses memory
jobs, hot ranges and partial objects, and cancels when its last caller leaves.

### Hot data

A template distributed `hot` gets, for each startup checkpoint, two more jobs: the blocks of its disk
chain that its read record names, and the pages a restore of its memory chain plays back. A startup
checkpoint's writable disk carries no recorded order
([control-plane/templates.md](../control-plane/templates.md#startup-checkpoints)): its disk job warms
only what its chain's prefetch list names, nothing where it names none. The remote
process opens the chain with no guest, resolves the hint through it, cuts the plan at
its cap (`hydration.hot_memory_cap_bytes` for a memory chain and `hydration.hot_disk_cap_bytes` for a disk chain, 128 MiB
each), and warms the extents at background priority, each in the class of its kind. An application's memory record is
larger than 32 MiB, and a guest waits for what a cap leaves out. Evidence (sandbox-lab): in a burst of 1,000 creates over 20
templates, the origin 30 ms away, 128 MiB against 32 MiB took agent ready from 1,399 to 942 ms at the median, and 256 MiB
held the same bytes.
The outcome says how many bytes the cap left out. **All requests of a plan are asked for at once**, 64 at most, and the
scheduler decides how many are on the wire: one after another, 200 ranges of an origin 30 ms away take 6 s. A warm
holds no bytes and reads none back: each request ends once its chunks are in the cache. A warm fetches only the chunks the
object's sparse entry lacks, also where no broker holds the entry open; the plan's extents are joined only where
they touch, up to 4 MiB a request, in the order of their earliest read. Measured (M-302): a burst of creates of a
snapshot held hot fetched 9 to 11 ranges, about 7.8 MB, against 4 ranges covering the whole chain's 15.0 MB. The control process keeps a
ledger of hot entries (one chain of one checkpoint) within `hydration.hot_budget_bytes` (10 GiB), counted from
what the sparse cache holds, each chunk once. It looks at most every 10 s, reading the cache's own chunk records with no
lock and asking the remote process for nothing; an object the store of complete objects holds counts as there and costs the budget
nothing. An entry that holds less than half of what it brought in
is lost, leaves the ledger, is reported warm no more, and is not filled again for an hour. The ledger is kept in a file
(`hot-entries.json` in the first data directory, renamed into place, not synced), so a restarted control process still lets go of
what the last one brought in; a file that does not read is an empty ledger. An entry goes when no pass derives it
for ten minutes, when its template has not started for `hydration.hot_idle_days` (10, counted from its first fill at the earliest), or when the held
chunks pass the budget (longest unused first); its chunks that no kept entry names
are then let go: their records are cleared, and the disk has their space back at once where no backing reads the object, else with
the object's entry. `agentrun_hot_reclaimed_bytes_total` counts what the disk got back. What the remote process could not let go of is asked for
again at the next pass.

**A checkpoint whose root names an image-reads document** ([artifacts/formats.md](../artifacts/formats.md#image-reads-document))
gets one hot job more for each image it recorded that the node does not hold decoded (`hot-image-<chain>-<reads>`, its key the image's
chain document and a digest of the reads, so templates over one image that read different parts of it each have their job): the lay-out fetches the document into the publication store under the root's copy of it, finds each image's chain
document among the chains the node was told (its pull of the template records each image's before decoding it), and the job warms the
image's record through the image's chain, its layers read by the copies the template's push names, cut at
`hydration.hot_image_cap_bytes` (256 MiB), inside the same `hydration.hot_budget_bytes`. An image whose chain the node was not told,
or whose layers the push names no copy of, makes no job. Since a node pulls every template pushed to it and decodes its images, the
job warms an image only until the node holds it decoded; from then each pass derives none, and a start maps the decoded file. Evidence (sandbox-lab): a prototype that held the image records of 20 AIO
templates whole, in a burst of 1,000 creates, took agent ready from 942 ms to 822 ms at the median and usable from 12.6 s to 11.8 s,
for about 850 MiB more held; cut at 32 MiB, the records changed nothing. A document that cannot be fetched or read costs only the image jobs; an image
whose chain cannot be read costs only its own. An image the node holds decoded makes none: a start maps the decoded file.

## Closing a block device

A killed process can be the last opener of one of its own devices with a read in flight, and its exit then waits in the
kernel until a process serves the device again. The descriptor order of [Start order](#start-order) covers the releases of an
exit: block devices sit below every ublk character device and ring, so the kernel, which releases a dead process's
descriptors highest first, releases them last. That order does not cover a release a live thread already makes when the
process is killed, so the live process never waits in the kernel's release of a device's last open:

1. It opens every block device with `POSIX_FADV_RANDOM`, so its own reads leave no read-ahead in flight past their answer.

2. The read-ahead open of a memory or image device ([node/ublk-devices.md](ublk-devices.md#the-read-ahead-of-memory-and-image-devices)) stays until the device stops, and closes
after the stop, which ends every read in flight.

3. The open of a page-cache fill closes once it is done with the device. It may be the device's
last one, so it first waits in user space, in a sleep a kill ends, until the device's `inflight` count in sysfs reads 0,
read at most every 32 ms and for at most 30 s; only then is `/dev/null` placed over the descriptor (`dup3`). Nothing else
waits for this close: the fills of the chain's objects go on before it.
A device's stop first ends its fill or playback: no further read of it starts, those in line end unread, and the open
closes, for which the delete waits.

4. An immutable disk device's identity check may open it for a moment; the block-file pool owns that open until recovery
completes, at a descriptor below the ublk descriptors.

## Held manifests

The remote process's range provider names a manifest digest in its inventory when the node holds any object of that
digest's entry complete in a served root. The served roots are the directories that the provider reads: no other list
exists, so the node states nothing it would not serve. To find the chain documents among the objects, a look in a task of its
own reads the first bytes of each file once, and a file whole only where it starts as a document does. Peer discovery
finds holders from that inventory
([artifacts/remote-reads.md](../artifacts/remote-reads.md#peer-discovery)). The control process decides what is held and
keeps its own copy of the index. An entry is a digest a peer reads by, the objects held for it, and, where a canonical
manifest has the digest, the manifest's binding of blob names to objects; a publication's entry is its closure's blobs and
the encoded objects of its chains.

1. **Learn.** The control process learns an entry when a template is registered, a checkpoint is laid out or published,
and a handoff is exported or imported.

2. **Learn again at start.** It learns each publication the publication store holds whose artifact still has a row, and
each handoff record.

3. **Forget only what is deleted for good.** A compaction's retirement, the sweep of unnamed layers, the eviction of a
landed publication and the reclaim of a handoff each name exactly what they deleted. An object still complete in another
served root stays. An entry left with no object goes, with its binding. A cache that evicts what it may fill again
forgets nothing: the inventory reads completeness where the objects are.

4. **Tell.** `HeldManifests` states the index whole to a remote process the control process has not told, then one
numbered step at a time (learned entries, deleted objects, dropped entries), at a position (epoch, sequence). The remote
process applies a step only at its position plus one and answers its position either way; a gap makes the control
process state the index whole again.

5. **Read each entry alone.** An entry the remote process cannot read, such as a canonical manifest that does not hash to
its digest, is not held, is logged once and is counted in `agentrun_remote_held_manifests_refused_total`; the rest of the
update applies.

6. **When.** The control process tells when another remote process serves, when the index changes, and after a failed
telling at 100 ms, doubling to 30 s. A beat of the same serving process tells nothing. No create waits on any of this.

## Publication steps

[artifacts/publication.md](../artifacts/publication.md) owns the protocol. The remote process carries
out each step the control process orders, under the job's fence, on its background runtime (a
handoff's on its serving runtime), records the outcome under its state directory before it answers,
and answers the same outcome to a repeated request. A request for the step running attaches to it; a
request below the fence is refused; one above the fence stops the running step first. A restart loses
the step in flight; the job issues it again and resumes from the uploads its row kept.

## Explicit peer imports

A handoff's target imports the recovery closure from the handoff's source alone, with no origin and no discovery
([lifecycle/migration.md](../lifecycle/migration.md)). The control process sends `ImportPeer` with the record that
[contracts/node-channels.md](../contracts/node-channels.md#records-carried-as-json) defines. The remote process refuses
an import before it admits a worker when any of these holds:

- the deadline is not in the future, or is more than 30 min ahead;

- `limits.objects` is outside 1 to 65,536, `limits.bytes` is 0, `limits.depth` is outside 1 to 1,024, or
`limits.document_bytes` is outside 1 byte to 16 MiB;

- the source names no address, or more than 32.

Two imports run at once. An import past them waits for a worker in arrival order until its deadline; it is not refused.
The import runs on the serving runtime's blocking threads, because a guest is stopped or a restore waits for it. Its
fetches take Startup-class turns of [the request scheduler](../artifacts/remote-reads.md#the-request-scheduler), below
every guest's demand read. One deadline covers the whole import and the control process's wait.

1. **Bind.** The worker writes the request to `attempts/<attempt>/order.json` in the attempt's own directory, or reads the
one there. A different request for the same attempt is refused as invalid.

2. **Documents.** It fetches the publication root, then walks the closure plan. A read the peer answers busy is asked again
until the import's deadline where no other holder is left to try, and once where one is. An exchange that fails is made
again on another connection, 4 times or 2 (another holder left), after 50 ms doubling to 500 ms. It links each chain document the node
already holds (hydration store, materialized documents, publication store, a complete-local origin) and fetches the
others. It checks each document against its digest either way. A closure over a template names the template's documents
and never carries them. A chain's document must name no object, nor another size of one, that the root's list of the chain
lacks: such a root is refused here, before an object is fetched, and not by the guest that would miss one. The recorded
reads of the image a root names are part of the closure.

3. **Objects held.** It links each complete local object at its expected size under a private name, taken before any
eviction can take the name it is held under. Across filesystems it uses the publication store's verified copy, or copies the
object and hashes the copy: one that is not the object is removed, and the object is fetched.

4. **Objects fetched.** It fetches the other objects 4 at a time, each in parallel extents of 4 MiB (4 of one object and 8 of
one import at once, the least a provider grants a node), from the named peer only. A blocking thread hashes and writes an
object's extents in order. An extent that fails is asked for again as a document is; the extents before it stay. Where the
hydration store is on the attempts' filesystem, an object goes into the store first and is linked into the attempt: an
import that fails later loses nothing it fetched, and the next attempt links it. After one object fails it starts no other
object, and it drives every started object to its end.

   **One writer.** An object's staged file in a store, `.staging/<name>`, is claimed under an exclusive lock by whoever
writes it: a fill, a round's fetch or an import. What an ended writer left whole is taken up again and hashed with the
rest; a resumed object that does not hash to its digest is fetched once more from its start. A round's fetch waits for
another writer until its deadline and then finds the object. An import does not wait, since that writer may be a fill nobody
waits for: it fetches a file of its own in its attempt.

5. **Verify.** It opens the attempt's objects at their sizes and inodes without a payload hash: the peer transport checked
a fetched object, and this host's own publisher or importer wrote a linked one.

6. **Answer.** It answers `PeerImported` with the objects, the bytes and the payload bytes it took from the peer
(documents included; cache hits, framing and retransmissions excluded).

The blocking worker owns the attempt until its writes settle. A disconnect of the control process's connection releases
neither the attempt nor its pending writes. `CancelPeerImport` writes a permanent marker for the attempt; a busy writer
makes the cancel retryable and leaves its files intact. The answer is no grant of custody: the control process journals
custody in the node store ([node/store.md](store.md)) before it grants readiness. A custody row moves `importing` →
`held` → `releasing` → `released`, or `importing` → `cancelling`; a release names its settlement (abandoned, deleted, or
adopted by a named checkpoint owner) and is journaled before its files go.

The control process asks an import with limits of 65,536 objects, 256 GiB, 16 MiB of documents and a depth of 64 (the remote
process accepts up to 1,024), and a deadline of the lesser of the restore lease's end and 30 minutes; the attempt ID is a fresh
UUIDv7, its time the claim's age. Holders are tried in turn, and the error answered is the first a retry may mend, so an
undialable holder does not turn another's `busy` into a final failure. A node that serves no remote memory refuses a paged
guest's import before fetching anything, naming the artifact. An import installs by hard-linking the verified inodes into the
publication store, saving the artifact row and releasing the claim. **Each lifecycle sweep reconciles custody**, 256 rows a page,
skipping rows of another holder incarnation: an `importing` or `cancelling` row older than 30 minutes and 120 s is cancelled,
then released `abandoned`; a `held` row older than 600 s is released `deleted`; a `releasing` row is released again with its
settlement; a failed release is tried at the next sweep.

**Named-peer fetches.** A running handoff's target reads each round's chain from the source while the guest runs, with
two more requests. Neither uses discovery or an origin; two run at once.

| Request | What the remote process does |
|---|---|
| `FetchPeerDocument` | Reads one document whole from the named peer, checks it against its digest and answers its bytes, at most `maximum_bytes` |
| `FetchPeerObjects` | Fetches into the hydration store, for the named tenant and under the named manifest, the objects the store does not hold complete, 4 at a time in turns of the memory-fill class, each as an import fetches it. After one fails it starts no other. It answers `PeerFetched`: the named objects the store now holds complete, their bytes, the bytes it took from the peer, and why the others are missing where some are |

## The durable origin client

The control process makes no origin request that moves bytes: it forwards every store and fetch to
the remote process. Uploads run in the Publish class. A fetch of files says what it is for. Files that a start waits for
are read in the startup class, those of at most 1 MiB in its urgent lane; a larger one takes turns with the other
starts' playback. Files that only later starts need (a pushed template, a template left to the hydration loop, an image's
reads document) are read in the disk fill class. When a start joins such a pull, the control process says so on the
fetch's connection (`FetchWaited`), and the remote process moves the requests that still wait into the startup class.
While the remote process does not serve, a transfer is refused at once, retryable, so a restore that
needs the origin goes to another node.

**Documents.** A document fetch (a chain document, a publication root) is shared by every reader of
it. Documents in flight hold at most 2 GiB of budget, counted in KiB:

1. The first reader enters the document in the table of documents in flight and starts its fetch,
taking the most a document of its kind can be (4 MiB for a root, 16 MiB for any other). A reader of
a document already in flight takes nothing and waits for the one fetch, until its own deadline.

2. A fetch that finds no room waits for budget in order; it is not refused, because the node admitted
the restore. A reader whose deadline passes leaves; the fetch is aborted only when its last reader
leaves.

3. Once the document arrives it gives back all but its own length, and keeps that until its last
reader and its store write release it.

4. At most 512 roots or 128 other documents are fetched at once.

A fetch with a deadline gives up at it, stops the objects in flight, removes every file it began, and
refuses as retryable; a deadline already past is refused without asking the origin.

## The request scheduler

Every broker draws its source requests from one scheduler; [artifacts/remote-reads.md](../artifacts/remote-reads.md#the-request-scheduler)
specifies its rules (classes, the demand ceiling, floors, promotion, the window budget, the
write-behind rooms, the startup floor).

## Health and restart

| Event | Effect |
|---|---|
| The process restarts | Every guest with remote memory or a remote root stalls until the new process reopens its backings; no guest ends. The new process takes each ublk device back with the kernel's user-recovery commands ([ublk-devices.md](ublk-devices.md#recovery-by-a-new-remote-process)), reopens each backing from its records beside that, and serves. A device it cannot take back ends its backing, and the keeper ends the VM. |
| A record it cannot read | Stays; no device number in it is authority to delete anything. A directory that holds a specification and no device record is removed: no device stands behind it. |
| The control process restarts | Nothing changes for the remote process; the new control process re-learns the backings with `List` |

The control process watches the remote process over a health connection (`Watch`, a beat every
500 ms). The first beat names the process, and the control process holds it (a `pidfd`) beside the connection: a child or a
stopped thread may keep the connection of an ended process open. The end of either is the end of the process as far as the
node knows: it is **down** until the next beat. Where the control process sees no process of that ID and start time, as
from another PID namespace, the connection alone tells. A process that answers the watch with another major of the channel is
of **another version**, which the log and `agentrun_remote_health` tell apart from down; its backings are withdrawn like those of a
process that is down. A
dial alone proves nothing, because the service manager keeps the socket of a process that is gone and connects to
it stay queued; one that finds the queue full gives up after 1 s. The process is **hung** after 10 missed beats (5 s), or when its shared state
leaves a probe unanswered for 5 s; a silent process is not taken for down before that, which would withdraw the node's
facts and end every fact stream twice over. Every exchange that waits looks at the judgement each 500 ms and ends, retryably, once
the process is hung or down; background work has no other bound than a day, since it goes on without its caller and asking
again only joins it. The client redials after 100 ms, doubling to 1 s. The process feeds its own
service-manager watchdog from `READY=1` on, since the manager counts from there. While it reopens the backings of an earlier
process it is fed as long as another one was gone through in the last 300 s (one may wait for its chain at a slow origin, and
a restart would begin again); once it serves, a probe every 1 s judges it, and it starves after 8 s of a serving stall. In
both it starves once no ring carries its device commands ([ublk-devices.md](ublk-devices.md#control-commands)). At a stop it gives fetches
2 s and the device stock 1 s.

**What a process does that does not serve.** While it recovers, and from the begin of a stop on, it tells what it is
(`Hello`, `Watch`, `List`), takes what it is told (held manifests, peers), and ends work (the cancels, an
acknowledgement). Everything else is refused, retryably: an open, a close, and every job, fetch and step, whose reads and
device commands the waiting guests' devices need.

## Metrics

The process serves its own metrics at `remote.metrics_listen`; the families are in
[operations/metrics.md](../operations/metrics.md#remote-process). A **serving unit** (a fault loop, a memory device, a
served disk) enters the process's table of units for its life. A scrape adds the live units' counts to the totals of
the ended ones, which a unit folds in as it leaves, so a counter never goes back. A shared memory device is one unit.
Each serve of a device that serves a disk's base or an overlay root's image is one unit, with or without a read record.
A unit counts the requests its device answered since its serve began, so a device kept started and handed on to the
next backing counts each request once. Only a disk's base keeps a read record.

Each ring thread keeps, for each of four steps of a ublk read, an atomic sum of nanoseconds and an atomic count:
`ring` (the one poll of a read answered on its ring thread), `pool` (a pool thread's first poll to its answer), `back`
(that answer to its ring thread taking it; a batch queue's read has none) and `commit` (the copy of an answer into its
request and its commit). A read's wait for a pool thread is a histogram of its own. The counters cost two relaxed atomic
adds a step and take no lock; what they and the pool wait leave of a request's time is its wait for its ring thread.

## Memory bound

The remote process has no `MemoryMax`, so its memory is bounded by construction, a sum of terms each
of which a setting bounds. The process logs the sum and its terms at the start and serves it as `agentrun_remote_memory_bound_bytes`, beside
the memory it has (`agentrun_remote_proportional_set_bytes`). On a host with less memory it warns and starts all the same: no load has every term
full at once.

| Term | Bound |
|---|---|
| Decoded block cache | `remote.decoded_cache_mib` (128) |
| Indexes of open disk chains | `remote.chain_index_mib` (1,024): the merged indexes and the jump tables of every disk and image chain that is open, and while one opens the most that its open may hold at once, which its document says before a byte is asked for: 64 bytes for each run of its layers (two mappings for each in the merged view, beside the views that it is made of), 3 bytes for each 4 KiB of a compressed layer, and its bootstrap. A chain above the whole room is refused for good. One that finds it taken waits up to 5 s where opens that run may give enough back, and is refused for now where the open chains hold too much |
| Decode buffer pool | 32 MiB: 512 frames of 64 KiB or 2,048 blocks of 16 KiB |
| Spare user-copy buffers | 64 MiB ([the ring loop](#threads)) |
| Buffers of device reads that wait | 256 MiB for every device's reads (memory devices, served disk bases, image devices): 192 MiB for reads whose bytes are here, held while they decode and copy, and 64 MiB for the few that fetch with their buffer. A read past its room waits for it as a task that holds no buffer (`agentrun_remote_device_reads_waiting_for_room`), until its guest read deadline; `agentrun_remote_device_reads_out_of_room_total` counts the reads answered an I/O error there |
| First windows of guests' requests in flight | `remote.demand_ceiling` (1,024) × 256 KiB; what a window has past them is in the window budget |
| Document budget | 2 GiB in flight; each document's own length afterward, until its readers release it |
| Write-behind rooms | 256 MiB guests' runs, 128 MiB background runs |
| Window budget | `remote.window_budget_mib` (512) |
| Background requests in flight | `remote.background_budget` (128) × 4 MiB |
| Device queues | Per device, by queues × depth: no buffer of requests, since a driver without user copy is refused; 195 to 275 KiB of kernel memory measured for a stocked 4-queue device (M-77) |
| Devices kept started | Host kernel memory, not the process's: about 1.5 MiB each (M-297), at most `pool.ublk.disk.started_high_watermark` (1,024) devices of disks and as many of images that nobody uses, and `pool.ublk.memory.low_watermark` (128) memory devices |
| Block device slots | 16,384 reserved descriptors; two for each presented memory device (its read-ahead open and its prefault open) and one for each image device (its read-ahead open) |
| Prefault buffers | 1 MiB per prefault thread, at most 32 + 8 |
| Decoded memory frames | 8 frames of 64 KiB per open compressed generation, which every device over it shares, at most one for each of `node.max_sandboxes`; a frame that several readers miss at once is decoded by one of them |
| Frame pool for a handoff | 4 steps × `snapshot.encode_threads` × 64 KiB × 2 |
| Thread stacks | The thread bound × the stack size (2 MiB, and 512 KiB for a memory device's playback) |

`operations/metrics.md` names the gauges that report each term, and
[architecture/budgets.md](../architecture/budgets.md#remote-process) gives the worked sum for a node
of 1,000 guests. Each bound is a design goal, not measured; the process's measured peak is about 6 GB at 1,000 restores of distinct
checkpoints (M-33). Evidence (sandbox-lab): copying answers into 2 MiB pieces held a read-back peak of 5,663 MiB against
6,321 MiB without (M-78); the process keeps the frames as they came.
