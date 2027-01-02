# Firecracker changes

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | Every change AgentRun carries on upstream Firecracker, each specified by its API shape, state transition, descriptor ownership, queue barrier, seccomp needs, failure response, parameters and start-up proof |
| Owner area | vmm |
| Depends on | [vmm/README.md](README.md), [vmm/host-qualification.md](host-qualification.md#pinned-upstream-releases), [node/disks/operations.md](../node/disks/operations.md), [node/memory/capture.md](../node/memory/capture.md), [node/memory/layers.md](../node/memory/layers.md) |

## Rules for every change

- AgentRun carries each change as a patch on the pinned upstream tree
([vmm/host-qualification.md](host-qualification.md#pinned-upstream-releases)). A change's logic is in
new files; upstream files get only the lines that call it.

- The node detects each change by a start-up **proof** against the binary, never by its version
string. A required change whose proof fails refuses the node; an optional one's failure leaves the
node without the capability it enables.

- Every API error answers HTTP 400 `{"fault_message": ...}`; a payload too large answers 413; success
answers 204. A pre-boot-only action called after boot answers `OperationNotSupportedPostBoot`; a
post-boot action before boot `OperationNotSupportedPreBoot`.

- Descriptors travel as `SCM_RIGHTS` on the API request. The API thread keeps a passed descriptor with
`fcntl(F_DUPFD_CLOEXEC)`; the request's own copies close with the request.

- Firecracker installs its VMM-thread seccomp filter at the end of building a VM (boot or snapshot
load). Pre-boot actions, drive opening and memory mapping at load run unfiltered; runtime actions
run under the `vmm` filter; drive queues with `num_queues` run under the `blk_worker` filter. Two
threads hold their filters from the process's start: the thread the first vCPU runs on (`vcpu` filter)
and one block worker (`blk_worker` filter), made by [Threads made ahead](#threads-made-ahead) before any
filter is installed. Every node VMM starts with `--enable-pci --create-vm-ahead --threads-ahead`.

- The release profile aborts on panic.

- With the changes, the snapshot state format is 14.0. A loader accepts the same major and a minor no
greater than its own.

## Discard and write-zeroes

**Problem.** Upstream refuses `discard` on an `io_uring` drive, and offers no `WRITE_ZEROES`, so a
guest that zeroes a range writes its zeros as data through the delta.

| Item | Specification |
|---|---|
| API | `PUT /drives/{id}` accepts `{"io_engine": "Async", "discard": true}`. A drive with `discard` also offers `VIRTIO_BLK_F_WRITE_ZEROES`. |
| Config space | After the discard fields: `max_write_zeroes_sectors: u32` (equal to the discard limit), `max_write_zeroes_seg: u32 = 1`, `write_zeroes_may_unmap: u8 = 1`, 3 bytes unused |
| Request | `VIRTIO_BLK_T_WRITE_ZEROES` parses as `DISCARD`: one 16-byte segment (sector, sectors, flags); the `UNMAP` flag (value 1, the low bit) accepted, any other bit refused |
| Execution | A local delta drive records an owned zero ([node/disks/operations.md](../node/disks/operations.md#zero-and-discard)); a raw drive punches a hole (`FALLOC_FL_PUNCH_HOLE |
| Limits | A discard or write-zeroes request covers at most 128 MiB |
| Seccomp | None new: `fallocate` and `BLKDISCARD` are allowed |
| Failure | The request completes `IOERR`; a filesystem without hole punching answers `EOPNOTSUPP` to the guest |
| Proof | Configure a writable `Async` drive with `discard` at node start; refuse the node if the binary refuses it (capability `firecracker_discard`, default `on`) |

## Direct I/O

**Problem.** With the page cache in front of a host block device, a write the guest saw complete can
still wait for writeback, and a failed writeback is lost.

| Item | Specification |
|---|---|
| API | Process flag `--direct-io-block-devices` (no value): a process-wide policy, never persisted in snapshot state; the restoring process's flag decides |
| Behavior | At every drive open, a drive whose file is a block device is reopened by path with `O_DIRECT`, keeping its access mode. The reopen must be a block device of the same `st_rdev`, or the open fails `Replaced`. The logical block size comes from `BLKSSZGET`; buffer alignment is the larger of it and the page size. The guest's `blk_size` must be a non-zero multiple of the logical block size, checked at creation, at a drive update and at restore. |
| Descriptors | The buffered descriptor is closed and replaced by the `O_DIRECT` one |
| Bounce buffers | A misaligned guest buffer goes through a 2 MiB aligned bounce buffer. The async engine lends at most 7 to requests in flight; a larger request, or one with none free, transfers synchronously on the device thread through one more buffer, in 2 MiB pieces. A drive holds at most 8 buffers (16 MiB), allocated on first use. A bounced read that fails to copy answers `-EFAULT`. |
| Queue barrier | Before a ring is replaced or dropped, the device submits and waits until no submission is pending, at most 16 tries; if the wait fails, the buffers are leaked rather than freed while the kernel may use them |
| Seccomp | None new |
| Proof | Open a loop device as a drive and read `O_DIRECT` from the VMM's `/proc/<pid>/fdinfo` (capability `firecracker_direct_io`, default `on`) |

A local delta drive refuses an explicit direct I/O policy: its header decides its payload cache
([node/disks/format.md](../node/disks/format.md#header)). A benchmark-only flag `--direct-io-file <path>` selects one regular file for `O_DIRECT` (checked with `statx(STATX_DIOALIGN)` at start); the
node does not use it.

## Vsock reset on restore

**Problem.** Upstream sends `VIRTIO_VSOCK_EVENT_TRANSPORT_RESET` when it saves a VM, so every snapshot,
fork or publication closes every vsock connection of the source VM that runs on.

| Item | Specification |
|---|---|
| Behavior | The device sends no reset when it saves. A field `reset_on_activate`, not persisted, is set at restore to `activated && !pending_event_ack`. At activation the device sends the reset event before the vCPUs run; a send failure is logged. A snapshot taken while a reset still awaits its acknowledgement keeps that event and gets no second one. |
| State | Snapshot load and device activation; the snapshot format is unchanged |
| Proof | A guest's streams, to its agent and to a port, go on across two snapshots and a fork, and the fork's child begins with none (scenario `further.24-streams-over-checkpoints`) |

## Anonymous memory for holes

**Problem.** A first write to a hole of a memory file mapped privately reads a zero page into the page
cache and copies it, so every restore charges up to its size of zero pages. Measured (M-321): a startup snapshot of a 2 GiB guest
holds 95 MB of data and 2,052 MB of holes, and before the change the first restore of a snapshot that wrote 900 MiB was
charged 940 MB of zero pages. A remapped hole costs up to two mappings, so at most the 256 largest holes of at least 2 MiB
are remapped (the bounds are design goals); `MADV_NOHUGEPAGE` on holes made a first fill 14 to 18 % longer than huge
pages would, and is kept for density (M-58).

| Item | Specification |
|---|---|
| Behavior | The VMM takes the holes from the load's data runs ([Data runs of a load](#data-runs-of-a-load)) where the load names them, and otherwise seeks them with `lseek(SEEK_DATA/SEEK_HOLE)` over each region's range (`ENXIO`: the rest is a hole). A block device has no hole and is not sought. Holes are rounded inward to pages; those of at least 2 MiB are kept, at most 256, the largest first. Each is remapped `MAP_FIXED |
| Failure | A failed remap or advice fails the load |
| Scope | The `File` memory backend only. With or without layers the VMM maps the memory in pieces: it reserves the guest's memory, then maps each piece of the file between holes in place and each hole as anonymous memory, so no mapping of the file is split ([memory layers](#memory-layers)) |

## vCPU creation

Measured (M-322): without the limit, 3 of 300 and 10 of 400 restores of a burst failed `KVM_CREATE_VCPU` with `ENOMEM` on
the 128 KiB (order 5) table that IPI virtualization allocates; with it the table is one page.

| Change | Specification |
|---|---|
| vCPU IDs limited to the count | Before the first vCPU exists, an x86_64 VM enables `KVM_CAP_MAX_VCPU_ID` with its vCPU count, so KVM sizes its per-VM tables (with IPI virtualization, a contiguous 128 KiB table) for the VM, not for 16384 IDs. `EINVAL` (a kernel before 5.19) is accepted; any other error fails the boot or restore. |
| The error of a failed vCPU creation | A failed `KVM_CREATE_VCPU` (for example `ENOMEM` on a fragmented host) fails the start or restore request with 400; the process survives |

## TAP as an inherited descriptor

**Problem.** Every TUN ioctl but three takes the host-wide `rtnl` lock: attaching a TAP by name costs
four `rtnl` holds at start and one at exit (M-323, bounds from a shared host: 269 µs for the four, 426 µs for the exit with two
expedited grace periods).

| Item | Specification |
|---|---|
| API | In `PUT /network-interfaces` and in a load's `network_overrides`, `host_dev_name` of the form `fd:<N>` names inherited descriptor N (a real interface name cannot contain `:`) |
| Checks | N parses and is above 2; `fstat` gives a character device 10:200 (`/dev/net/tun`); N is not already taken in this process (a set that never shrinks) |
| Behavior | The device records `if_name = "fd:"` with no number, so a snapshot holds no descriptor number; a restore must name the descriptor again (a bare `fd:` is refused). No `TUNSETIFF`. `TUNSETVNETHDRSZ` is skipped when the size is 12; `TUNSETOFFLOAD` is skipped when the flags equal `TUN_F_CSUM |
| Descriptors | The device owns its copy and closes it when dropped. The jail keeps its own copy, so the VMM's exit detaches nothing. |
| Owner's duty | The jail opens the TAP with `IFF_TAP |
| Proof | Required (`firecracker_tap_queue`): a VM starts with an inherited TAP |

The node gives the first NIC's queue at descriptor 3, then one per NIC.

## Pmem size

**Problem.** `fstat` reports a block device as 0 bytes, so pmem over a block device is refused.

| Item | Specification |
|---|---|
| Behavior | A pmem backing file is sized by [Block device size](#block-device-size): `BLKGETSIZE64` for a block device, `lseek(SEEK_END)` for a regular file; an error fails the device, never panics |
| Proof | Boot four guests at once, each from the tools drive attached as a read-only pmem device over a loop device and mounted with DAX; each guest runs programs from it and ends, and each VMM exits cleanly (capabilities `firecracker_pmem_device` and `lower_dax`). A host whose KVM cannot serve a read-only pmem device's DAX mapping ends a VMM with an error, and the proof fails. One guest is not enough: whether a guest meets such an access depends on what the host has mapped before it, and an answer kept from a lucky guest would have the node lose tenants' guests |

## Cache maintenance on read-only memory

**Problem.** A guest that maps a page as executable invalidates the instruction cache for it (`IC IVAU`) on an aarch64
CPU without `CTR_EL0.DIC`. With DAX over a read-only pmem device this may be the guest's first access to the page. The
architecture reports the fault as a write, so KVM takes it for a write to a read-only slot, has no syndrome to decode
it by, and fails `KVM_RUN` with `ENOSYS`: upstream ends the VMM, and the guest is lost.

| Item | Specification |
|---|---|
| Behavior | An aarch64 VM enables `KVM_CAP_ARM_NISV_TO_USER` where KVM has it (Linux 5.5). At `KVM_EXIT_ARM_NISV` with the CM bit in the syndrome the vCPU thread moves the PC past the instruction and runs on. Any other access KVM cannot decode ends the vCPU with an error that names the address |
| Why it is safe | The guest cannot have written the page, so there is nothing to clean; KVM invalidates the instruction cache itself when it first maps a page as executable |
| Seccomp | The `vcpu` filter allows `KVM_SET_ONE_REG` on aarch64 |
| Cost | One exit to the VMM for each cache line of a page that stage 2 does not map yet; none on a CPU with `CTR_EL0.DIC`, whose guests issue no `IC IVAU` |
| Proof | None of its own: [Pmem size](#pmem-size)'s guests meet it |

Cloud Hypervisor maps a lower privately and writable, so KVM serves the same access as a write and the guest runs on;
each page it first reaches this way becomes a private copy of that VMM.

## vCPU threads in a prepared cgroup

**Problem.** A move of a thread into a cgroup by another process write-locks
`cgroup_threadgroup_rwsem`, which every fork and exit on the host takes. A thread that writes `0` to
`cgroup.threads` moves itself without that lock (Linux 6.0 or later). Measured (M-324, a bound from a shared host): eight threads moving
themselves at once took 24 to 107 us each and took the write lock no time.

| Item | Specification |
|---|---|
| API | Process flag `--vcpu-cgroup-fd <N>`: an inherited descriptor of a threaded cgroup's `cgroup.threads`, open for writing; checked at start with `fstatfs` (`CGROUP2_SUPER_MAGIC`) and `F_GETFL` not read-only, else exit. `PUT /vcpu-cgroup {"confine": true}` (unknown fields refused; `false` refused). |
| State | Pre-boot only, before boot or load; without the descriptor, 400 |
| Behavior | Each vCPU thread's first action on its VM, before its first `KVM_RUN`, is `write(fd, "0", 1)`. A thread spawned for its vCPU makes the write before it installs its filter; the thread made ahead for the first vCPU makes it under the `vcpu` filter it installed at the process's start |
| Failure | A failed move aborts the process: no guest instruction runs outside the cgroup |
| Descriptors | Never closed; the kernel checks the move against the credentials it was opened with |
| Seccomp | None new: the `vcpu` filter allows `write` |
| Proof | A VM of 2 vCPUs in a resizable process capped at one has both vCPU threads in the `vcpus` child and no other VMM thread there; a kernel worker KVM starts from a vCPU thread may share it (capability `firecracker_vcpu_resize`) |

## Dirty page rounds

**Problem.** A running migration copies memory in rounds while the guest runs; a round needs the set
of pages written since the round before, taken and cleared at one instant without a pause.

| Item | Specification |
|---|---|
| API | `PUT /dirty-pages/harvest` and `PUT /dirty-pages/restore`, body `{"bitmap_path": "<path>"}` (unknown fields refused) |
| State | Post-boot; running or paused; on the VMM thread under the VMM lock |
| Harvest | For each memory slot: `KVM_GET_DIRTY_LOG` (KVM's log, cleared by the read) joined with the device dirty record taken and cleared atomically word by word ([node/memory/capture.md](../node/memory/capture.md#the-device-dirty-record)). The result is written to the file whole, in place. |
| Restore | Reads the file whole and ORs each slot's bitmap back into the device record |
| File format | All integers little-endian, no checksum (a transient file in a directory only the node writes): magic `ARDIRTY1` (8 bytes); u64 page size (a power of two); u64 slot count (at most 4,096); then for each slot: u32 slot number, 4 zero bytes, u64 guest address, u64 size in bytes (a multiple of the page size), **u64 host address** (where the slot is mapped in the VMM's process, so a round's copy reads the pages with `process_vm_readv` at `host address + page × page size`), u64 word count (`ceil(pages/64)`), then that many u64 words, bit i of word w is page 64w+i. The file ends after its last slot: a decoder refuses a short file, a word count that does not match the size, non-zero padding and bytes after the last slot. Vectors: `vectors/vmm/dirty-set.valid.bin`. |
| Descriptors | For each request the node lends a fresh directory (mode 0711) holding the file `set`, pre-created for the VMM's account; the VMM opens it by path with `O_WRONLY |
| Failure | Refused without dirty tracking, without KVM, on a `KVM_GET_DIRTY_LOG` error, a missing or unknown slot, a page size mismatch, a format or I/O error: 400, the VM runs on. A failed file write first gives the set back to the device record, so no page leaves both records. |
| Caveat | A `KVM_GET_DIRTY_LOG` error on slot k drops the logs already read of slots before k; the node then treats the round as failed ([node/memory/capture.md](../node/memory/capture.md#when-rounds-stop)) |
| Proof | One harvest of a probe VM right after its start: the set decodes, covers the guest's memory and names a written page (capability `firecracker_rounds`). That a harvest keeps the log recording and that a paused VM's harvest holds its last window are properties of the binary and the kernel, shown by moving a guest by rounds and comparing each page ([decisions/open-questions-vmm-guest.md](../decisions/open-questions-vmm-guest.md#the-guest-of-the-rounds-proof)) |

## Written pages

### From pagemap

**Problem.** A slot with `KVM_MEM_LOG_DIRTY_PAGES` is mapped by KVM in 4 KiB pages, an exit per 4 KiB
first touched. In memory mapped privately from a file, every written page is an anonymous copy that
pagemap can find. Measured (M-57): a restore's wait for its agent 3.83 to 3.08 ms, a restore inside the node 8.20 to
7.47 ms, EPT violations 1,779 to 1,175; reading the whole pagemap inside the pause was rejected at 1.1 to 1.4 ms a GiB.

| Item | Specification |
|---|---|
| API | `PUT /written-pages {"source": "pagemap"}` with exactly one descriptor: the VMM's `/proc/<pid>/pagemap`, opened by the node with `CAP_SYS_ADMIN` lowered (so it shows no page frame number) |
| State | Pre-boot only, before load or boot |
| Arming | The VMM maps two private anonymous pages, writes the first, reads the second, and scans: exactly page 0 must be found (this proves `PAGEMAP_SCAN` and that the descriptor is this process's). Then it keeps the descriptor for its life. |
| Source states | `dirty_log`, `pagemap`, `pagemap_then_log`. While `pagemap`, slots are registered without the log flag, and a dirty bitmap read answers the scan of the slot. The VM must load with dirty tracking on. |
| Scan | `PAGEMAP_SCAN` with category inverted and mask `PAGE_IS_FILE |
| First harvest | Compare-and-swap `pagemap` to `pagemap_then_log`, register each slot again with the log flag, then scan and join the pages into the set; a scan failure after the switch puts the VM back on pagemap |
| Seccomp | `vmm` filter: `ioctl(PAGEMAP_SCAN)`; API filter: `fcntl(F_DUPFD_CLOEXEC)` |
| Proof | The rounds proof with pagemap (capability `firecracker_pagemap`, Linux 6.7 or later) |

### Start the dirty log while paused

| Item | Specification |
|---|---|
| API | `PUT /written-pages {"source": "dirty_log"}` with no descriptor |
| State | Post-boot; the VM must be paused |
| Behavior | Switch every slot to the log with no scan. A VM already on the log is left as it is. All or nothing: if KVM refuses a slot, the slots switched before it go back. |
| Seccomp | None new |

## The VM the node describes

**Boot.** The node sends, in order, and any failure stops the process and removes its run directory (`not_applied`):

1. `PUT /machine-config`: the boot's `vcpus_max` and memory, `smt: false`, `track_dirty_pages` (the node's dirty mode, or
true for a layered memory).

2. `PUT /vcpu-cgroup` for a resizable VM ([vCPU threads in a prepared cgroup](#vcpu-threads-in-a-prepared-cgroup)).
The `vcpus` child already holds its `cpu.max` for the VM's size, written at the claim, on a boot and on a restore
([jail.md](jail.md#cgroups)).

3. `PUT /cpu-config` with the pinned CPU template, the catalog file's body as it was written, where a catalog is
qualified ([vmm/jail.md](jail.md#cpu-templates)).

4. `PUT /hotplug/memory` for a VM whose memory grows: its region, `mem_max_mib` less its memory, in blocks of 2 MiB and
slots of 128 MiB.

5. `PUT /boot-source`: the guest kernel the profile pins, and the command line of
[guest/boot-contract.md](../guest/boot-contract.md).

6. `PUT /drives/d<n>` for each drive, with its rate limiter where the sandbox has a disk limit
([Guest disk read-ahead](#guest-disk-read-ahead) gives each drive's block size and topology).

7. `PUT /pmem/lower` and `PUT /pmem/layer_<i>` for pmem images ([Pmem size](#pmem-size)).

8. `PUT /vsock` with guest CID 3 and `vsock.sock` in the run directory.

9. `PUT /network-interfaces/eth<n>` with the inherited TAP ([TAP as an inherited descriptor](#tap-as-an-inherited-descriptor))
and its egress limiter.

10. `PUT /balloon` with `amount_mib` 0, `deflate_on_oom` true, free page reporting and free page hinting on, and
`stats_polling_interval_s` 0.

11. `InstanceStart`.

**Restore.** The node sends, in order: `PUT /vcpu-cgroup` for a resizable VM; `PUT /written-pages` with the VMM's pagemap
for a VM that takes its written pages from pagemap ([Written pages](#written-pages)); `PUT /memory-layers` for a layered
memory ([Memory layers](#memory-layers)); `PUT /memory-read-advice` where the restore reads a page at a time
([Memory read advice](#memory-read-advice)); `PUT /snapshot/load` with `resume_vm: false`, the memory backend (`Uffd` for
a pager, by the link `restore.pager` of its socket in the run directory; `File` for an image, a layered memory's base or a device), `track_dirty_pages` as at boot, `huge_pages: "None"`
whatever the snapshot recorded, `vsock_override.uds_path` naming this VM's socket, and `network_overrides` naming each
interface's inherited TAP as `fd:<n>`; then `PATCH /drives/<id>` and `PATCH /network-interfaces/<id>` writing every limiter
whole, before the vCPUs run (none where neither the snapshot nor the sandbox has a disk or egress bucket,
[jail.md](jail.md)); then `PATCH /vm` `Resumed` when the node resumes the guest.

**Restored paths.** Firecracker opens a restored drive at the path its state saved. Every VMM runs with its run directory
`vms/<id>` as its working directory, and the node names the tools, root, lower and writable data drives by bare file name,
relative to it, so a restored state's saved names resolve to the new VM's own links. A read-only extra disk, which is the
node's, keeps its absolute path. A restore hard-links the snapshot's state file as `restore.vmstate`, and a memory image that is not layered as
`restore.memory`, into the VM's delta directory (an existing name removed first), names each to the VMM by its whole path,
makes them readable by the VMMs' group, and removes the links once `/snapshot/load` answers; the VM's delta root is chosen
so that these links stay in one filesystem ([node/disks/roots.md](../node/disks/roots.md#where-each-thing-goes)), and nothing
is linked into the run directory, which is on the system directory's filesystem. A link across filesystems fails with the
reason "is not on the filesystem of the VM's delta directory: the VM is not laid out in its checkpoint's shard".

**Other calls.** A pause is `PATCH /vm {state: Paused}` (35 s; on an error `GET /` must read Paused, Running answers
`still_running`, anything else is indeterminate); a resume `PATCH /vm {state: Resumed}`.

**Capture outputs.** The VMM opens each output of a capture as an existing file, so the node makes the state file, and the
memory file where no layer is lent, empty in the checkpoint (`0600`), gives each to the VMM's account, lends `capture/` of
the VM's delta directory to that account and hard-links each in; `PUT /snapshot/create` names them there by their whole
paths. When the request answers, whatever it answers, the node takes `capture/` back to user 0, removes the links and gives
each file back to user 0 ([jail.md](jail.md#run-directory)). The delta directory is in the checkpoint's shard; a checkpoint on
another filesystem, or a VM with no delta directory, refuses the capture before anything stops (`not_applied`).

A capture that resumes: give back the
rounds (`PUT /dirty-pages/restore`) where rounds were taken and the capture is not held; raise `memory.max` by the guest's memory
for buffered writes; pause; take the last round's set (`PUT /dirty-pages/harvest`) where rounds ran; `PUT /snapshot/create {snapshot_type: Diff, snapshot_path, mem_file_path, sync_snapshot_files: false, mem_file_offset?, mem_file_direct?, mem_file_skip_zero?}` (`mem_file_skip_zero` only for an image) (timeout
the larger of 120 s and the memory at 64 MiB/s; a full dump is always refused); read the given-back pages from
`/proc/<pid>/maps` (a page the VMM maps from the base or from a layer its restore lent is not given back, and a VM whose lent
layers the driver does not know, one it adopted, gives none back); `PATCH /drives/<id>` sealing each writable drive, then naming its child where the guest runs on;
`PUT /written-pages {source: dirty_log}` where it applies; resume (a capture that ends or holds stays paused: the node ends the VM, or runs it again off its seals); restore `memory.max`. A resize
raises `memory.max`, writes `cpu.max` and the weight, `PATCH /hotplug/memory {requested_size_mib}` (the size less the boot
memory), polls `GET /hotplug/memory` for `plugged_size_mib` every 5 ms, waits out a shrink, patches the limiters and lowers
`memory.max`. Firecracker hot-plugs no filesystem (`unsupported`). An end is `SIGKILL` answered at once; a kill waits at most
2 s on the pidfd, retires the leaf and removes `vms/<id>` in every root; the last 8 KiB of log of a VMM that exited other than
by the driver's own `SIGKILL` is reported first.

### Memory layout

Firecracker's state file is opaque, so the node derives a guest's regions itself. On x86_64 memory runs from 0 to the 32-bit
MMIO hole `[3 GiB, 4 GiB)`, resumes at 4 GiB, and splits again at the 64-bit MMIO range `[256 GiB, 512 GiB)`; the regions are
concatenated in that order in the memory file. The hot-plug region is placed at 512 GiB where the boot memory ends at or below
256 GiB; otherwise no layout is derived, and the checkpoint has no memory description and cannot be paged or published as a
chain. The image is the memory ceiling (boot memory and the growth region; unplugged slots are holes). On aarch64 one region
at 0, only up to 3 GiB. A description is produced only where the regions' lengths sum to the memory size and the page size
divides it. Cloud Hypervisor reads its regions from its own `memory-ranges` file.

## Guest disk read-ahead

Every drive, a read-only one included, sets `blk_size` 4,096 and a topology of `physical_block_exp` 0,
`alignment_offset` 0, `min_io_size` 0 and `opt_io_size` `(vmm.firecracker.guest_disk_read_ahead_kib << 9) / 4096`
blocks, which is half the read-ahead: 128 blocks at the default 1,024 KiB. The node refuses a setting that is not a
multiple of 8 from 128 to 8,192. A drive that named a topology alone would tell the guest 512-byte blocks. The guest's
read-ahead follows the optimal I/O size, so this bounds how much page cache a guest fills around a scattered read. Evidence
(sandbox-lab): historical measurement on Cloud Hypervisor, M-84, with the same rule.

## Local COW engine

The engine of [node/disks/operations.md](../node/disks/operations.md) is a library that Firecracker
links behind a default build feature.

| Item | Specification |
|---|---|
| API | `io_engine: "LocalCow"` on `PUT /drives/{id}`; the snapshot state saves the engine. The drive is opened by path (a symlink to the writer); opening from a descriptor is refused. The logical size comes from the delta header. |
| Requests | read, write, flush, discard and write-zeroes map to the engine's operations; guest memory is retained per request (up to 64 MiB); a read marks its pages in the device dirty record |
| Multi-segment | A drive offers `VIRTIO_BLK_F_SEG_MAX` with `seg_max = queue_size - 2` (254); every data descriptor between the header and the status becomes a segment with the right direction flag; a restore derives `seg_max` from the saved features |
| Indirect descriptors | A drive offers `VIRTIO_RING_F_INDIRECT_DESC`. An indirect head must have no `NEXT`, a non-zero length that is a multiple of 16 and at most `queue_size` entries, a 16-aligned address, and lie in one guest memory region; a nested indirect flag inside a table is refused |
| Queues | `num_queues` on a writable delta drive: one per vCPU up to `vmm.firecracker.disk_queues` (4), each on a worker thread, all over one shared image. A guest of one vCPU names no `num_queues` and keeps its one queue on the VMM's thread; a read-only drive (the tools drive among them) keeps one queue; a restore keeps its snapshot's queues. Measured (M-82): 4 KiB random overwrites, 4 workers at QD32, 470,388 and 465,999 IOPS with 4 queues against 204,640 and 201,577 with one (2 and 8 were not compared; 4 is the owner's bound) |
| Seal | `PATCH /drives/{id}` with the path of the drive's writer itself (same `st_dev`, `st_ino`) seals the writer in the engine ([node/disks/chains.md](../node/disks/chains.md#seal-of-a-paused-disk)) |
| Switch | `PATCH /drives/{id}` with the path of a child delta made over the writer moves the drive to it; the drive keeps its configured path and identity. The child must be an unsealed delta over the writer, of the same size, with no data, with a direct descriptor exactly when its payload is direct. |
| Running cut | A drive update first settles the drive: drain completions for at most 150 ms, then publish them to the used ring; then seal the writer and serve the child in one call, without pausing the guest. New requests wait in the available ring. A request still held refuses the update, and the drive keeps its writer. A seal of the writer where it is, asked by the drive's own path, waits up to 10 s: its guest is paused, so a slow disk delays the capture and does not fail it |
| Sealed writer | A drive takes no request from the available ring while its writer is sealed: a write would fail, and the node gives the drive another writer before the guest runs on. The switch serves what waited |
| Multi-queue update | The VMM has every worker settle its queue and pause, all at once, so the bound is the drive's and not each queue's; it hands the update to each in turn, the last engine to join applies it, then resumes every worker; a held request on any engine refuses the update |
| Cross-engine restore | A drive saved as `LocalCow` whose path is now a block device restores on the raw async engine; a writable drive saved raw whose path is a regular file with a valid delta header restores on `LocalCow`; any other drive restores on its saved engine. A writable drive whose file cannot be read, is a damaged delta or is a sealed one is refused, and so is its boot and its capture: on the raw engine the guest would write over the delta, and a capture would leave the disk out. The guest negotiated `SEG_MAX` and indirect descriptors with the LocalCow drive, so the raw async engine takes a request of several segments in one submission: an `IORING_OP_READV`/`IORING_OP_WRITEV` straight through guest memory where `O_DIRECT` can take every segment (the ring allows both opcodes, so no seccomp rule changes); else one lent bounce buffer, filled or copied segment by segment; else, where no buffer holds the request, the transfer on the VMM thread. A read marks each segment it wrote dirty |
| Descriptors | The writer is opened read-write and locked `flock(LOCK_EX |
| Seccomp | `vmm` and `blk_worker` filters: `flock`, `ioctl` with `BLKROGET`, `BLKGETSIZE64`, `BLKGETDISKSEQ`, and no sleep: the engine waits for another queue's blocks with a timeout on its ring. `blk_worker` alone: `fcntl(F_DUPFD_CLOEXEC)` and `statx`, for the child a cut opens on a worker. A unit test of the engine checks that both filters keep each call it makes after the filter is on |
| Submission | The adapter admits a drain's requests in guest order (admission retains buffers and issues no I/O) and submits once at the end of the virtqueue's drain. What ended at once (cached blocks, zeros, a flush) goes to the guest with that drain, under one interrupt; the rest wakes the thread through the engine's eventfd. A drive of one queue so never holds the VMM's thread for a disk. With all 128 slots held the next request stays in the available ring and counts as throttled; the next completion takes it, with no kick of the guest's. A read goes to the kernel's worker pool only on an `EAGAIN` reissue. Measured (M-86): submissions an enter at random reads QD32 1.00 to 53.61, random reads at QD32 10 to 15 % faster; forcing reads to the worker pool cut Cloud Hypervisor's random reads at QD1 from 212-213 to 163-164 MiB/s and doubled the VMM's CPU on sequential reads |
| Evidence | 254 segments raised the guest's mean request from 4.0 to 128 KiB at QD1 (M-81); indirect descriptors doubled 128 KiB sequential reads at QD32, 20,303 to 44,842 IOPS (M-91; before, a 128 KiB request took up to 34 of 256 ring entries); the engine adds about 269 KiB of proportional memory a VM over raw, 3 descriptors and no thread (M-87) |
| Snapshot | Saving a multi-queue or indirect drive moved the state format's minor; the format is 14.0 with every change |

## Memory layers

**Problem.** A restore that maps a checkpoint's own memory file reads template pages into that file's
page cache, so every VM holds its own copy. With the template's file as the base and only written
pages in layers, every VM over one template shares one page cache.

| Item | Specification |
|---|---|
| API | `PUT /memory-layers {"layers": N}` with exactly N + 1 descriptors: the run table first, then layers 1..N in the table's order. The table is read and checked on the API thread from offset 0 ([node/memory/layers.md](../node/memory/layers.md#run-table)); its layer count must equal N. |
| State | Pre-boot only; a second request replaces the first; the next `PUT /snapshot/load` takes the layers whether it succeeds or not; any memory backend but `File` is refused |
| Descriptors | Layers are duplicated close-on-exec and held until the load, then dropped; the mappings keep the files. A layer is a regular file (a memory delta, mapped at its payload offsets) or a block device (a part device). |
| Mapping | In pieces: reserve the guest's memory, then map each piece of the base between holes and runs, each hole and zero run as anonymous memory, and each layer run from its layer, all `MAP_FIXED` in place ([node/memory/layers.md](../node/memory/layers.md#mapping)) |
| Seccomp | None: the mappings happen at load, before the filter |
| Failure | A table that does not parse, a count mismatch, a run past the file, or a mapping failure fails the request or the load |

## Diff snapshot into a layer

| Item | Specification |
|---|---|
| API | `PUT /snapshot/create` takes `mem_file_offset: u64` (optional), `mem_file_direct: bool` and `mem_file_skip_zero: bool` (each default false) |
| Behavior | Only `snapshot_type: "Diff"`. The VMM opens the existing memory file write-only, never creating, truncating or resizing it; its length must be at least `offset + memory size`, else 400. It writes each dirty page at `offset + its file offset`, skipping clean ranges and unplugged slots by seeking. With `mem_file_direct`, the file is opened `O_DIRECT`. With `mem_file_skip_zero` (the caller asserts the file is new, so its holes read as zero) it reads each named page once, in memory, up to its first byte that is not zero, and leaves a page that reads as zero a hole: a page the guest gave back (the shed's hinting discarded it) maps the host's zero page on that read and allocates nothing. The driver asks it only for an image, never for a diff or a layer, whose hole means the page beneath. Each write is at most 16 MiB. It syncs only with `sync_snapshot_files`, which the node never sets. |
| State | The VM must be paused, as upstream requires |
| Failure | On success the device record is reset; on failure KVM's bitmap is stored back into the device record. The memory file is written after the state file, so a failed memory write leaves the state file written. |

## TSC rate

**Problem.** A host without `KVM_CAP_TSC_CONTROL` (a PVM host) cannot scale the TSC; a restore whose
frequency differs beyond 250 ppm called `KVM_SET_TSC_KHZ` and failed.

| Item | Specification |
|---|---|
| Behavior | Scale only where scaling is required and `KVM_CHECK_EXTENSION(KVM_CAP_TSC_CONTROL)` answers yes; otherwise warn once and keep the host's rate. The guest keeps time through kvm-clock. |

## No in-kernel PIT

**Problem.** `KVM_CREATE_PIT2` starts a kernel thread per VM and is among the slowest restore ioctls;
guests on kvm-clock and the LAPIC timer use no PIT. Measured (M-89): it cost 1.48 to 2.39 ms on average over 4,215 VMs;
without it a snapshot load's p50 fell 2.29 ms (median of five interleaved pairs) and a create's p99 7.9 ms.

| Item | Specification |
|---|---|
| Behavior | An x86_64 VM creates only the irqchip. The VM state holds no PIT state. The default capabilities drop `KVM_CAP_PIT2` and `KVM_CAP_PIT_STATE2`. |
| Seccomp | The `KVM_GET_PIT2` rule leaves the `vmm` filter |
| Format | The snapshot state major moves to 14 |
| Guest kernel | The guest command line keeps no PIT-dependent clock source ([guest/boot-contract.md](../guest/boot-contract.md#kernel-command-line)) |

## Memory read advice

**Problem.** Read-ahead around scattered first-touch faults multiplies disk reads in a restore burst, while a guest
restored alone is 50 to 80 % slower reading a page at a time. Measured (M-53): restore p50 reading around each fault
against a page at a time, 2 at once 73 against 138 ms, **10 at once 156 against 158 ms (the arms meet: the default of
`burst_restores_at`)**, 100 at once 995 against 204 ms, 1,000 at once 10.4 to 11.6 s against 2.9 to 3.2 s.

| Item | Specification |
|---|---|
| API | `PUT /memory-read-advice {"advice": "random" |
| Before a load | The advice is armed and taken by the next `File` load, which calls `madvise(MADV_RANDOM |
| At runtime | Running or paused: advise all guest memory and every pmem device's file at once |
| Failure | A failed advice fails the load; at runtime 400 |
| Use | The node's rule is [node/memory/layers.md](../node/memory/layers.md#the-memory-device-as-a-source): `random` while at least `burst_restores_at` restores of the driver are unanswered (and, for a memory that devices serve, at least 64 unanswered restores map each of its devices), `normal` 30 s after the guest answered and once the driver has left the burst, one VMM told every 10 ms (capability `firecracker_read_advice`; `burst_restores_at` 0 turns it off) |

## VM created ahead

**Problem.** Creating a KVM VM registers its MMU notifier, and the kernel then takes every lock of the
process's mappings under one host-wide mutex. A VM created after the memory file is mapped waits for that
file's lock while it holds the mutex, and a pooled process that creates its VM on the request's path does
that work inside the start. Measured (M-305): 1,000 VM creates in the first 15 s of a burst over 20
templates took 22.4 s in all, 24 of them 256 ms to 1 s.

| Item | Specification |
|---|---|
| API | Process flag `--create-vm-ahead` (no value) |
| Behavior | The process creates its KVM VM as it starts, with no capability modifier, before the API serves a request; on x86_64 it also creates the in-kernel interrupt controllers (no PIT). A restore first makes sure a VM with its snapshot's capability modifiers is kept, replacing a kept VM of other modifiers, and only then maps its memory. A boot or a restore takes the kept VM where the modifiers are equal and creates its own otherwise. The build creates the interrupt controllers only where the VM has none (`KVM_GET_IRQCHIP` of the master PIC answers) |
| Descriptors | One process-wide slot owns the `/dev/kvm` and VM descriptors until the build takes them |
| Order | The VM exists before any guest-memory mapping of the restore |
| Failure | A VM or controller that cannot be created ahead is left to the build, which reports the upstream error; the process does not exit |
| Seccomp | None: before the VMM filter |
| Proof | Required (`firecracker_vm_ahead`): the binary's `--help` names the flag, checked before any proof starts a VMM |
| Cost | About 69 KB of kernel memory per waiting process (M-306). A process with a VM exits only after the kernel tears the VM down: 500 killed one by one took 13 ms each at the median, 2,000 killed together 0.36 s (M-306), so a pool that ends several units sends each its `SIGKILL` before it reaps any |

## Threads made ahead

**Problem.** Each seccomp install builds a program and takes per-CPU memory under one host-wide mutex; a
restore of a 2-vCPU guest with a two-queue root drive installed five filters on its path.

| Item | Specification |
|---|---|
| API | Process flag `--threads-ahead` (no value); a thread that does not start exits the process at start |
| Behavior | As the process starts, after the VM made ahead and before any filter is installed, it starts the first vCPU's thread, which registers the vCPU kick signal handler, and one block worker's thread, which creates its epoll. Each then installs the filter of its kind and waits on a condition variable; the process answers no request until both filters stand. The first vCPU and the first block worker take the waiting thread and hand it their work; every other vCPU and worker spawns its own. A thread nobody takes waits until the process ends. The worker made ahead keeps the thread name it started with, because its filter forbids renaming itself |
| Order | Both threads start before any filter exists in the process, so neither inherits one and each carries only its kind's |
| Failure | A thread whose step or filter fails ends the process at start |
| Seccomp | No rule changes; the VMM thread's filter is installed after the build as before |
| Proof | Required (`firecracker_threads_ahead`): `--help` names the flag |
| Cost | 2 threads and about 97 KB of kernel memory per waiting process (M-306). Measured (M-307): all seccomp calls of a burst of 1,000 restores took 6.6 s and 1.1 s against 10.4 s and 4.3 s; the creates' p50 stayed within burst-to-burst noise |

## Restore order of KVM requests

**Problem.** On Linux 6.18 and later each registration on a VM's I/O bus frees the old bus after an SRCU
grace period the kernel does not hurry, and the next change of the VM's memory slots waits one to three host
ticks behind it: the four registrations of the interrupt controllers held the first vCPU 2.0 to 2.8 ms, and
three pmem slots waited 0.3, 2.9 and 2.9 ms behind earlier ioeventfds.

| Item | Specification |
|---|---|
| Behavior | The interrupt controllers come with the VM made ahead ([VM created ahead](#vm-created-ahead)). A restore registers every memory slot (guest memory, then each pmem device) before any ioeventfd: while the restore brings its devices back, the VMM keeps each MMIO ioeventfd a PCI transport asks for (a duplicate of its eventfd) and registers them all, in request order, after the last device; the duplicates close once registered. Outside a restore (boot, hotplug) each registers at once |
| Order | No vCPU runs before the restore ends, so no guest write to a notify address is lost |
| Failure | A registration error fails the restore; a failed restore drops what it kept |
| Seccomp | None (before the filter) |
| Scope | x86_64 hosts whose kernel delays the I/O bus grace period; harmless elsewhere. The change leaves the series when the host kernel expedites that grace period |

Measured (M-308): a restore's grace periods took 10 to 30 µs each; a load's mean 5.6 ms against 15.2 ms in a
burst of 10 and 20.6 against 30.2 ms in a burst of 1,000 of one template; create p50 at 10 at once 19 against 30 ms.

## Block device size

The VMM sizes a file that backs guest memory, a pmem device or a drive with `BLKGETSIZE64` where `fstat`
reports a block device, and with `lseek(SEEK_END)` otherwise; a load seeks no data and no hole of a block
device. A seek of a block device takes its inode lock exclusively, behind every buffered read of the device:
guests of one checkpoint map one memory device that the remote process prefaults, and in a burst of 1,000 the
first 240 VMMs waited up to 17 s in all, 70 ms each. An `ioctl` error fails the load or the device. Seccomp:
none new (the ioctl is already allowed on the VMM thread, and the size query runs before the filter at load).

## Data runs of a load

| Item | Specification |
|---|---|
| API | `PUT /snapshot/load` takes `mem_runs`: an array of `[offset, length]` pairs of u64 bytes, in order. Outside the runs the file is holes |
| Check | Each run has a non-zero length, starts at or after the end of the run before it, and ends within the file's size, taken as [Block device size](#block-device-size) says; otherwise the load fails 400 and the process exits, as after every failed restore. An empty array means the file is all holes. Absent, the load seeks |
| Ownership | The runs belong to the one load request that names them: a load that fails before it maps leaves nothing for a later load of the process |
| Node | The node's rule is [node/memory/layers.md](../node/memory/layers.md#data-runs-of-the-base); a pager's restore names no runs |
| Proof | Required (`firecracker_memory_runs`): a VMM asked to load a missing state file with `mem_runs: []` refuses the file, not the field |

Measured (M-269): 9,000 VMM seeks against 96,000 in three bursts of 1,000 creates of one template, and a load
median of 24-46 ms against 27-593 ms.

## Memory given back

**Problem.** On a host whose transparent huge pages are `always`, a guest's anonymous memory comes in pages of 2 MiB, and
what the balloon gives back of one part of such a page frees nothing until the host runs short: the kernel unmaps the part
and keeps the page whole.

| Item | Specification |
|---|---|
| API | Process flag `--given-back-huge-pages` (no value) leaves the huge pages to the host. The node passes it where `machine.given_back_huge_pages` is set |
| Behavior | A booted guest: before the `MADV_DONTNEED` of a range that holds a part of a 2 MiB page, `MADV_FREE` over it has the kernel split the page at once. A range of whole huge pages takes no such call. A restored guest: what it gives back is mapped anew without its file, and the new mapping takes `MADV_NOHUGEPAGE`, as the file's holes do at the load |
| Failure | None fails a request: a page that the kernel cannot split stays whole, and a refused advice is logged once |
| Persistence | The choice is the process's, in no snapshot and in no answer |
| Proof | None: the memory leaves later without it, and nothing else depends on it |
| Cost | The first fill of memory that was given back faults a page at a time. Evidence (sandbox-lab): 256 MiB take 75 ms and not 24 |

## Vsock descriptors in the VMM's event loop

**Problem.** The upstream vsock backend keeps its own epoll nested in the VMM's event loop, and each add into a
watched epoll takes one host-wide mutex: one a stream, a connection and a round of data, 2,766 adds a second
for 16 echoing connections.

| Item | Specification |
|---|---|
| Behavior | The vsock backend owns no epoll. It notes each descriptor whose wanted events changed, and the device brings the VMM's event loop to what the backend wants: removals first, then one add or modify per difference, an equal one making no call. The loop watches the descriptor itself and no copy of it, so a connection takes one. A descriptor the backend is done with stays open until the loop has forgotten it, because the loop maps events by descriptor number; one that the loop never had closes at once. A callback of a backend descriptor forwards only the events the backend still wants (and errors and hang-ups). Once the loop has told the device of a turn's end, the device serves its queues, interrupts the guest and updates the loop once per turn; the VMM's loops tell the device after every turn, before any request acts on the VM, so a pause or a snapshot finds no unserved event. A device no turn end reaches serves its queues in each callback |
| Dials of the host | A stream that sent a part of its `CONNECT` line is kept until the rest comes; at most 64 are held so, and the oldest goes for a new one. An accept that fails is tried again after a second, or once a descriptor closed, and not at each turn of the loop. The device takes 1,023 connections, and refuses the next |
| State | No device state or snapshot change; a reset wakes the receive queue so retired descriptors close at the next callback |
| Failure | A descriptor the loop refuses ends its connection in the same turn: the guest gets the connection's reset and the host an end of file; a failed removal is logged. A connection whose shutdown timed out goes at the end of a turn that had vsock work, so an idle VMM is not woken for it |
| Seccomp | Less than upstream: the VMM thread already controls its loop's epoll, the backend no longer creates one, and the filter of the vCPU threads names no `epoll_ctl` |
| Cost | Accepted by the owner: with the VMM's threads on two NUMA nodes, bulk vsock transfers are up to a quarter slower; on one NUMA node the loop makes fewer calls and transfers no slower (M-309) |

## Vsock half-close

**Problem.** The guest agent copies a port stream both ways with half-close
([contracts/guest-wire.md](../contracts/guest-wire.md)). Upstream records a guest's `VSOCK_OP_SHUTDOWN` with
only the SEND flag and does nothing more, so the host stream's peer never reads the end of a reply whose guest
service closed: an HTTP/1.0 call through the owner ingress ends only at the relay's 610 s idle cut, holding its
forward slot and its host connection all that time. The other way, an end of stream read from the host stream
sends the guest a shutdown with both flags, so a client that half-closes after its request loses the reply.
Cloud Hypervisor at its pin passes both.

| Item | Specification |
|---|---|
| Behavior | A guest shutdown with SEND only shuts down the write side of the host stream (`shutdown(SHUT_WR)`) once the connection's TX buffer has drained into it; until then the flush that drains the buffer issues it, once. An end of stream read without EPOLLHUP is the host peer's half-close: the guest gets a shutdown with SEND only, the connection becomes `LocalHalfClosed`, the guest's data and credit requests are served as before, and the connection waits for EPOLLHUP instead of EPOLLIN, which the end of stream would raise forever. EPOLLHUP then sends the full shutdown (RCV and SEND) and arms the shutdown timer, without waiting for credit. A guest send-side shutdown in `LocalHalfClosed`, or a host half-close after the guest's, ends the connection (`VSOCK_OP_RST`) once the TX buffer has drained. An end of stream read with EPOLLHUP is a full close, as upstream. EPOLLRDHUP is not asked for: it is the half-close itself |
| State | None: connections are not saved, and a restored guest's are reset ([Vsock reset on restore](#vsock-reset-on-restore)) |
| Failure | A failed `shutdown` is logged (rate-limited) and not retried; the stream then ends as upstream's does. A host peer that never hangs up after its half-close keeps the connection until the guest closes its side |
| Seccomp | The `vmm` filter allows `shutdown` with `how == SHUT_WR`, on the VMM thread that runs the vsock backend |
| Cost | One flag check per guest packet and per flush; one `shutdown` call per guest half-close |

## Restored clock

The node never asks a load for `clock_realtime`. The VMM sets the saved kvm-clock with no flag, so a restored
Linux guest's monotonic clock continues from its saved value and no time passes for it between capture and
restore; the guest agent sets the wall clock from the restore seed ([contracts/guest-wire.md](../contracts/guest-wire.md#the-restore-seed)).
