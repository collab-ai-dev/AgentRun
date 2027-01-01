# Cloud Hypervisor changes

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | Every change AgentRun carries on upstream Cloud Hypervisor, each specified by its API shape, state, descriptors, queue barrier, seccomp needs, failure response and parameters; the macOS devices; how the node qualifies a binary |
| Owner area | vmm |
| Depends on | [vmm/README.md](README.md), [vmm/firecracker.md](firecracker.md), [node/disks/operations.md](../node/disks/operations.md), [node/memory/capture.md](../node/memory/capture.md), [guest/macos.md](../guest/macos.md) |

## Shape

- Cloud Hypervisor serves HTTP on a Unix socket under `/api/v1/<endpoint>`. Every new endpoint is
`PUT`. Descriptors travel as `SCM_RIGHTS`. A malformed body, a wrong descriptor count or an unknown
field answers 400. An error on the VMM thread answers 500. Success answers 204, or 200 with a body.

- The node builds the binary with the features `io_uring`, `kvm` and `local-cow`, and accepts only its
pinned release line ([vmm/host-qualification.md](host-qualification.md#pinned-upstream-releases)).

- **Qualification by feature list.** Each change adds a string to the binary's feature list, which
`cloud-hypervisor --version -v` prints as `Enabled features: [...]`. The node refuses a binary that
lacks a required feature, and a macOS node a binary that lacks a desktop feature. The node never
infers a capability from the version string.

- The node starts every VMM with `--guest-reset-action exit-vmm`, so a guest reset ends the VMM.

- The node prepares each VMM of its process stock before any request reaches it: the VMM creates its KVM VM
([VM ahead](#vm-ahead)) and starts the threads every guest has ([Threads ahead](#threads-ahead)). A VMM started on a
request's path prepares neither.

- **The VM the node describes**: `serial` null and `console` off; `core_scheduling` off (a cookie would stop the node's
processes from sharing a core; not measured); memory `thp: false`; a balloon of size 0 with `deflate_on_oom` and
`free_page_reporting` (Linux launch profile only); the NIC with `num_queues` 2 and the checksum, TSO and UFO offloads
named, because the upstream VMM offers none unless named. Writable disks get `vmm.cloud_hv.disk_queues` (4) queues of
depth 128 (upstream's default, not measured); the tools drive keeps one queue. Measured (M-83): COW random reads at QD32
794-801 MiB/s with one queue against 1,696-1,733 with four, sequential reads 5,145-5,253 against 15,426-15,767; random
first writes gained nothing, since ext4 runs allocating direct writes one at a time.

- **The guest disk's read-ahead** is `vmm.cloud_hv.guest_disk_read_ahead_kib` (1,024; a multiple of 8 from 128 to 8,192),
reported as half through `guest_optimal_io_size`. Measured against 8 MiB (M-84): a cold 128 KiB sequential read with one
worker 40,909 to 18,327 IOPS (-55 %), with four 47,353 to 38,917 (-18 %), and the page cache of 200 scattered pages of a
mapped 1 GiB file 805 to 193 MiB; cold random reads and a Python start unchanged. The density gain decided it.

- Measured idle cost of the delta engine (M-87): about 337 KiB of proportional memory a VM over a raw disk, 3 descriptors,
no thread.

| Required features | Desktop features (macOS) |
|---|---|
| `mapped_memory_chain`, `direct_memory_snapshot`, `memory_layers`, `written_pages_from_dirty_log`, `cold_memory_layers`, `net_tx_rate_limit`, `vcpu_cgroup`, `virtio_mem_whole_region`, `rate_limit_update`, `tap_mac_refused`, `memory_read_advice`, `restore_memory_runs`, `restore_owned_net_queues`, `restore_clock_continues`, `vm_ahead`, `threads_ahead`, `restore_irq_routes_at_once`, `memory_rounds`, `cold_memory_rounds`, `memory_skip_zero`, `local_cow_update`, `local_cow_settle_bound`, `no_guest_flush`, `pause_settled` (the local COW engine is a build feature, `local-cow`, not a listed string) | `pci_bar_window_move`, `pci_bar_window_restore`, `display_framebuffer`, `virtio_input`, `virtio_early_queue_enable`, `vsock_config_any_width`, `vsock_rx_chained_buffers` |

## The calls the node makes

| Operation | Calls, in order |
|---|---|
| Stock | Spawn, with its own `vms/<backend id>` and its `capture/` in every delta root ([vmm/jail.md](jail.md#filesystem-ruleset)); wait for the API socket (15 s); `PUT vmm.create-vm-ahead {nested: false, smt: false}`; `PUT vmm.threads-ahead {vcpus: 1, block: 1 or 2, net: 1, net_ctl: 1, vsock: 1, rng: 1, balloon: 1 where one is wanted}` |
| Boot | Raise `memory.max`; for a resizable VM write the `vcpus/` child's `cpu.max`, then `PUT vm.vcpu-cgroup` with its descriptor; lay out the root, tools and drives; `PUT vm.create` (`cpus` with the CPU profile file where a template applies, `kvm_hyperv` for Windows, `max_phys_bits`; `memory`; `payload`; `serial {mode: Null}`, `console {mode: Off}`; `vsock {cid: 3}`; `balloon {size: 0, deflate_on_oom: true, free_page_reporting: true}` where the launch has one and reporting is on; display and input for a desktop; `disks`: the root, the tools at its slot, the lowers and data disks, writable ones with `num_queues` and `queue_size: 128` and the optimal I/O size; `pmem`; `fs`); for each NIC `PUT vm.add-net` with its queue descriptor; `PUT vm.boot`; move the vsock and pointer sockets and remove the staging directory |
| Restore | Raise `memory.max`; `PUT vm.vcpu-cgroup`; lay out the disks; stage `restore/` ([Restore request](#restore-request)) and make it readable by the VMMs' group; lay out the memory layers; in a burst `PUT vm.memory-read-advice {advice: random}`; `PUT vm.restore` ([Restore request](#restore-request); descriptors: the NIC queues, the run table, the layers newest first, the pagemap last; timeout the larger of 10 s and the memory at 64 MiB/s); move the sockets and redraw a desktop; `PUT vm.add-fs` for each filesystem mount. The guest runs at `PUT vm.resume` |
| Pause, resume | `PUT vm.pause`, or `PUT vm.pause-settled {settle_ms}` for a cut of two disks (on failure `vm.info` must read Paused); `PUT vm.resume` |
| Snapshot | `PUT vm.pause`; `PUT vm.snapshot {destination_url, memory_layer_offset?, memory_zero_base?, memory_skip_zero?}` (`memory_skip_zero` only for an image) with the layer's (and the pagemap's) descriptors; `PUT vm.local-cow-update` (seal or switch); `PUT vm.written-pages {source: dirty_log}` where it applies; `PUT vm.resume` (the rest is built after). Rounds use `PUT vm.memory-round` |
| Resize | `PUT vm.resize {desired_ram}` (boot memory plus the plugged size, in bytes), skipped where `vm.info` already asks for it; poll `GET vm.info`; `PUT vm.rate-limit {id (root, data disk or NIC), rate_limiter_config or {}}` |
| Resize proofs (node start) | vCPU resize: no call (the binary's `vcpu_cgroup`, Linux 6.0, and a scratch leaf with a threaded `vcpus` child, [vmm/host-qualification.md](host-qualification.md#feature-matrix)). Memory: in a VMM spawned as a fixed VM's, `PUT vm.create` (1 vCPU, 128 MiB, `hotplug_method: VirtioMem`, `hotplug_size` 128 MiB, no disk, `memhp_default_state=online_movable`, a root the kernel waits for); `PUT vm.boot`; `PUT vm.resize {desired_ram: 256 MiB}` and `GET vm.info` polled every 5 ms until `memory_actual_size` holds the step (10 s for the boot and 5 s); `PUT vm.resize {desired_ram: 128 MiB}` and `vm.info` polled within 5 s; `SIGKILL` |
| Hot-plug | `PUT vm.add-fs` (sockets lent); `PUT vm.remove-device {id}` (a `404` counts as done), then poll until the device is gone, within the API readiness bound |
| Reconnect I/O | `GET vmm.ping` |
| End | `SIGKILL`; there is no shutdown call |

## Restore request

The node restores with one `PUT vm.restore`. A VMM serves one VM, so every option below is in force only while that one
request runs on the VMM thread, and is cleared when it answers, whatever the outcome; a check after the restore that fails
deletes the VM before the answer, so no half-restored VM remains.

| Field | The node sends it | Requires |
|---|---|---|
| `source_url`, `memory_restore_mode`, `resume` | Always; `resume` is `false` | — |
| `memory_chained` | For a memory device, and for every private (`CopyOnWrite`) restore | `pagemap` |
| `memory_runs` | Where the restore maps a memory file of this host and the node knows its runs ([Memory runs](#memory-runs)) | `CopyOnWrite`, `resume: false` |
| `net_fds`, `net_queues_owned: true` | For each NIC ([Owned TAP queue](#owned-tap-queue)) | `resume: false` |
| `clock_continues: true` | For every guest but Windows ([Clock at restore](#clock-at-restore)) | `resume: false` |
| `irq_routes_at_once: true` | Always ([Interrupt routes at once](#interrupt-routes-at-once)) | `resume: false` |
| `memory_layers: N`, `pagemap: true` | As [Memory layers](#memory-layers) and [Written pages](#written-pages) say | `CopyOnWrite`, `resume: false` |

**Restore staging.** Upstream restores the host paths its `config.json` saved, and `vm.restore` has no path override, so
the node stages the checkpoint for the new VM before it asks:

1. It creates `restore/` in the VM's delta directory, in the checkpoint's shard; a `restore/` already there refuses the
restore.

2. It hard-links every file of the checkpoint into it except `sandbox-manifest.json`, `config.json`, the root disk and the
drive files. It never copies: a memory file can be gigabytes. A file that cannot be linked fails the restore.

3. It rewrites `config.json` for this VM: `fs` becomes empty; `vsock.socket` becomes this VMM's own directory plus the vsock
socket's name; a desktop guest's framebuffer and pointer sockets move the same way, each pointer by its ID and kind, and a checkpoint and a VM that
disagree on them refuse the restore; `cpus.profile` becomes this node's
profile file, and a checkpoint and a node that disagree on having a profile refuse the restore (the VMM saves `"Host"`, or
no profile, where none applied, else `{"File": <path>}`; any other shape refuses); the tools drive's path
moves to the slot of the guest's boot; the root disk's path, `image_type`, `direct` and `backing_files` follow this node's
layout of the chain, after the saved engine is checked; each data drive moves the same way; each pmem device's `file`
moves to this node's file of its image (its decoded copy or the device that serves it), matched by its ID after its size
is checked and its writes are checked discarded, and a checkpoint whose pmem devices are not the VM's refuses the
restore; and the disk limit of the root and of each writable disk, and the egress limit of each NIC, are written whole.

4. It writes the file atomically and sends `vm.restore` with `source_url` naming `restore/`.

**Capture staging.** Upstream makes each file of a snapshot (`config.json`, `state.json`, and `memory-ranges` where no
layer is lent) with `create_new`, so the node can neither make it first nor link one in. The VMM makes them in `capture/`
of the VM's delta directory, the one directory its ruleset lets it make files in, on the checkpoint's filesystem: a
checkpoint on another filesystem, or a checkpoint directory no hold name derives from, refuses the capture before the
pause. The node lends `capture/`, emptied, to the VMM's account for the `vm.snapshot` alone and takes it back to user 0
before it moves anything; each file then moves into the checkpoint by a rename and only where it is regular, has one link
and is the VMM account's, else the capture fails and what moved is removed; each moved file becomes user 0's and anything
else the VMM made there is removed ([vmm/jail.md](jail.md#run-directory)).

Descriptor order: each NIC's queue, then the run table, then the N layers newest first, then the pagemap. The VMM answers 400
to a request that names an option with `resume: true` or with a mode its row refuses
([D-51](../decisions/register.md#deviations-from-sandbox-lab)); the guest runs only at the node's `vm.resume`.

## TAP MAC refused

**Problem.** The node hands each VMM its jail's TAP queue as a descriptor; the TUN driver checks no
capability for `SIOCSIFHWADDR` on an attached queue, so a compromised VMM could change the MAC of a
TAP the jail reuses for the next guest.

| Item | Specification |
|---|---|
| Seccomp | The VMM thread's filter no longer allows `ioctl(SIOCSIFHWADDR)`; threads it starts inherit the filter |
| Feature | `tap_mac_refused` |
| Test | A node test refuses a filter that names this or another TAP-changing ioctl |

## Local COW engine

| Item | Specification |
|---|---|
| API | `DiskConfig.image_type: "LocalCow"`; the disk config the node sends: `{"id": "rootfs", "path": ..., "readonly": false, "direct": false, "guest_block_size": 4096, "image_type": "LocalCow", "backing_files": true, "sparse": true}`. `readonly`, `direct=true` and disabled `io_uring` are refused: the delta's header chooses direct I/O. A read-only raw image is sent with `"sparse": false`: it takes no discard, and the VMM's probe of it would only warn. |
| Queues | One engine per queue over one shared image; ring depth 1 to 128; 128 pending slots per queue (a full set answers `WouldBlock`); requests above 64 MiB refused; a read marks its guest ranges dirty |
| Submission | Every drain of a virtqueue ends with a dispatch of the engine, even after an error, so accepted requests progress and data, flush and zero requests are admitted in guest order |
| Engine failure | A fatal engine (a failed sync, or a kernel that takes no submission any more) sets a failed flag. Its requests that the kernel never took fail; no completion is made up for one the kernel holds, whose buffers it may still use. The next pause's metadata sync fails "Local COW I/O failed", so the pause fails ([Pause failure](#pause-failure)) |
| Update | `PUT vm.local-cow-update {"id": "<drive>", "seal": true}` seals the writer where it is; `{"id": "<drive>", "switch": true, "path": "<child>"}` moves the drive to the child, sealing the writer first if it was written since its seal. Exactly one verb; no descriptor. `settle_ms` (at most and by default 30,000) bounds the drain of the drive's own requests; a request held for longer refuses the update, and the drive keeps its writer |
| Update barrier | The VMM thread puts the change in a slot shared by the drive's queues and wakes the parked workers; each engine joins (refused if it holds a request); the engine that completes the count applies the change; the others leave at their next wake. The manager waits at most 10 s for the join, then withdraws the change. |
| Running cut | A drive of a running guest is paused alone for the update with the block device's own pause: the VMM thread waits for its active requests for at most `settle_ms` (upstream's 30 s where the caller names none; the join after it up to 10 s), syncs metadata and parks its workers, serves the update, and always resumes the drive. The vCPUs never stop. A drain or a join that does not finish within its bound refuses the cut. |
| Descriptor | A drive answers `fd()` and its physical size from its current writer, so after a cut the lock and size name the new writer and the first writer's inode is freed |
| Device parents | The VMM thread may `ioctl(BLKROGET)`, `BLKGETDISKSEQ` and `BLKGETSIZE64` to check an immutable device parent, also when a cut opens a rebased child |
| Discard | Discard and write-zeroes are capped at 128 MiB (262144 sectors); a whole-disk trim never holds a queue's thread |
| Optimal I/O size | `DiskConfig.guest_optimal_io_size` (bytes) overrides the reported optimal I/O size; the node sets half the read-ahead it wants, so a guest kernel does not read ahead 8 MiB on a file-backed disk |
| Seccomp | VMM thread: `flock`, `fstatfs`, the identity ioctls |
| Settled pause | `PUT vm.pause-settled {"settle_ms": <ms>}` pauses a running VM whose drives make ready first: the workers of every drive take no new request, and the active ones of all have `settle_ms` together (at most 30,000) to end, with the vCPUs running. Where one is left the request fails, the drives serve what came meanwhile, and the vCPUs never stopped. Otherwise the VM pauses as by `vm.pause`, with no request to wait for. A VM that does not run is refused, and its drives stay as they are |
| Features | `local_cow_update`, `local_cow_settle_bound`, `pause_settled` (the engine itself is a build feature, not a listed string) |

The node cuts a running guest's disks with `local_cow.settle_wait_ms` (150) as the bound. One disk is cut with no stop of
the guest. Two are cut between one `vm.pause-settled`, which has the same bound, and one `vm.resume`, so that they are of
one moment ([node/disks/versions.md](../node/disks/versions.md)). A capture pauses with `vm.pause` and its 30 s: its
caller waits longer, and a refused capture costs more.

## No flush for the guest

**Problem.** Nothing on a node outlives a loss of its power: a host that lost it is cleaned whole. A flush of the guest
therefore reaches an engine that does nothing with it, and costs each sync of the guest one more trip through the queue.

| Item | Specification |
|---|---|
| API | `DiskConfig.no_guest_flush: true`: the drive offers neither `VIRTIO_BLK_F_FLUSH` nor the switch of the cache's mode (`VIRTIO_BLK_F_CONFIG_WCE`) |
| Writes | The drive completes a write as it is. Upstream syncs the image after each write of a guest that took no flush; that stays for a guest that was offered one and did not take it, as the protocol says |
| Restore | A guest keeps what its kernel acknowledged: a snapshot in which it took the flush goes on with it |
| Node | Sent for every disk of a Linux guest, read-only ones too, unless `vmm.cloud_hv.guest_flush` is `true` (default `false`). Windows, macOS and Android guests keep the flush. Firecracker offers none by default |
| In the guest | `/sys/block/vd*/queue/write_cache` reads `write through`; the kernel sends no flush |
| Feature | `no_guest_flush` |

## Written pages

| Change | Specification |
|---|---|
| A confined restore's pagemap | `PUT vm.restore` takes `pagemap: true` (requires `memory_restore_mode: CopyOnWrite`, `resume: false`) and the VMM's `/proc/<pid>/pagemap` as the **last** descriptor, opened by the node with `CAP_SYS_ADMIN` lowered. The VMM validates it on the VMM thread: map one anonymous page; its entry must have neither `PRESENT` (bit 63) nor `SWAPPED` (bit 62); write `0xA5`; its entry's `PRESENT |
| `PAGEMAP_SCAN` | The pagemap's private ranges come from `PAGEMAP_SCAN` (Linux 6.7), else from reading entries 131072 at a time; found ranges join over gaps of at most 8 pages, **none** when the memory is chained |
| Dirty log after a capture | `PUT vm.written-pages {"source": "dirty_log"}` with no descriptor: the VM must be paused and stays paused; shared memory and a VM with no copy-on-write or zero source are refused; all or nothing; from then on a layer capture takes each slot's KVM log ORed with the region bitmap taken and cleared atomically; pages outside the restore's saved ranges fail the capture ("the guest wrote pages outside the memory its restore saved"); any failure gives every taken page back |
| Cold private guest | `vm.snapshot` with `memory_layer_offset` and `memory_zero_base: true` lends two descriptors, the layer then the VMM's pagemap: the VMM installs a zero baseline over its private anonymous RAM and captures present and swapped pages but the zero page into the layer; the node then starts the dirty log. With `memory_skip_zero: true` (only with `memory_zero_base` at `memory_layer_offset` 0, else 400) the node asserts the layer is a new image whose holes read as zero; it sends it for an image only, never for a layer, whose hole means the page beneath. The capture then fails before it installs the baseline if the file holds data where the memory goes or cannot tell its holes (`SEEK_DATA`); it reads each page it would write once, in memory, up to its first byte that is not zero, and leaves a page that reads as zero a hole, such as one the guest wrote zeros to (a page the guest never touched maps the host's zero page on that read and allocates nothing); it writes each run of the other pages as before: direct, page-aligned, at most 16 MiB a write |
| Never clone | A whole capture of a guest restored copy-on-write writes all guest memory; no `FICLONERANGE`, no clone of the restore source; the seccomp rule for it is removed |
| Features | `cold_memory_layers`, `written_pages_from_dirty_log`, `memory_skip_zero` |

## Memory device restore

| Item | Specification |
|---|---|
| API | `vm.restore` takes `memory_chained: true` (requires `pagemap: true`) |
| Behavior | The memory file is sized with the block device size query, not `fstat`; a chained pagemap joins no gap between private pages, so a capture never faults remote pages while the guest is paused |
| Staging | The node stages the memory device read-only as `memory-ranges` in `restore/`: where it runs as user 0, a node of the device, user 0's and readable by the restoring VMM's own group alone (`0440`), where the ruleset lets the VMM ask its size; else a symbolic link to the device |
| Feature | `mapped_memory_chain` |

## Bounded direct memory writes

| Item | Specification |
|---|---|
| Behavior | A snapshot's memory file is opened `O_DIRECT`; each write of guest memory is at most 16 MiB; shared RAM keeps its sparse layout by walking the source's data extents; an unsupported or unaligned direct write fails the snapshot, never falls back to buffered |
| Feature | `direct_memory_snapshot` |

## Memory layers

| Item | Specification |
|---|---|
| Restore API | `vm.restore` takes `memory_layers: N` (requires copy-on-write, `resume: false`). Descriptor order: the upstream descriptors (net), the run table, the N layers **newest first**, then the pagemap. The count is checked before any descriptor is taken. The table is read on the HTTP thread from offset 0 ([node/memory/layers.md](../node/memory/layers.md#run-table)); its layer count must be N. |
| Capture API | `vm.snapshot` takes `memory_layer_offset: u64` with exactly one descriptor, the layer; without it, no descriptor may be lent |
| Restore mapping | In pieces ([node/memory/layers.md](../node/memory/layers.md#mapping)): find the holes first; plan pieces from the run table and the holes; map each in place with `MAP_FIXED |
| Capture | Requires a copy-on-write source whose ranges equal the snapshot's; requires `len(layer) >= offset + RAM`; writes each written page at `offset +` its file offset; never creates, truncates or resizes the layer |
| Virtio-mem | A snapshot saves each virtio-mem zone as one range, the whole region, so each page keeps one offset for the guest's life; copy-on-write restore accepts virtio-mem hotplug |
| Failure | A restore that left its layers unmapped deletes the VM ("a layered restore did not map its layers"); a capture that took no target answers "the capture wrote no memory layer" |
| Feature | `memory_layers` |

## Memory rounds

| Item | Specification |
|---|---|
| API | `PUT vm.memory-round {"verb": "take"}` with one descriptor (the set file) answers 200 with `[{"gpa": u64, "length": u64, "host": u64}]`: each saved range and the VMM's virtual address of it. `{"verb": "give_back"}` with one descriptor answers 204. `{"verb": "take", "memory_zero_base": true}` lends the set and the pagemap for a cold guest's first round. |
| State | Running or paused |
| Take | Start the dirty log on the first round; take and clear the log and the device bitmaps; on the first round add the pagemap's private ranges; fail if logged bytes fall outside the saved ranges; sort and merge runs; write the set |
| Set format | Pairs of (u64 LE offset in the memory file, u64 LE length) |
| Copy | The VMM copies no page; the node reads them from the VMM with `process_vm_readv` at `host + offset` |
| Journal | The node makes each set in the VM's journal, `<run dir>/rounds/NNNNNNNN.set` (`0700`, the node's alone; the VMM writes only the descriptor it is lent), so the sets outlive the rounds' own directories and an adoption finds them; a journal an adoption cannot read refuses it |
| Who takes rounds | A guest whose dirty log runs from a baseline: its boot's private memory (a zero baseline) or a copy-on-write source. Shared memory, or a guest restored by a copy, is captured whole and takes none |
| The stop after rounds | A held capture while sets are held is the rest of them, whatever form the node asked ([node/memory/capture.md](../node/memory/capture.md#the-stop-after-rounds)): before the pause the node makes `memory-ranges` in the checkpoint new and sparse at the saved memory's size; with the guest paused it takes the last set (`{"verb": "take"}`) and copies its pages into that file at their offsets through the page cache (the saved ranges must equal the file's size), then `vm.snapshot {memory_layer_offset: 0}` lends the file with no baseline and no `memory_skip_zero`, so the VMM adds only the pages its log took after the set. The manifest says form `diff` and the rounds taken before the stop; the node writes no owned runs beside the file, so the encode reads its data runs, the VMM's pages among them |
| Rollback | `resume_held` of a diff, with the guest still paused, writes the file's data runs (whole pages) into the journal as one more set and gives every held set back; a VM that cannot take them back does not run, and its checkpoint restores it. A failed capture after rounds gives the rounds back the same way (the diff's runs first where the snapshot was asked): no capture stands on them |
| Restore | A checkpoint whose memory is a diff restores only over its rounds' chain: a restore that maps the checkpoint's own file (an image of it, or the base of layers) is refused before a VMM is taken |
| Failure | A failure before the set is written gives the pages back; once written, the set is the only record, and the node must give it back on a later failure |
| Features | `memory_rounds`, `cold_memory_rounds` |

## vCPU cgroup

| Item | Specification |
|---|---|
| API | `PUT vm.vcpu-cgroup` with no body and exactly one descriptor: `cgroup.threads` of a threaded cgroup, open for writing; handled on the HTTP thread with no VM; a second loan answers 400 |
| Behavior | Each vCPU thread, after `sched_setaffinity` and before its seccomp filter and its first `KVM_RUN`, writes `0` to the descriptor. A failed move stops that vCPU before any guest instruction; the node treats the VM as failed and ends it. |
| Proof | None with a VM: a node offers resizable VMs where the binary lists the feature, the host kernel moves a thread by writing `0` (Linux 6.0), and a leaf of its tree takes a threaded child with the `cpu` controller ([vmm/host-qualification.md](host-qualification.md#feature-matrix)). A host where the move still fails fails that VM's boot, restore or resize, not the node |
| Feature | `vcpu_cgroup` |

## Rate limits

| Change | Specification |
|---|---|
| Transmit-only NIC limit | `NetConfig.tx_rate_limit_only: bool`: build only the transmit limiter; saved with the VM's config |
| Live limits | `PUT vm.rate-limit {"id": ..., "rate_limiter_config": {"bandwidth": {...}?, "ops": {...}?}}`: retune a disk's limiter group or a transmit-only NIC's limiters; `{}` frees the device; a bucket with size or refill time 0 is none; the VM config keeps the original limits, so a restore names the limits again |
| Feature | `rate_limit_update` |

## Pause failure

**Problem.** Upstream's pause stops the vCPUs, then the devices; if a later step fails, the vCPUs stay
stopped while the state says running, and the guest is frozen for good.

| Item | Specification |
|---|---|
| Behavior | If any step after the vCPUs stopped fails, resume the devices, then the vCPUs, log their failures, and answer the original error; the state stays running; the guest sees a stall |
| vCPU wait | A pause or a resume waits for each vCPU's paused word on a condition the vCPU's thread signals after each write of the word; each wait is bounded by 1 ms, after which the VMM reads the word again. Passing through the condition's mutex orders a signal after a waiter that read the old value, so no wake is lost. Measured (M-317): a resume's mean fell from 1.35 to 0.30 ms in a burst of 10 |
| Device workers | A device's pause waits on a barrier for every worker. It first waits until each worker left the device's last pause, and a worker that starts while its device is paused asks whether a pause awaits it. Without both, a pause asked right after a resume or an activation never returned where the host had not yet run a worker |
| A failed worker | A worker whose loop ended on an error (a TAP gone under the VMM, a corrupted queue) marks its device as needing a reset, serves no queue, and stays until the device is reset or dropped, answering each pause. A worker that returned left the barrier one short, so the next pause, and with it the thread that serves the VMM's API, never returned |

## Merged receive buffers

Measured (M-93), bulk transfer of one 1-vCPU guest, MiB/s each way: 170 before, 384 to 509 with the offloads, 489 to 564
with merging as well (Firecracker 558 to 688); at 50 guests 12.1, 16.9 to 20.2 and 19.2 to 20.1 (Firecracker 19.5 to 19.8).
A first form that took every chain back at each wake gave 436 to 571 MiB/s and was dropped.

| Item | Specification |
|---|---|
| Negotiation | A new net device offers `VIRTIO_NET_F_MRG_RXBUF`; a restored one takes its saved features |
| Receive | Keep parsed chains across wakes until they offer 65562 bytes (header, 64 KiB frame, link header); each chain must be device-writable descriptors only, of non-zero length, the first holding the vnet header (a bad chain is returned with length 0 and the device fails); `readv` the TAP into all pending buffers; distribute the bytes over chains in order, marking each dirty; write `num_buffers` (u16 LE at header offset 10) into the first chain; publish a frame's chains with one used-index store |
| Interrupts | The event-index rule `(new - used_event - 1) < (new - old)`, read after a full fence |

## macOS devices

macOS boots OpenCore on Cloud Hypervisor ([guest/macos.md](../guest/macos.md)). These changes make
its drivers work:

| Change | Specification |
|---|---|
| 64-bit BAR moved into the 32-bit window | macOS's PCI configurator moves each virtio device's 64-bit memory BAR below 4 GiB. A BAR move is served from whichever window (the segment's 32-bit allocator first, then the 64-bit one) holds the range: same window, move the range (align = length); different windows, allocate at the new address in the target window and only then free the old one. Either address outside both windows refuses the move and keeps the old range. Cloud Hypervisor's 32-bit device area on x86_64 starts at `0xC000_0000`, 640 MiB. Feature `pci_bar_window_move`. |
| Restore a BAR the guest moved | A restored virtio device's capability BAR (512 KiB) whose saved address lies wholly in the 32-bit window is allocated there; otherwise from the 64-bit window; alignment none on restore, 8 MiB for a new device; the region type stays 64-bit. Feature `pci_bar_window_restore`. |
| Queue enable before `FEATURES_OK` | A write of 1 to `queue_enable` (common config offset `0x1c`) before `FEATURES_OK` enables the queue; activation still waits for `DRIVER_OK` and uses the features acked then. Applies to every virtio-pci device. |
| Vsock for the macOS driver | Any read of the 8-byte config (`guest_cid`, little-endian) with `offset + len <= 8` is answered; an RX buffer chained to more descriptors is accepted, and only the first buffer after the header is used, the packet sized to it |
| Display | `VmConfig.display {id, pci_segment, pci_device_id, path, size}`: a bochs-display compatible PCI device, vendor:device `1234:1111`, revision 2, class `0x0380`, subsystem `1af4:1100`; BAR 0 the framebuffer (32-bit, prefetchable, `size` bytes, size-aligned), BAR 2 the registers (32-bit, 0x1000 bytes), both from the 32-bit allocator. DISPI registers at BAR 2 offset 0x500: 16 registers of 16 bits, aligned 2-byte accesses; index 0 reads `0xB0C5`, index `0xA` reads `size >> 16`; other indexes keep what is written; other offsets read 0. The framebuffer is `path`, an existing regular file of exactly `size` bytes (a power of two from 1 MiB to 256 MiB), mapped shared as a KVM memory slot: guest writes cost no exit, and the host reads the pixels from the file. A BAR 0 move remaps the slot. The snapshot holds the registers, never the pixels. Feature `display_framebuffer`. |
| Pointer input | `VmConfig.input [{id, kind: "Tablet" or "Mouse", socket}]`: a virtio-input device whose events the host sends to the datagram socket `socket`, which the device binds; a path that is taken refuses the VM. A datagram is 1 to 512 whole events of 8 bytes (type, code, value). A tablet reports `ABS_X` and `ABS_Y` (0 to 32767), the three buttons, `BTN_TOOL_FINGER` and `BTN_TOUCH`; a mouse `REL_X`, `REL_Y`, `REL_WHEEL` and the three buttons. While the guest has no free buffer the device reads no datagram, so a sender that does not wait finds the socket full. Feature `virtio_input`. |

A desktop guest has both, the tablet (`pointer0`) before the mouse (`pointer1`): their order fixes their PCI slots, so a checkpoint restores into the same two. The node's display and
pointer use is in [guest/desktop-services.md](../guest/desktop-services.md#screen-and-pointer).

## Memory read advice

| Item | Specification |
|---|---|
| API | `PUT vm.memory-read-advice {"advice": "random" |
| With no VM | The advice is kept. The next restore that maps its memory file advises every guest RAM region after mapping it (`MADV_RANDOM` or `MADV_NORMAL`), and each pmem device made later advises the file it maps as the guest memory was last advised, or as the kept advice says |
| With a VM | All guest RAM regions and every pmem device's mapping at once |
| Failure | A failed `madvise` fails the restore or the device; at run time 500 |
| Use | The node's rule of [node/memory/layers.md](../node/memory/layers.md#mapping): `random` before `vm.restore` while at least `vmm.cloud_hv.burst_restores_at` (10) restores of this driver are unanswered, this one included, and, for a memory that devices serve, at least 64 unanswered restores map each of its devices; `normal` 30 s after its guest answered and once the driver has left the burst, one VMM every 10 ms in answer order. A VMM that cannot be told keeps `random` for its life and is counted. 0 turns the advice off |
| Feature | `memory_read_advice` |

Measured (M-312): in a burst of 100 creates over 2 templates whose root images were not cached, create p50 61 against 497 ms
and the agent ready 27 against 307 ms after the load.

## Memory runs

| Item | Specification |
|---|---|
| API | `vm.restore` takes `memory_runs: [[offset, length], ...]`, the runs of the memory file that hold data, in bytes |
| Check | Runs are in order (each at or after the end of the one before), none empty, none past the file's size (`BLKGETSIZE64` for a device, the length for a file); runs that fail the check refuse the restore (500) |
| Holes | Outside the runs the file is holes; a restore told runs seeks nothing, one told none seeks with `SEEK_DATA` and `SEEK_HOLE` |
| No layers | With at least one hole of 2 MiB or more: map each file piece between two holes in place (`MAP_FIXED |
| Node | The shared rule of [node/memory/layers.md](../node/memory/layers.md#data-runs-of-the-base) |
| Feature | `restore_memory_runs` |

Measured (M-270): 1,000 restores of one template took 118 s of restore time in all against 501 s.

## Owned TAP queue

The node attaches each jail's TAP queue and sets its 12-byte virtio header and the checksum, TSO4, TSO6 and UFO offloads
before any VMM holds it, and keeps its own copy. With `net_queues_owned`, a device made from one queue pair sends no
`TUNGETIFF`, `TUNSETIFF`, `TUNSETVNETHDRSZ` or attach `TUNSETQUEUE`, only sets the descriptor non-blocking, and names the TAP
`fd:`, which no interface can be named. It sends `TUNSETOFFLOAD` only when its guest acks fewer than those four offloads, and
from then on sends every offload change of that device. A detach is always sent. A NIC added to a booting VM sends upstream's
commands. Each TUN command but a few takes the host's `rtnl`: before this change the restoring VMM threads of a burst of 1,000
slept 175 s of 278 s there (M-282). Feature `restore_owned_net_queues`.

## Clock at restore

With `clock_continues`, a restore sets the guest's saved kvm-clock without its wall-time flag (x86_64), so neither the clock
nor the TSC advances by the time the snapshot lay stored. The guest's profile asks for it: Linux, Android and macOS do. Their
agent sets the wall clock, from the restore seed ([contracts/guest-wire.md](../contracts/guest-wire.md#the-restore-seed)) or when the
macOS service is bound again. A Windows restore keeps the VMM's advance. A macOS guest needs it for its life: its kernel waits for
its other processors with a deadline about 32 s ahead, and a clock that jumped past one ends the guest in a panic. Evidence
(sandbox-lab): of 48 macOS guests resumed about 70 s after a capture in the middle of their login, 3 panicked with the advance, and
of 66 none without it; the median create from a startup checkpoint took 318 to 364 ms with it and 29 to 34 ms without. Without it, a
Linux guest woken hours later served no device for about 24 ms. Measured (M-313): in bursts of 1,000, the guest's setup took
8-10 ms against 137-167 ms and create p50 189-305 against 592-682 ms. Feature `restore_clock_continues`.

## VM ahead

`PUT vmm.create-vm-ahead {"nested": bool, "smt": bool}` (both required; unknown fields and a descriptor answer 400) makes a
VMM that has no VM create its KVM VM through the normal path and keep it; a VMM with a VM answers 500. The next boot or restore
whose properties are equal takes it; one with other properties creates its own, and the kept VM is closed. The node sends
`{"nested": false, "smt": false}` (its guests run no nested guest and one thread per core) to each VMM it starts for its stock,
after the socket answers and before the threads ahead; a failure ends that VMM, and the pool backs off. Cost (M-314): 24 KiB of
anonymous memory, 68 KiB of kernel memory and one descriptor a VMM, and 276 KiB of uncharged per-CPU memory on 240 CPUs; a
first burst's load mean fell from 168-181 ms to 55 ms. Feature `vm_ahead`.

## Threads ahead

`PUT vmm.threads-ahead {"vcpus", "block", "net", "net_ctl", "vsock", "rng", "balloon"}` (counts; a missing kind is 0; unknown
fields and a descriptor answer 400; a VMM with a VM answers 500) makes a VMM start threads that each install the seccomp filter
of its kind over the one it inherits and wait on a condition variable; the request answers 204 once every thread waits, and
fails where a thread's filter does not install. A device that would spawn a thread of a kind, and a vCPU of that index with no
CPU set and no core-scheduling cookie, takes a waiting thread instead and skips its own filter; the thread that hands over the
work names the thread (a failed name is ignored), and the work keeps the spawned thread's panic and error handling. A kind
with no waiting thread spawns its own. A Landlock ruleset the VMM applies ends every waiting thread. The node asks each stocked
VMM for the threads every guest has and for none that a guest's size or template decides: `vcpus 1`, `block` 1 (2 with a tools
drive), `net 1`, `net_ctl 1`, `vsock 1`, `rng 1`, and `balloon 1` where the launch has a free-page-reporting balloon: 8 for the
common Linux guest. Every thread keeps upstream's filter for its kind; a thread with only the VMM thread's filter would widen
each thread's calls. Cost (M-315): a pooled VMM holds 12 threads and about 0.41 MiB more; the filter installs of a burst of
1,000 fell from 311-339 s to 4.4 s. Feature `threads_ahead`.

## Interrupt routes at once

With `irq_routes_at_once`, a route change during the restore updates the VM's one MSI route table without telling KVM; after
the restore builds its devices, the VMM gives KVM the unmasked routes in one call, before any vCPU runs. KVM refusing the table
deletes the VM and answers 500. The VMM refuses the option with `resume: true` (400). Each route change otherwise waits for an
SRCU grace period, about 20 a restore: 7-15 s in all a burst before, 1.1 s after (M-315). Feature `restore_irq_routes_at_once`.

## Memory given back

On a host whose transparent huge pages are `always`, a discard of one part of a guest's 2 MiB page frees nothing until the host
runs short: the kernel unmaps the part and keeps the page whole. Before the balloon's `MADV_DONTNEED` of a range that holds a
part of such a page, `MADV_FREE` over the range has the kernel split it at once. A range of whole huge pages takes no such call, a
page that cannot be split stays whole, and shared memory still has its file punched. The process flag `--given-back-huge-pages`
leaves the pages whole; the node passes it where `machine.given_back_huge_pages` is set. No feature names it: nothing but the
time at which the memory leaves depends on it.

## Vsock resets that are owed

**Problem.** The device tells a restored guest of each connection of its snapshot by a reset. Upstream puts the resets into a queue of 256
packets and drops the rest without a word, so a guest with more connections kept the others open for ever.

| Item | Specification |
|---|---|
| Behavior | What is owed stands beside the queue, and the queue is filled again from it as the guest takes packets |
| State | None: no interface, no saved state and no feature string changes |
| Seccomp | None |
| Proof | The unit test of the patch restores a device with more connections than its queue holds |

## Build settings

The binary is built without the time-zone database features of its time library, so a VMM reads no
time-zone files at its start (logs are in UTC). Evidence (sandbox-lab): historical measurement of
start-to-API latency, p50 5.9 to 6.2 ms with the features against 3.97 to 4.01 ms without, on the
lab host. The capture writer of a Cloud Hypervisor guest stays inside the stop: about 90 µs of a
43 ms stop over 5 captures (historical measurement, lab host).
