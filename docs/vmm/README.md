# VMM integration

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The driver interface every backend implements, side-effect dispositions, borrowed endpoints, the capability matrix, the backend-neutral VM description, device layout, restore compatibility and the format key, the process pool, discovery and adoption, the simulated backend, timeouts and the VMM log |
| Owner area | vmm |
| Depends on | [vmm/firecracker.md](firecracker.md), [vmm/cloud-hypervisor.md](cloud-hypervisor.md), [vmm/jail.md](jail.md), [vmm/host-qualification.md](host-qualification.md), [node/restart-and-adoption.md](../node/restart-and-adoption.md) |

## Backends

| Backend | Use | Guest profiles |
|---|---|---|
| `firecracker` | Default for Linux and Android | Linux, Android |
| `cloud-hypervisor` | Linux; the only backend for Windows and macOS | Linux, Windows, macOS |
| `simulated` | Development: runs the control path with no KVM and no isolation | Any (no guest) |

A node runs one backend. One process per sandbox, started by the control process; no jailer, no
chroot ([vmm/jail.md](jail.md)). Measured idle cost of a booted 2 vCPU / 2 GiB sandbox, the host's
`MemAvailable` after 20 s with 16 at once: 100.2 MiB each on Firecracker, 115.4 MiB on Cloud Hypervisor (M-94).

## The driver interface

`create`, `restore` and `adopt` return a VM handle that cannot be copied. `checkpoint` and `kill`
consume it, so a released VM cannot be addressed again. Every call with an external side effect takes
the operation ID of its journal entry. A failure carries a disposition; a caller never infers one
from the error.

### Driver errors

| Disposition | Meaning | Retry without reconciliation |
|---|---|---|
| `not_applied` | No externally visible change | Yes |
| `applied` | The effect completed; reporting or persistence failed | No |
| `still_running` | The VM exists and a handle can be bound to it again | No |
| `gone` | The VM does not exist | No |
| `indeterminate` | Only discovery and adoption can tell what happened | No |

Which failure yields which disposition, on both backends:

| Failure | Disposition |
|---|---|
| A preflight, network hand-off or validation refuses | `not_applied` (`unsupported`); nothing started |
| A process slot cannot be taken or spawned | `not_applied`: the slot stops what it spawned and removes its directory; a VMM that never listened is retryable |
| The leaf's `memory.max` cannot be written, a vCPU thread cannot move into its `vcpus` child, or an API request fails during a boot or a load | The process is killed and its run directory removed: `not_applied`; `gone` if the directory stays; `indeterminate` if the process survives |
| A pause request fails | The driver reads the VM's state: `still_running` when it reports running, else `indeterminate`. On Cloud Hypervisor a failed `vm.pause` counts as done only if `vm.info` reports `Paused` |
| A snapshot fails after the pause | The VM is resumed: `still_running`; `indeterminate` if the resume fails |
| A `kill` whose process survives `SIGKILL` for 2 s | `still_running`; the instance stays registered |
| A checkpoint fails after the pause | The driver takes it back: each sealed drive moves to a new writer over its seal, the guest gets its captured pages back, the capture's files are removed and the guest runs: `still_running`. Where a drive or the pages cannot be given back the guest is not run: `indeterminate`, and the VM stays paused with its files |
| `SIGKILL` cannot be sent, or the process outlives it, after a checkpoint was recorded | The checkpoint stands and the pause answers; the node keeps the VM's handle and its launch until the process is gone |
| A resize refused before the cap moves | `not_applied`; a failure after the cap moved is `indeterminate` |
| A guest does not plug a grow's memory by the deadline | `indeterminate`: the leaf's limit stays raised and the same resize asked again waits again |
| A vCPU cgroup proof or a memory proof fails at start | The node starts, logs why, and refuses each VM that needs the feature with `not_applied` (`unsupported`) |

### Operations

| Group | Operations |
|---|---|
| Lifecycle | `create`, `restore`, `reconnect_io`, `resume_restored`, `guest_answered`, `suspend`, `unsuspend`, `kill`, `end`, `wait_ended`, `when_ended` |
| Capture | `snapshot`, `snapshot_observed`, `checkpoint`, `checkpoint_held`, `checkpoint_disks` (stop the guest and seal its writers, with no memory written), `resume_held`, `resume_stopped` (the same for a guest that a node which died left stopped in a capture: the driver finds what was sealed and captured by the files), `cut_disks` (cut a list of a running VM's disks, each under a name the caller gives; `cut_root` is the case of the root alone, under a name of the operation), `index_disks` (build each writer's parent index again where it no longer names the files its names give; the guest runs on; the node calls it before a cut it orders itself) |
| Snapshot artifacts | `describe_snapshot`, `validate_snapshot`, `recover_snapshot`, `delete_snapshot`, `rebind_snapshot_template`, `derive_flat_snapshot` |
| Devices | `attach_fs`, `detach_fs`, `balloon` |
| Size | `resize`, `vm_shape` |
| Rounds | `takes_rounds`, `take_round`, `give_back_rounds` |
| Inventory | `discover`, `adopt`, `tap_queues`, `reclaim_pool_leftovers`, `claim_jail`, `start_pool_refill` |
| Facts | `guest_runtime`, `capabilities`, `probe`, `restore_format_key`, `cpu_templates`, `exit_fd`, `vm_usage`, `vm_oom_kills` |

An optional operation has a default: one with an effect refuses `unsupported`, `not_applied`; one
that answers a fact answers "not done" (none, an empty list, false). `restore_format_key`,
`cpu_templates` and `discover` have no default.

| Capture form | Operation | The VM after | Writable disks |
|---|---|---|---|
| Resumes | `snapshot` | Runs on | Each delta cut |
| Ends | `checkpoint`, `checkpoint_disks` | Stays paused: the node ends it once the checkpoint is recorded, or runs it again (`resume_held`) | Each delta sealed where it is |
| Held | `checkpoint_held` | Stays paused until the caller ends it or runs it again (`resume_held`) | Each delta sealed where it is |

`resume_held` runs a paused VM again: with the guest still stopped it moves each drive to a new writer over
the one the capture sealed ([node/disks/chains.md](../node/disks/chains.md#off-a-seal)), gives back the rounds and the
capture's pages, renames the memory file back, then unpauses, and removes the checkpoint and its holds. The guest's memory stands
again on what it stood on before the capture, in the driver's record too: a booted guest whose first
capture was held and given back is captured as an image again. A VM that cannot take its
pages back answers `not_applied` and does not run; the node ends it and restores its checkpoint.

### Borrowed endpoints

A backend never owns a host resource it attaches. The control process holds every owner for the VM's
life and lends a view:

1. Each endpoint carries the device and inode the node observed at preparation.

2. A kernel device identity carries the process epoch that allocated it.

3. Before use, every endpoint is compared with a fresh observation; the result is the only type a
backend receives.

4. An endpoint with no observation fails `stale_endpoint` (a conflict).

A backend receives its network in one of two closed forms: none (no NIC), or the jail's TAP queues
and the hub's namespace path, of which the VMM inherits a copy of each queue without entering the
namespace. No backend opens a TAP by name.

### Memory at restore

`restore` takes one of: a local image (with its lineage), a memory device, or the layers the node
planned over a base ([node/memory/layers.md](../node/memory/layers.md)), or a pager, where the backend loads over one:
the driver names its process to it, loads over the socket that it is given, and waits until the pager serves. Before `restore`, the control process may call `read_ahead` with the runs
a guest restored from an image reads first; it is advice.

| `restore.mode` | Firecracker | Cloud Hypervisor |
|---|---|---|
| `mmap` (default) | Reserve the guest's memory and map it in pieces, with or without layers: each piece of the memory file between holes and runs in place, each hole as anonymous memory; the load names the file's data runs, and the VMM seeks no hole | `memory_restore_mode: CopyOnWrite`, with the file's data runs, mapped in pieces the same way |
| `copy` | Refused at start | `Copy` |
| `on-demand` | Refused at start | `OnDemand` |

## Capability matrix

| Capability | Firecracker | Cloud Hypervisor | Simulated |
|---|---|---|---|
| Root layout | Overlay root only | Overlay root, or a Windows or macOS whole disk | Any |
| Local writer over a read-only device base | Yes | Yes | Yes |
| Overlay images as pmem | Yes | Yes | No |
| Pmem over a served block device | When proved | Yes | No |
| Tools drive | Required | Required (Linux boots from it; Windows and macOS take an agent disk after the root) | Ignored |
| vhost-user-fs | No | Yes for Linux | No |
| Memory at restore | Private map; memory device when proved | Private map; memory device | None |
| Free page reporting, dirty tracking | Yes, yes | Yes for Linux, yes | No |
| A running guest's disk cut apart from its memory | Yes | No | Yes |
| A data disk that keeps versions (`disk_versions`): a list of running disks cut under the caller's names, and a fold taken at the next cut | Yes | No | Yes: its disks are the node's own chain files |
| vCPU resize, memory grow and shrink | Yes, after their proofs | Yes for Linux, after their proofs | Yes |
| Hotplug | No | Yes for Linux (`vm.add-fs`) | No |
| Network | Inherited TAP queue (required) | TAP queue sent over the API socket; a restore takes it as its owner left it | Inherited TAP queue |
| A restored Linux guest's clock | Continues from its saved value | Continues from its saved value | — |
| Adoption after a restart | Owner claim | Owner claim | No |
| CPU baseline | Pre-boot CPU template | CPU profile (x86_64 with KVM) | Host |
| Guest block size | 4096 on every drive | 4096 on tools; the root image's manifest geometry (512 or 4096), 512 for the qualified Windows images | 4096 |
| Virtio transport | PCI with MSI-X (every Firecracker VMM starts with `--enable-pci`; raw random reads at QD1 99.5 MiB/s over MMIO against 239 to 243 over PCI, M-90) | PCI | None |
| Snapshot layout tag | `fc-v1/<io engine>` | `ch-v1` | `sim-v1` |

## VM description

The VM description is backend-neutral and depends on no wire schema.

| Type | States |
|---|---|
| VM spec | Boot shape, size, CPU template digest, disk and egress limits, priority, root, tools drive, overlay images, data disks, filesystem devices, NICs, metadata service, free page hinting, the access-time mode of writable disks, sentry mode |
| Boot shape and size | [lifecycle/resize.md](../lifecycle/resize.md#boot-shape-and-size) |
| Root | `block` (an immutable image, a retained local chain, or a read-only device under a local writer) or `pmem` |
| Tools drive, overlay image | A node-local path with a content digest and a size; a tools drive also names its agent's wire version |
| Overlay stack | The images in attach order (the mounted image, then each layer, at most 5), the direct subtrees, and one transport for all |

### Device layout

One module fixes the drive order; the drive list, the kernel command line, the readiness check and
the agent all read it:

| Order | Virtio-blk role | Present when |
|---|---|---|
| 1 | Tools drive, read-only (`/dev/vda`) | The guest boots a kernel |
| 2 | Template disk: an overlay root's writable upper (`/dev/vdb`), or a whole disk | The root is a block device |
| 3 on | Overlay images, read-only: the mounted image, then each layer | The overlay transport is `block` |
| After them | Data disks, in spec order | The spec lists them |

Pmem images are `pmem0`, `pmem1` and so on in stack order. A Firecracker VM has at most 31 virtio
devices (its PCI bus less the host bridge).

### Restore compatibility

A checkpoint carries its **compatibility**: the platform (architecture, page size), the VMM identity
(backend and layout tag), the format key, the CPU template, the agent wire version, the template
identity, the boot shape, the guest-visible network shape digest, the root and filesystem
attachments, and the scratch disks. Host paths never enter it. A fingerprint covers every equality
axis. The format key (ordered), the CPU template (set membership) and the agent wire (a major the node
must speak) travel beside it, and the first axis that differs is named in a refusal.

The **format key** is the VMM state format and the host's KVM ABI class:

| Backend | State format |
|---|---|
| Firecracker | Versioned (major, minor), probed from the binary at start (14.0 with the changes) |
| Cloud Hypervisor | The release line (`cloud-hypervisor v55`) |
| Simulated | Versioned 1.0, KVM ABI class `none` |

The KVM ABI class is `linux-<major>.<minor>` of the host kernel, and `linux-<major>.<minor>-pvm` on a
PVM host: a PVM vCPU's saved state is not a hardware vCPU's, so the two kinds never share a format
family. A key projects to a family that must match and a revision the reader must reach; placement
and the driver use the same projection. The layout tag a Firecracker node advertises includes its I/O
engine, because Firecracker restores each drive under the engine its state saved.

A saved guest also holds its network link. The restore format carries its name beside the key (`guest_link`), and no node class
has one ([node/network/topology.md](../node/network/topology.md#the-guest-link-of-a-snapshot)).

A **node class** is a restore format key and a CPU template: a startup checkpoint is built per node
class ([control-plane/templates.md](../control-plane/templates.md#startup-checkpoints)). Its wire form is
`{restore_format: {family, revision, virt?}, cpu_template}`. `family` is the layout tag, the KVM ABI class and the state family
joined by U+001F, which no part may contain; the state family is `v<major>` with `revision` the minor, or `b<build id>` with
`revision` 0. A node class has no shorter text form: two classes compare by value, and a page that needs one for display writes
`<backend>-<major>.<minor>/<cpu template>`, which no reader parses.

## Checkpoint manifests

A checkpoint's manifest refuses an unknown field. Its restore format is a `format_key`, never a version string compared for
containment (a patch release once made every memory checkpoint unrestorable, and `1.2.0` matched `11.2.0`).

| Manifest | Fields |
|---|---|
| Firecracker `manifest.json` (schema 4) | `schema_version`, `backend`, `format_key`, `snapshot_format`, `snapshot_mode`, `architecture`, `page_size`, `template`, `agent_version`, `network_adapter_profile_version`, `io_engine` (`sync`, `async`), `track_dirty_pages`, `state_path`, `state_size`, `memory_path`, `memory_size`, `memory_form` (`image`: every page; `diff`: the pages written since the guest was paged in, restored only paged, through its encoded chain; `layered`: `memory_path` is the base), `node_local?` (the newest sealed memory layer in the hold), `remote_base` (omitted when false: the base was a device, `memory_path` is a hole of the guest's size and a restore names the base), `discarded` (the `[start, end)` image byte ranges a device-mapped guest gave back since it was mapped), `rounds` (omitted when 0), `writable_rootfs` (`file` {`path`, `size`, `node_local?`} or `device` {`size`, `node_local?`}), `writable_disks` [{`index`, `path`, `size`, `node_local?`}], `scratch` [{`index`, `fate`}] (a dropped disk is not among the writable disks), `spec` (the VM specification; a device root's path is the sentinel `__agentrun_device_base__`) |
| Firecracker disks-only manifest | `schema_version`, `backend`, `kind: disks`, `template`, `agent_version`, `writable_rootfs`, `writable_disks`, `spec` |
| Cloud Hypervisor `sandbox-manifest.json` (schema 12) | `schema_version`, `backend`, `cloud_hypervisor_major` (55), `cloud_hypervisor_build` (for an operator only), `format_key`, `template`, `agent_version`, `snapshot_dir`, `shape` (a compatibility shape with no paths: `runtime`, `cpu_template`, `boot`, `rootfs`, `lower`, `disks`, `metadata_service`, `nics`, `filesystems`, `tools`, `disk_atime`, `desktop?` {`inputs`: the pointers in the order of their slots}), `rootfs_backing` (`block` {`path`, `size_bytes`, `node_local?`} or `device` {content digest, `size_bytes`, `node_local?`}), `writable_disks`, `scratch`, `rounds`, `memory_form` (`image`, `diff`, `layered`), `node_local?`, `remote_base`, `network_adapter_profile_version` |
| Cloud Hypervisor disks-only manifest | As Firecracker's, with `snapshot_dir` |

Every `node_local` field names what only this node can read; it is removed from any manifest that leaves the node, and a
publication encodes the chain instead ([artifacts/README.md](../artifacts/README.md)). The Firecracker restore format is
`firecracker-native-v5`, Cloud Hypervisor's `cloudhv-native-v6` (owner manifest schema 9).

## Process pool

Each backend keeps a stock of pre-spawned, unconfigured VMM processes with a listening API socket, so a
create or a restore never waits for a spawn. **The two backends' stocks differ**, because a Firecracker
process's namespace binds it to a jail and an empty Cloud Hypervisor VMM is bound to nothing:

- **Cloud Hypervisor** keeps one stock of empty VMMs in the node's empty namespace, each in a leaf of its own, with no jail and
no resizable share. It keeps `pool.process.low_watermark` (1,024) VMMs; a take that finds none ready raises the target by one,
up to `pool.process.high_watermark` (2,048), and the target falls back to the floor once no take has come for 300 s, the
oldest ready VMMs past the floor ended. `pool.refill_concurrency` workers build the stock: a build starts the VMM, waits for its
socket (`vmm.cloud_hv.api_ready_timeout_ms`, 15,000), creates its KVM VM ahead and starts the threads every guest has ahead
([vmm/cloud-hypervisor.md](cloud-hypervisor.md#vm-ahead)); a failed step ends the VMM, and the pool backs off. A stocked VMM's
build shares no lock with a start, only the CPUs: while creates and restores run, the refill builds on the CPUs they leave (the
host's CPUs less the hot operations, at least one, at most the parallel builds), and at full width where the partition is all but
empty. The build copies the VM made ahead's descriptor
through the VMM's pidfd, so the VMM's exit does not wait for the kernel's end of its VM; the release closes the copy on one of 32
closer threads ([decisions](../decisions/open-questions-vmm-guest.md#who-ends-a-stocked-cloud-hypervisor-vmms-kvm-vm)). A stocked VMM of
either backend runs at the default class's OOM score (500) from its build on, so that a claim of that class writes none. A resizable VM's VMM, and a take that finds none, start a VMM on the
request's path with neither preparation. The node refuses a configuration that names a separate Cloud Hypervisor pool size.
Cost: an empty VMM with neither holds 2,419 KiB of proportional memory, 4 threads and 25 descriptors (M-316); the VM made ahead
adds 24 KiB, 68 KiB of kernel memory and one descriptor, and the 8 threads made ahead about 0.41 MiB, making 12 threads: about
3 GiB and 12,288 threads at the floor (inferred from the per-VMM figures). Measured (M-92), before the stock took the node's
watermarks: no stock 35.0 to 44.8 ms p50 for a burst of 32 creates from a snapshot, 256 VMMs 20.3 ms.

- **Firecracker** keeps the partitioned pool below:

| Property | Value |
|---|---|
| Partitions | Up to four, because a pooled process serves only the jail shape it was spawned into: isolated (in the node's empty namespace), isolated resizable, jailed (where native networking keeps a jail stock) and jailed resizable. `high_watermark` is the node's total depth; `low_watermark` is the floor each non-resizable partition is guaranteed. A resizable partition's floor is `pool.process.resizable_percent` (10) of `low_watermark`, rounded up (103), and all resizable partitions together hold at most that share of `high_watermark`, rounded up (205). A partition's ceiling is `high_watermark` less the sum, over every other partition, of the larger of its target and its floor, never below its own floor: a partition under claim pressure grows into what its siblings' floors leave, and never takes a sibling's floor. Refill workers are split across the partitions |
| Stock target | `pool.process.low_watermark` (1024), one more for each claim that finds no live slot, up to `high_watermark` (2048) node-wide; back to the floor after 300 s with no claim |
| Large guests | On a node of UEFI or Android guests both watermarks and `ready_leaves` are at most the guests of `machine.default_mem_mib` that the node's memory admits, its overcommit included, and the node logs what it took. 512 GiB hold about 64 guests of 8 GiB, where 1,024 stocked VMMs would hold 2.9 GiB. A setting below that bound stands. A node of plain Linux guests is not bounded: many of its guests are far below the default size |
| Refill | `pool.refill_concurrency` (16) workers (from 8 to 16, restores a second rose from 975 to 1,057 on Firecracker and 845 to 860 on Cloud Hypervisor, M-44); while starts run and for 100 ms after them the refill builds with the CPUs that they leave, two builds at once at least: a start that finds nothing ready builds its own on the same CPUs and waits for it. A partition with fewer ready processes than a sixteenth of its floor (1 to 64) keeps no such pace: a start that finds none builds its own beside the same work, and waits for it. A build four times slower than the fast ones, and slower than 20 ms, halves the parallel builds, to two at least. The wait for the VMM's socket does not count: it grows with the load of the CPUs, and the rule is for the kernel's locks; a failed build backs off 100 ms to 5 s, and a jailed build that finds no ready network slot 50 ms to 400 ms, until one comes back. A worker sleeps until there is something to build: a take, a miss, a settled build, a stocked process that ended and the end of hot work wake one, and where only time changes the plan one worker waits for that instant |
| Slot | An unconfigured process with a listening socket and a `pool.json` marker (pid, start ticks, jail). The process holds its KVM VM, created with no capability modifier and, on x86_64, with the in-kernel interrupt controllers; the first vCPU's thread and one block worker's thread, each waiting under the seccomp filter of its kind; and the worker's epoll ([vmm/firecracker.md](firecracker.md#vm-created-ahead)). The control process holds the slot's pidfd and a write descriptor of the leaf's `memory.max`, opened when the process was made |
| Spawn wait | Up to 2 s (a driver constant; Firecracker listens about 1 ms after `exec`) from the spawn to a connect that works; the process's pidfd and an inotify watch of its socket's directory wake the wait (where the socket exists but refuses connections, or no inotify watch is available, the wait polls at 50 µs, doubling to 2 ms), so an exit fails it at once with its status, and a bind is seen at once. The watch uses an inotify instance that an earlier wait left idle; the control process keeps at most 16 idle instances, because closing an instance waits for a grace period of the kernel's marks while removing a watch does not (M-310). A failed wait records the process's `stat`, `wchan`, `schedstat` and `status`, the states and stacks of up to 8 threads, the leaf's `cpu.stat` and `memory.events`, host pressure and the last 2 KiB of the VMM's log (each read at most 512 bytes), and answers `not_applied`, retryable after the time waited. |
| A slot that dies | Its process's exit takes it out of the stock and wakes a worker, which clears its directories and leaf and builds another; a take passes over one whose exit was not seen yet and goes on to the next live slot. Counted by jail (`process_pool_died_total`) |
| A build that panics | A failed build: its reservation is settled, a network slot it took goes back, and its worker goes on (`process_pool_build_panics_total`) |
| Miss | A take with no live slot spawns inline; a resizable VM takes only a resizable slot |
| Idle cost | About 2.5 MB charged (2.46 to 2.64 MB), 1.5 to 1.6 MiB of proportional resident memory, 4 threads and about 850 KB of kernel memory per pooled process with its KVM VM and its two threads made ahead: about 2.5 GiB for each 1,024 processes, beside the slot's kernel memory (M-306). A node with all four partitions idles at 1,024 + 1,024 + 103 + 103 = 2,254 processes, about 5.6 GB (inferred from the per-process figures). The VM made ahead adds about 69 KB of kernel memory and the two threads about 97 KB. The depths are measured: at an earlier floor of 8 and a ceiling of 256, only 41 of 1,000 restores found a pooled process and the other 959 spawned at about 1 s each (M-46) |
| Backend ID | `fc-<16 hex of the process epoch>-<sequence>`, at most 40 bytes |

Every pool follows one core: a take never waits (except a create's take from the jail stock); refill
is bounded background work; a pool that no take reaches for 300 s falls back to its floor; a unit is
reserved before it is built and settled once; shutdown drains the pool. No pool clones a disk ahead. A pool that ends
several units at once, at shutdown or at its fall to the floor, starts the end of every unit before it waits for any, and one
bound holds all the waits: a process with a KVM VM exits only once the kernel has torn the VM down, and processes killed
together share that wait. What a crash left in stock ends at the next start in the same way (`reclaim_pool_leftovers`). At
shutdown Cloud Hypervisor's backend first closes the node's copies of the stocked VMs' descriptors: the control process exits
next, and the kernel would close the copies it still holds one after another, each with a wait of its own. Both ends are told
with their count and the time they took.

**A spawn owns what it has made.** From before its run directory exists, a guard holds the spawn's run directory, its leaf,
the directories of its own and, once there is one, its process. A step that fails drops the guard, which ends and reaps the
process (within 2 s), removes the directories and retires the leaf: no failure leaves a process or a leaf that nobody knows of.
A process whose exit cannot be watched is ended there and then.

**One thread sees every exit.** Each backend's host watches the pidfds of all its VMMs, stocked and running, with one epoll
set on a thread of its own (`fc-exits`, `ch-exits`). It reaps a child, records its status and runs what waits for the exit;
that only queues work, and a wait over 20 ms is told of. The thread is no task of the runtime, so what a deleted sandbox held
never waits behind the node's requests. It stops with the host and reaps nothing then: the VMMs run on and are adopted.

## Discovery and adoption

`discover` lists the backend's run directories under `vms/`, skips pool stock (a `pool.json` with no
`owner.json`), and reports each VM whose owner claim matches its process (pid, start ticks, network
namespace inode) and each live VMM with no valid claim, with the reason: its claim does not verify, it
has no manifest at all, or something could not be read and it stays in doubt. A directory that cannot
be read puts only its own VMM in doubt. `adopt` checks the
claim, the I/O engine and the tracking mode again, and opens a pidfd. It then asks the VMM where its
VM stands, within one control request (Firecracker's instance state, Cloud Hypervisor's `vm.info`):
a running VM is adopted running, a paused one suspended. An adoption has three results:

| Result | When | What it says |
|---|---|---|
| Adopted | The claim holds and the VMM says that its VM runs or is paused | The node holds the VM |
| Refused | Another claim, generation, process start time, namespace or mode, a process that is gone, a VM in any other state | Proof that this is not the VM of the row |
| Failed | The VMM does not answer, or a file or a system call failed | Nothing; the node asks again ([node/restart-and-adoption.md](../node/restart-and-adoption.md#sandboxes-that-wait)) |

An adoption for a kill (`to_end`) binds the process by its claim and its pidfd alone, whatever the
API answers: a VMM that hangs can be ended. `end_nameless` ends a VMM that has no manifest, by its
cgroup leaf: the leaf's processes are killed, and the call answers once none is left. It refuses one
that has a manifest and one that this process started itself. A restarted node takes a copy of
each TAP queue back from the running VMM with `pidfd_getfd`. A node's start removes the run directory
of each VM whose VMM is gone and retires its empty cgroup leaf.

## Timeouts

| Request | Firecracker | Cloud Hypervisor |
|---|---|---|
| Control request | 2 s | 10 s a request |
| Start of a booted guest | 10 s: within the request the VMM reads the guest kernel, about 30 MB, from the node's disk where the page cache does not hold it. With a control request's 2 s, a disk that others kept busy lost a boot | 10 s |
| Snapshot create and load, a round's copy | The larger of 120 s and the guest's memory at 64 MiB/s (a bound, not a measured rate): a 64 GiB guest gets 1,024 s; a fixed wait would give up on a VMM still writing | The larger of 10 s and the memory at 64 MiB/s |
| A drive update of a running guest (a seal, a cut) | 15 s for its answer: more than the VMM's own 150 ms for the drive's requests and its wait for the queues to join, so a slow answer still comes as an answer. After a wait that ran out, 30 s for the request that says the update ended; until it is answered nobody can say which file the drive serves, and the move is settled before the next cut ([node/disks/chains.md](../node/disks/chains.md#settling-a-move-to-a-new-writer)) | 40 s (the drive's drain of 30 s and the update's join of 10 s) and a control request |
| Pause or resume | 35 s (above Firecracker's own 30 s vCPU acknowledgement wait) | 10 s |
| The socket of a new or stocked process | 2 s (a constant) | 15 s (`vmm.cloud_hv.api_ready_timeout_ms`) |
| Kill exit bound | 2 s | 2 s |

None of these was compared with another value.

**Slow restore steps.** Both drivers watch the steps of a restore: the snapshot load and, on Firecracker, the lending of a layered memory (the open
of its run table and layers, and the request that lends them). Each step registers a watch and drops
it when it answers or fails. One thread, started with the first step, sleeps until the earliest deadline, 500 ms after a
step began. A step still present then is read once, where the last 60 s held fewer than 16 reads: each VMM thread's state,
system call, wait channel and kernel stack, the node thread's same, the leaf's `cpu.stat` and `memory.events`, the host's
pressure, and the end of the VMM's log, in one warning that names the VM and the step; past 16 reads in the window a late
step is only counted. The counter is `agentrun_vmm_slow_restore_steps_total{step, result}` (`memory_layers` or
`snapshot_load`; `read` or `unread`). A step that answers in time costs one registration and one removal under one lock.
The bounds are design goals, not measured.

## The VMM log

A VMM writes its log to `vms/<id>/vmm.log`; its standard descriptors are `/dev/null`. The node reads
the last 8 KiB on two paths, a start or restore it abandons and a kill that finds the VMM already
exited, and logs it in one warning with control characters replaced. The log goes with the VM's run
directory.

## The simulated backend

The simulated backend implements the driver interface with no KVM, no isolation and no guest workload. Unlike an API mock,
**each instance owns a real Unix socket compatible with hybrid vsock** and speaks the guest wire's handshake, a restore's
seed, and a deterministic regular exec, so the API, ticket minting, the relay, the SDK, the node store and lifecycle timing
stay on the exercised path. A capture writes small placeholder files; a restore rebuilds state rather than mapping an image.
Its capabilities: no memory backends, no dirty tracking, vCPU and memory resize accepted and recorded (the node's order of
charge, bound and guest is tested against it), a jail's TAP queues accepted structurally, and `in_process`. Its performance is
never authoritative.
It serves development and the control-path tests ([implementation/test-strategy.md](../implementation/test-strategy.md)).
A configured CPU template catalog refuses it.
