# Open questions: the VMM and the guest

| Field | Value |
|---|---|
| Status | Register. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The gaps the VMM backends, the runs on real KVM, the VMM process pool and the guest agent met, with the reading each took |
| Owner area | decisions |
| Depends on | [decisions/open-questions.md](open-questions.md), [decisions/register.md](register.md) |

A part of [open-questions.md](open-questions.md). Each entry is a gap or a conflict that an implementation step met in this design; **Meanwhile** or **Reading taken** names what the implementation does until the owning page decides it.

## Found while building the Cloud Hypervisor series

### Cells of the Cloud Hypervisor page cut at a `|`

Several table cells of [vmm/cloud-hypervisor.md](../vmm/cloud-hypervisor.md) end at a `|` inside code (the pagemap check
after the write of `0xA5`, `MAP_FIXED |`, the input kinds, the read advice values). **Meanwhile**: the series reads them
from [vmm/firecracker.md](../vmm/firecracker.md) and [node/memory/layers.md](../node/memory/layers.md#mapping): a written
page must read `PRESENT`; pieces map `MAP_PRIVATE | MAP_FIXED`; the input kinds are `Tablet` and `Mouse`; the advice is
`random` or `normal`.

### `local_cow_update` is not in the required feature table

The Local COW engine section gives the change the feature `local_cow_update`, which the page's required list leaves out.
**Meanwhile**: the binary lists it and the driver requires it with the others; `local-cow` is listed as a build feature
beside `io_uring` and `kvm`.

### Holes and zero runs of a copy-on-write restore

The mapping rule maps each kept hole and each zero run as private anonymous memory. A Cloud Hypervisor restore maps its
file over guest RAM the VMM created as private anonymous memory and has not touched. **Meanwhile**: the VMM leaves holes
and zero runs as that memory (advised against huge pages unless the VM takes them) instead of mapping it again: the same
pages, two fewer system calls each, and still no mapping of the file is split.

### The patched Cloud Hypervisor tree builds only staged

`vmm` names `agentrun-cow` for the run table, and Cargo resolves every path dependency, so the tree in the repository does
not build in place. **Meanwhile**: `vmm` depends on `agentrun-cow` always (the run table is not a local COW engine
matter), and every build and the upstream-tests gate stage the tree.

### Runtime proofs on a nested aarch64 host

Guests on the round's nested aarch64 VM stop a few seconds after boot once virtio-pci uses MSI. **Meanwhile**: the
series' memory, restore, pause and stock proofs boot their guest with `pci=nomsi` and a PL011 console; the receive path,
the rate a guest sees, and the interrupt routes a restore gives at once are proved by unit tests only, until an x86_64
or bare-metal aarch64 host runs them.

**Found since**, on that host (Lima `vz` on an Apple M3; the Lima VM runs Linux 7.0 as the guest's hypervisor): a
completion's interrupt is lost, not its request. A guest with one raw disk loses its first read in about half its boots:
the VMM served the read (`vm.counters` names one 4 KiB read), and the hypervisor's vGIC holds the device's LPI pending
and enabled on vCPU 0 while the guest waits, through a pause and a resume of the VM. With the VMM's threads on one CPU
no boot of 8 lost it; on two CPUs 1 of 10, and 2 of 10 beside busy tasks, so it is not the halted vCPU's wake-up.
`pci=nomsi` is no remedy for a guest that uses its devices: Cloud Hypervisor's PCI host node maps no INTx (its
`interrupt-map` is empty), so no virtio-pci device has an interrupt (with `console=hvc0 pci=nomsi` a guest prints
nothing), and the acceptance artifacts' Cloud Hypervisor kernel has no PL011 driver (with `console=ttyAMA0` it prints
nothing either). Firecracker's virtio-mmio devices take wired SPIs and lose none (its runs on the same host pass).
**Reading taken**: a limit of the nested host, below the node and the VMM; Cloud Hypervisor on aarch64 stays not
qualified ([vmm/host-qualification.md](../vmm/host-qualification.md#supported-hosts)), and the node's Cloud Hypervisor
scenarios wait for an x86_64 or bare-metal aarch64 host.

**A guest above 1 GiB is slow there** (2026-12-25, the same host): a cold start takes 1.8 s with 512 MiB, 2.2 s with 1,024,
22 s with 1,536 and 25 s with 2,048. A plain Firecracker with the same kernel, no drive and no node shows the same: the kernel
reaches its end in 1.6 s of its own clock with 1,024 MiB and in 11.1 s with 2,048, slower by as much at every step, with few
exits. Neither DAMON reclaim nor the order of free page reports changes it. **Reading taken**: a cost of the outer hypervisor.
Measure starts on that host with guests of at most 1 GiB (`AGENTRUN_ACCEPTANCE_LEVELS_MEM_MIB`), and none of its times is
authoritative.

## Found while running the acceptance scenarios on real KVM

### The KVM check on an arm64 host

[vmm/host-qualification.md](../vmm/host-qualification.md) asks for exactly one KVM module kind: `kvm_intel`, `kvm_amd` or
`kvm_pvm`. An arm64 host has no vendor module: the core `kvm` module (usually built in) serves `/dev/kvm`, so every arm64 host was
refused. **Reading taken**: on an architecture without vendor modules (arm64) the core module counts as the one kind, named `kvm`; on
x86_64 the rule stands.

### Which account the VMM-account check judges

The `vmm_accounts` check judges whether "a VMM account" can use the binary, the kernel, `/dev/kvm` and each node directory, but no page
says which account a check made before any VMM exists stands for, and the probes were never given one (the check refused every host).
**Reading taken**: the first account of the configured backend's range (`account_base`, which owns no file), a member of
`account_group` and of `/dev/kvm`'s group as the host names them; a group the host lacks is left out.

### What a VMM reads of the tools

[vmm/jail.md](../vmm/jail.md#filesystem-ruleset) grants read of "the tools store" but a node-configured template boots the node
file's `vmm.tools_drive`, which may lie anywhere, and Cloud Hypervisor's ruleset was given no read-only directory at all.
**Reading taken**: both backends grant the kernel's directory, the directories of `vmm.tools_drive` and `vmm.tools_drive_envd`,
and each data directory's `tools/`, `decoded/` and `materialized/` (the first one's `scratch-bases/` too).

### The chain directory a VMM may write

[node/disks/chains.md](../node/disks/chains.md) names a VM's chain directory `vms/<backend id>/` and
[node/disks/roots.md](../node/disks/roots.md) gives a pooled VMM a `vms/<id>` in every root, which its ruleset grants. The node lays a
start's writers out before any process is taken, in `vms/<sandbox>.g<generation>/`, and links `vms/<backend id>` to it only once the
VM runs, so a VMM's ruleset granted a directory its VM's chain was never in. **Reading taken** (until a start takes its process before it lays out its disks): a VMM spawned for a start is
granted the chain directory of the start's writable drives; a pooled process, made for no VM, serves only a start that has none. The
driver gives each writer to the VMM's account at the claim and at every switch to a new writer, and shares the chain directory's
other files (the sealed deltas) with `account_group` to read.

### The base a restored drive stands on

A restore laid each held chain over `<checkpoint>/drive-<i>.img`, a link the checkpoint keeps of the store's file, which no VMM may
read. [node/disks/chains.md](../node/disks/chains.md) says a base that is a link of a store's file is found by (device, inode) among
the store's top-level files and reached by a symlink to the store's file, any other raw base hard-linked into the run directory.
**Reading taken**: as written, over the tools and decoded stores of the node's data directory; the scan is not cached.

### The name of a sealed delta when the checkpoint is staged

A capture writes into the staging directory `.<checkpoint>.tmp`; a sealed delta is `<hold>.d<i>.cow` with the hold named for the
checkpoint directory. **Reading taken**: the hold of a staging directory is its final name; the Firecracker driver named the delta for
the operation, which the node never found.

### The memory form of each capture

[node/memory/README.md](../node/memory/README.md#memory-forms-of-a-checkpoint) makes every capture but a startup build's
Layered, a booted guest's over the empty base, while the node asked every capture for an image, which Firecracker allows only at a
booted guest's first capture, so a second snapshot, a capture after a resume and a fork of a resumed guest all failed. **Reading
taken**: a booted guest's first capture is an image (the VMM writes the pages written since boot into a sparse file of the guest's
size: the same bytes as a layer over the empty base, at no copy); every later capture is a layer. A restore of an image stands a
memory writer on it (the image linked into the run's chain directory as `memory.base`, a writer of its size over it), and a guest
that runs on after a capture stands a new writer on what that capture held (its image, or the sealed layer laid out as the hold
keeps the chain). The node asks for a layer exactly where the run stands a writer. A node over Cloud Hypervisor, which writes full
images, stands none. The simulated backend now refuses an image where Firecracker does.

### The base command line a node file leaves out

[guest/boot-contract.md](../guest/boot-contract.md) gives a default base command line; the node used an empty one, so every guest
printed its boot on a serial console. **Reading taken**: the default is the page's line without the `root=` the driver renders
(`agentrun_root` names the root here).

### Disk queues on Cloud Hypervisor

[vmm/cloud-hypervisor.md](../vmm/cloud-hypervisor.md) gives a writable disk `disk_queues` (4) queues; the pinned VMM refuses
`vm.boot` of a disk with more queues than boot vCPUs ("Queue count (4) must not exceed boot vCPUs (1)"), so every guest of fewer
than 4 vCPUs failed to boot with an empty log. **Reading taken**: as on Firecracker, one queue per boot vCPU up to `disk_queues`.

### A create whose node failed it after its report

A create a node took (`creating`) leaves the scheduler's charge once the node's state report shows it; when the node then failed
the create for a host fault, the scheduler's requeue found no charge and the API answered `500 internal`. **Reading taken**: such a
create enters its tenant's queue again with the grant of its failed attempt (the next grant raises its generation), and is retried
or answered `capacity_unavailable` as any host fault is.

### An egress worker of a removed node

A worker's unit restarts always; once its node's system directory is gone the unit failed every 200 ms forever (`226/NAMESPACE`:
its bound paths are gone). **Reading taken**: the unit restarts on every exit but three it can never recover from: its executable
gone (`203`), its sandbox's paths gone (`226`), and a worker that finds its version's settings file gone (`78`, which it answers
before anything else).

### The vCPU cgroup proof's VM

[lifecycle/resize.md](../lifecycle/resize.md) defines the vCPU cgroup proof but no page says what the VM boots. **Reading taken**: at
control-process start, before the node serves, a VM of 2 vCPUs and 128 MiB in a resizable process whose `vcpus` child is capped at
one, booted on `vmm.firecracker.kernel` with no drive and `console=off panic=0` (its kernel stops at its missing root and its vCPU
threads stay); the proof passes when both `fc_vcpu` threads, and no other thread named for the VMM, are in the child.

## Found while running migrations and the VMM process pool on Firecracker

### A jailed VMM and a memory device's node

A restore whose memory is a started memory device names `/dev/ublkbN`, which the jailed VMM cannot open: its account holds no
access to the host's device. **Reading taken**: the driver makes a block-device node of the same device number in the run directory
(user 0, mode 0440, shared with the VMM's group, as every device node of the jail) and loads from it. The VMM asks a block device its
size (`BLKGETSIZE64`), which Landlock (ABI 5 and later) refuses on a device beneath no rule that grants `ioctl_dev`; since a pooled
VMM's ruleset is fixed before any restore names its device, the run directory's rule grants `ioctl_dev` (the VMM makes no device
node anywhere, so the only devices there are the node's). **Still open**: the start-up proof of the memory device runs its VMMs
unjailed, so it proves the binary and the kernel, not the jail; whether it should run under the jail of a VMM account.

### How often a node reads its range members

The cell hands each member entry 120 s and the provider admits no caller whose entry passed; a node that read its members each
minute admitted a new peer (a move's target) only up to a minute after it joined, and a wall clock that stepped forward (a host that
slept) expired every entry at once. **Reading taken**: a node reads its members every 2 s, writes them when an endpoint or incarnation
changes, and writes the same members again once the wall clock comes within 60 s of the earliest written expiry. A hold sent again
(a commit the API server did not answer in time, sent again every second) imports the closure again under a fresh attempt; the
import links every object the node already holds (its hydration store, its publication store, and the objects it installed from
earlier imports) and fetches only the rest, so a repeated hold costs a lookup per object, not the closure. A provider that
answers a caller `busy` because it is no member logs the caller, since the answer carries no reason on the wire.

### When a start takes its VMM process

A pooled VMM process is spawned with the jail of its shape (its NICs' TAP queues and whether its memory is resizable), so a start
must know its TAPs before it takes a process. **Reading taken**: a start lends its network first, takes a process of its shape from
the driver (`take_process`, which spawns one where no pooled process fits; a driver without a pool answers none), lays its run out
into that process's directory with `vms/<sandbox>.g<generation>` as a link to it, and hands the process to `start`; a start that fails
before the driver claims the process gives it back (`give_back_process`), which ends it. A release removes the link and the directory.
Cloud Hypervisor keeps its own pool, which its `start` takes from after the layout, since it hands its VMM the layout's
files by path and gives the chain to the process it takes; the simulated backend has no process to take. Both answer none.

### Committing plugged memory to reclaim

`SetOnlineMemory` waits for the plugged memory, then writes the workload's `memory.max` (and `memory.high` under the sentry) again
from the new `MemTotal`, rebases the memory guard, and raises `/dev/shm` (never lowers it) where the command line did not size it.
The plugged ranges are committed to reclaim only where a DAMON context runs (`kdamonds/0` `on`): the guest's ranges of `System RAM`,
those within 1 GiB joined, written as the context's target regions and committed. The agent's start runs that context where the
command line names `agentrun_reclaim_min_age_ms` (see the reclaim pacer below), so a guest whose memory grows commits its ranges.

## Found while building the guest agent's hooks, reclaim, supervision and diagnostics

### Where hooks and supervision live

**Reading taken**: [crates.md](../architecture/crates.md) names `Hook` and `Supervisor` in `agentrun-agent-core`, so both run in
the core and the macOS agent has them too. A platform gives the hook's process the sandbox environment and says when the checks of
supervision are held (the Linux agent: while its freezer holds the guest). The node hands the hooks over (`SetHooks`) on a boot
before the application and on a cold boot from its boot record; a start whose hooks do not parse fails registration.

### A hook's key within a restore

**Reading taken**: the core remembers a `run_hook` answer under its key like every remembered request, and a new restore (a seed
that writes a machine ID) forgets the answered `run_hook` keys. A hello retried within the same restore keeps them, so a retry
takes the answer, while the same key after a restore runs the hook again
([guest/linux-agent.md](../guest/linux-agent.md#hooks)).

### Readings of `ReclaimGuest`

- `drop_caches` writes `3`; `compact_memory` writes `1`; each step that blocks runs on a thread of its own and answers `timed_out`
  past its budget.
- `fstrim` sweeps the writable, trimmable `/dev` filesystems once per device, excluding scratch drives, as one line of bytes from a
  cursor, in ranges of 128 MiB (the VMM's discard cap). Outside a named round the least extent is 64 KiB.
- `stop_reclaim` turns off DAMON context 0 where one exists, else the `damon_reclaim` module where it is enabled, and answers
  `unsupported` where the guest has neither; a kdamond still running at the budget answers `failed`. It records the hold and the
  floor (the file pages at the stop). A module that was stopped before it is held as well, and answers `ran`: the pacer would start
  the reclaim again under the capture otherwise.
- The start's reclaim step runs only in an agent that is the guest's PID 1. Its context's scheme is DAMON sysfs's: `paddr`,
  action `pageout`, `nr_accesses` 0 to 0, a minimum age of the given age in aggregation intervals, the quotas and watermarks of
  the boot contract's reclaim module, and one `anon` filter that matches (so anonymous pages are left alone). A write the kernel
  refuses during the start is logged and the agent starts without reclaim.
- The pacer counts a reclaim's run in its looks since the start it saw, and the bytes given back between two looks; the first look
  of a run has no difference and is not quiet. The module is paced only once a look found it enabled, and once it is stopped it is never
  started again: the pacer starts a context over the module's range with the module's age. The module keeps the place where its
  quota ended the last pass; the run after it waits for a target that is gone, reads as enabled and takes nothing. A stop the pacer
  makes records the floor as a capture's stop does; a capture's hold keeps it from starting until the seed releases it.
- A seed's reclaim age is written to the context's scheme at the next look and committed at once where the context runs; where no
  reclaim runs at all, a seed's age starts the context then (once per guest run).

### Supervision beside the template's application

The supervision of named executions has liveness (TCP or HTTP), restarts with a 10 s pause doubling to 300 s and reset by a run of
600 s, and a SIGKILL 10 s after the SIGTERM of a liveness end. Its checks are held while the guest is frozen and from a
`before_checkpoint` run until the next `after_restore` run or 600 s past the run's wait. The template's application keeps its own
restart and checks its declared liveness the same way: the same probe, threshold, SIGTERM and SIGKILL 10 s later, the same holds,
and the initial delay again after a restore's seed; a liveness end counts as a failure for `on_failure`. It is not named in the
`supervised` list (see the application beside the core's processes).

### Readings of the diagnostics recorder

- Memory the kernel cannot reclaim is the workload cgroup's `anon + shmem + kernel` of `memory.stat` against `memory.max`, or the
  guest's `AnonPages + Shmem` against `MemTotal` where the agent made no workload cgroup. CPU busy is permille of all CPUs' time
  since the look before. A look samples whatever the watermark says when a kill is new, the memory guard acted or the workload's
  `memory.events` changed.
- A look below the watermark reads no process, for its cost; so a process's CPU in a sample is since the sample before, or since
  the process started where no sample saw it.
- The walk ranks processes by the resident pages of `/proc/<pid>/stat`, one read a process; a process that makes the list reports
  `rss_bytes` from the resident field of its `/proc/<pid>/statm`, as the memory guard reads it. **Found since** (issue 0060): the
  kernel reads its per-CPU resident counters unsummed for `stat` and summed for `statm` and `status`, so `stat` reads short by up to
  vCPUs x max(32, 2 x vCPUs) pages a counter (0.25 MiB at 2 vCPUs, 32 MiB at 64). A row keeps the `stat` count where its process
  ended before the second read. `smaps_rollup` is not read, for its cost on a process of many mappings.
- An answer that drains the sentries keeps 128 KiB for samples (512 KiB less the drain's 384 KiB); one that does not keeps 508 KiB.
  `kernel_tasks` counts as a sample's other parts do; its rows are given to one event sample and then forgotten.
- The answer's offer also names where each sentry's log was read to; one sequence of offers serves both, and a restore forgets the
  samples and offers but keeps the log cursors.
- The OCI runtime's index is parsed and listed by `SentryIndex` of `agentrun-sentry-control`, which the agent's diagnostics and
  the OCI runtime's lister both use; the writer stays in `agentrun-sentry-oci`, the only process that writes entries.
- The agent's own sentry is read in process. A drain asks it through the agent's connection and reads its log from the
  agent's ring, so the agent writes no entry of the OCI runtime's index and each record keeps one writer. It comes first in a
  drain, its cursor is `agent:<ring serial>`, and it is dumped where no container is named. Each look of a lease asks its
  `Health`, which paces its watchdog; with no lease no check runs.

### The agent's own sentry

- **Starts.** Starts run one at a time, under a lock that also holds the one user of a tenant with no root. That user is
  checked again under the lock, so two first executions as different users cannot both start a sentry. A boot start that
  fails is logged, and the next execution that finds no live sentry starts one. The boot start runs on the blocking pool, after
  the move into the workload's cgroup and before the listeners accept.
- **The binary.** The sentry beside the agent: the tools drive's where the agent runs from the drive, else the image's.
- **Leaders.** A process in the sentry has no guest PID: its leader is held under PID 0 and is never matched to an OOM kill of
  the kernel's log. An end for memory marks it through the platform instead, once the leader ended.
- **The view's stack.** The sentry's view stacks a second `AddBind` at a path over the first, and `RemoveBind` takes the top
  one, so the agent keeps, for each tenant path, the binds that entered there from the bottom up. A mount over a mount enters
  on top of the one it covers, whose bind below the bind point is then detached; the sentry keeps its copy, covered, so the
  covered mount shows again when the top one goes (a placeholder under an export). A bind leaves from the top of its path
  when its path left the view, or when its mount left the agent's table (not merely covered). Binds leave before any enters, the
  deepest paths first; then each enters, the shallowest first.
- **A mount over a mount in `mountinfo`.** The kernel makes the covered mount the parent of the one over it. The view's walk up
  from a mount steps through a parent at the same point to what that parent sits on; any other parent must be on top at its
  point.
- **A bind's propagation.** Each bind is made private in the stage before its remount, so a later mount or unmount at the
  tenant's place does not reach the sentry's copy through a peer group of the source; it becomes shared again where it lands
  below the bind point.
- **A start whose view fails** ends that start, so no process runs without a mount of its tree; the next execution starts
  another sentry. The availability cost is one failed execution; a process that ran with a mount missing could write into
  the directory under it.
- **A request's sync** runs after every mount-changing request, whether or not it succeeded, so a request that failed halfway
  leaves no view behind it. A view that did not follow fails a request that succeeded, with a retryable internal error; a
  request that failed keeps its own error, and the view's failure is logged.
- **The releases.** A disk, NFS or virtio-fs unmount releases its copy strictly; the force-detach of a live mount from before a
  restore, and the removal of a parked scratch path's tmpfs, release it detached. A sentry that is gone, or ends during a
  release or a sync, has nothing to release: its binds go with its end.
- **Paths of a sentry guest.** Every path a request names is a tenant path. A mount target, a made directory, a disk's
  attributes, the tenant's `/etc/passwd` and the existence of an export are opened from a descriptor of the tree with
  `RESOLVE_IN_ROOT`; a mount lands on the opened directory through `/proc/self/fd`. A strict unmount takes a path (a
  descriptor would hold the mount busy): it refuses one that passes a link, and unmounts with `UMOUNT_NOFOLLOW`. Uploads,
  downloads and stats resolve the same way; an atomic upload renames below its directory's descriptor. With the tenant's
  user namespace a disk root's owner is the tenant's user in the tenant's range, and a file an upload creates is the range's
  first ID, the tenant's root.

## Found while building Cloud Hypervisor's layered captures

### The memory form of each capture on Cloud Hypervisor

"The memory form of each capture" above left a Cloud Hypervisor node standing no memory writer, so every capture wrote the
guest's whole memory, while [vmm/cloud-hypervisor.md](../vmm/cloud-hypervisor.md#written-pages) carries layer captures, a cold
guest's zero baseline and the dirty log after a capture. **Reading taken**: a Cloud Hypervisor node stands writers as a
Firecracker node does, and the driver chooses what the VMM is lent:

- An image of a guest that runs on its boot's private memory is written as a layer at offset 0 over a zero baseline
  (`memory_zero_base`, the VMM's pagemap lent after it) into the checkpoint's `memory-ranges`, made empty at the boot memory
  plus the whole virtio-mem region: a sparse file with the bytes of a full image, after which the dirty log can start.
- A layer goes into the writer at its payload offset: the dirty log's pages where the log runs, the pagemap's private pages over
  the restore's source before it does, and, for a booted guest whose log never started, every present page over a zero
  baseline (a superset of what it wrote, which a layer over the earlier image may hold).
- Shared memory (a guest with filesystems), and a guest restored with no copy-on-write source, take no layer: the capture
  writes upstream's whole memory file and answers an image, whatever form the node asked, so the node seals no writer.
- A restore over a base with no layer (a writer stood on an image) maps the base as an image, its holes anonymous.
- A cold guest's first round records the dirty log before it asks, as the first capture does.

### The frozen cut on Cloud Hypervisor

[node/disks/chains.md](../node/disks/chains.md#frozen-cuts) says Cloud Hypervisor refuses both frozen cuts before the guest is
touched. The driver now has every step of one: `vm.pause`, the root's cut by `vm.local-cow-update` (switch) while the vCPUs
stand, `vm.resume`. **Reading taken**: a template publication's frozen cut runs on Cloud Hypervisor as on Firecracker. A
publication whose root chain stands on a served device reads the device through its pin, as "The chain a captured root
stands on" in [open-questions-node.md](open-questions-node.md) says. The persistent root-disk checkpoint keeps its own refusal
until its owner lifts it.

### What `memory: source` captures, and when

[artifacts/template-images.md](../artifacts/template-images.md#layers-from-a-sandbox) captures the source "with its disk in one pause"
for a publication with `memory: source`, and the layer encoder refuses an ext4 cut that was not frozen. **Reading taken**: the version's
images still come from the frozen cut. The publication then captures the source itself as the version's one startup checkpoint: its
memory and its disks in one pause, an online snapshot after which the guest runs on. No build sandbox boots. The checkpoint holds the
source's own disks (its version's lowers and its sealed upper), never the new version's images. A source with a scratch disk is
refused before the guest is touched. The registration records the checkpoint as produced by its source. A `boot` of such a version is
refused `unsupported_combination`, as its prepare already was. The cell knows no scratch disk of a sandbox, so that refusal comes from
the node. Warm boot stock is refused only where its build goes through a create's boot.

## Found while rendering a cold boot's reclaim, page reporting and kernel features

### Where the three rows go on the line

[guest/boot-contract.md](../guest/boot-contract.md#kernel-command-line) puts the kernel features "after the base" and gives no place
for DAMON reclaim and page reporting. **Reading taken**: both drivers render the base, then their own words (the init, the root, the
access times, `maxcpus=`, the hot-plug state, the lower stack, Android's word), then the three rows in the table's order: DAMON reclaim
(or `agentrun_reclaim_min_age_ms=` for a guest whose memory grows, where [contracts/guest-wire.md](../contracts/guest-wire.md#boot-arguments)
orders it after Android's word), `page_reporting.page_reporting_order=`, then the kernel features in their stated order. The init,
the agent and the kernel read each word by name, so the place only keeps every base word ahead of the node's.

### What "unless the base names it" leaves out of DAMON reclaim

**Reading taken**: each `damon_reclaim.*` word is left out where the base names its parameter, and the node adds the rest; the
monitored range's two ends are one choice, left out together where the base names either. A parameter is named as the kernel matches
it: the part before `=`, with `-` and `_` alike. A base that tunes one quota then still runs the reclaim the node's density counts on,
where leaving out the whole module would turn it off (`enabled` is `N` unless a word sets it). `min_age` is in microseconds: the
class's age times 1,000. The range spells out the guest's boot memory, which is its size: a guest whose memory grows takes the agent's
age instead, whatever the base names of the module.

### Which arguments name a kernel feature

**Reading taken**: a base names a feature where it names one of the parameters that turn it on or off: `mitigations` for
`cpu_mitigations`; `nowatchdog`, `nosoftlockup`, `nmi_watchdog` and `watchdog_thresh` for `lockup_detector`; `selinux`; `debugfs`;
`nopvspin` for `pv_spinlocks`. The single mitigation switches (`spectre_v2=`, `pti=` and the like) do not name `cpu_mitigations`: the
node still adds `mitigations=off`, the faster guest. The start reports a feature the base names as "named by the base" even where the
node file keeps it, since the base's word is what the guest gets. A sentry guest's line takes no `mitigations=off` from the features,
whatever its base: its start decides its mitigations.

### SELinux and debugfs of an Android guest

The page has an Android guest keep SELinux and debugfs "unless told otherwise", and every feature off "unless `true`". **Reading
taken**: `kernel_features.selinux` and `kernel_features.debugfs` left out of the node file follow the guest (off for Linux, kept for
Android); `false` turns them off on Android too, `true` keeps them on Linux. The other three features read the same on both.

### The class a restored guest's hello names

[vmm/jail.md](../vmm/jail.md#priority) gives a restored guest its class's age in its hello. **Reading taken**: a create
from a checkpoint takes the create's class; a resume of a paused sandbox the class its row keeps, or where the row keeps none the class
its own checkpoint describes; a restore of warm stock latency-sensitive, the class stock is sold as. The VMM of each runs at that class's
priority and under the sandbox's own limits, not the checkpoint's: the restore writes them before its vCPUs run. Every restored
guest's hello names an age, a latency-sensitive one's too: a snapshot of a best-effort sandbox holds the short age. A disk-only checkpoint booted cold takes the age of
the class its description carries, as its jail takes that class's priority.

### Bounds of a class's reclaim age

[inventories/settings.md](../inventories/settings.md) gives `classes.*.reclaim_min_age_ms` defaults and no range. **Reading taken**:
the node file is refused at start for an age below 1 ms or above a day (an age of 0 pages out every file page it samples). A class's
section that names no age keeps its class's own: a `[classes.best_effort]` section that sets only limits keeps 5,000, not the 30,000 a
section of no class would take.

## Found while deciding Firecracker's features by their proofs

### When the start proofs run

The [feature matrix](../vmm/host-qualification.md#feature-matrix) names a proof for each Firecracker feature it does not probe from
the kernel or the binary, and step 9 of [node/control-process.md](../node/control-process.md) probes the host, but no page says
when a proof that boots a VMM runs or whether its answer outlives the start. **Reading taken**: at step 9, once the binary passes
its own probes (`firecracker`, `firecracker_vm_ahead`, `firecracker_threads_ahead`), the proofs that need no node host run at once,
each on its own thread in its own directory under `<system_dir>/proofs/`: `firecracker_tap_queue`, `firecracker_memory_runs`, `firecracker_discard`,
`firecracker_direct_io`, `firecracker_read_advice`, `firecracker_rounds`, `firecracker_pagemap` and `firecracker_pmem_device`. A
feature set `off` runs no proof, and a required one always runs its proof. A proof whose kernel precondition is absent
(`PAGEMAP_SCAN` for the pagemap) does not run, and the precondition's finding is its answer. Each answer is that feature's probe
in the step's one decision: one `capability decided` line each, a required feature or one set `on` whose proof fails refuses the
start, and `auto` takes the answer. The vCPU cgroup, memory device and memory hotplug proofs need the node's VMM host and stay
after the driver is composed. The TAP queue proof needs a TAP that touches no namespace of the node: the control process makes
one in a network namespace of its own that no path names, which the queue holds, so both go when the last copy closes. The
proof's VMM inherits a copy at whatever number it has and names it `fd:<N>`; another proof's VMM spawned at that moment may
inherit it too, and closes it when it ends. With `vmm.firecracker.kernel` a VM starts on the queue; without one, which a node
whose templates name their kernels may lack, the proof ends once the VMM takes the NIC (a binary without inherited queues refuses
it, as no interface name holds `:`), so a required proof never refuses a node for want of a kernel to prove on.

### How long a proof's answer is kept

**Reading taken**: an answer that held is kept under `<system_dir>/proofs/`, keyed by the binary and, for a proof that boots a
guest, the guest kernel and the tools drive (each by path, size and modification time), by the host kernel's release and
version, and by the module that serves its KVM (`kvm_pvm`, `kvm_intel` or `kvm_amd`: one host kernel can hold them all). A later start takes the kept answer without running the proof. A failure is not kept: a passing failure (a loaded host,
a VMM slow to listen) is proved again at the next start instead of keeping a feature off or the node refused. A host that fails
for good pays its proofs' time at every start. One refusal is kept, that of a guest kernel: the guest took the request to plug
or unplug a step of memory and not one block moved, as with a kernel that lacks the option. A step that moved in part, and a guest
that plugged nothing on Cloud Hypervisor, which does not say whether the guest had booted, are proved again.

### The guest of the rounds proof

[vmm/firecracker.md](../vmm/firecracker.md#dirty-page-rounds) proves rounds on a probe VM and names no guest for it.

**Reading taken.**
- The probe VM has 1 vCPU and 128 MiB with dirty-page tracking on. It boots on `vmm.firecracker.kernel`, with the tools drive as
  its root where the node names one, else on the kernel alone.
- Every proof guest's command line carries `i8042.dumbkbd`.
- The proof harvests once, through the same lent set a running migration's round uses, right after `InstanceStart`. That set holds
  the pages the start wrote, so it does not wait on the guest's boot.
- It passes when the set decodes, covers the guest's memory, and names a written page.
- The pagemap proof restores a VM from that guest's snapshot, with `PUT /written-pages` `pagemap` and tracking on, and harvests it
  once after a 100 ms window. That harvest scans pagemap and moves the VM to the dirty log.
- A harvest that names no written page is taken again after another 100 ms window, within 2 s in all.
- A third VMM then loads the snapshot paused and starts the dirty log (`PUT /written-pages` `dirty_log`).

**Found since.**
- On x86_64 the guest's AT keyboard probe held its boot idle for about half a second (issue 0053).
- The earlier reading harvested twice, once while the guest ran and once with it paused, and asked each set for a written page.
  That idle window failed its second harvest on a host that takes rounds.
- A fault-injected Firecracker, with KVM's log dropped from every harvest after the first or from a paused VM's harvest, passed
  that two-harvest proof too: a page the VMM's devices wrote filled the second set (issue 0053).
- A guest moved by rounds on that binary lost 68 to 125 pages.

So no proof that only counts written pages shows that a harvest keeps the log recording, or that a paused VM's harvest holds its
last window. Both are properties of the binary and the kernel. What shows them is a test that moves a guest by rounds and compares
each of its pages with the paused guest, and the rounds differential scenario. The proof only shows that the binary takes a set
from a running VM.

### Which proof decides `lower_dax`, and what a proved feature turns on

**Reading taken**: `lower_dax` ("the VMM attaches pmem") takes the answer of the `firecracker_pmem_device` proof. **Found since**:
a proof that only booted a VM with a read-only pmem device over a 2 MiB loop device held on the nested aarch64 host (Lima `vz` on an
Apple M3, Linux 7.0 as the guest's hypervisor), where a guest that runs a program from a read-only pmem device mounted with DAX ends
its VMM: `KVM_RUN` fails with `ENOSYS` ("KVM failed to emulate an instruction") at the first exec from the device. The same image runs
without DAX, and with DAX over a writable pmem device. A lower image is shared by every guest over it, so it is never attached
writable. The access is the guest kernel's `IC IVAU` on a page no stage 2 entry maps, which the VMM now skips
([vmm/firecracker.md](../vmm/firecracker.md#cache-maintenance-on-read-only-memory)). **Reading taken**: the proof boots a guest from the tools drive attached as a read-only pmem device over a loop device,
mounted with DAX; the guest's init, run from the device, runs one more program from it and exits, the kernel reboots, and the VMM
must exit cleanly within 30 s. Both capabilities take that answer, since a served image as pmem is mapped the same way; a node with
no tools drive runs no such proof and attaches no pmem. Its answer is kept under a name of its own, so an answer an earlier proof kept
is not read. Read advice is proved by a VMM that keeps `random` advice asked before any load,
and direct I/O by a VMM that holds a 1 MiB loop drive `O_DIRECT`. A proved feature only allows its path. Proving rounds or the
pagemap does not turn dirty-page tracking on: a node whose snapshot mode loads its VMs untracked (`anon`) takes no rounds and lends
no pagemap, whatever the proofs found.

## Found while splitting a Cloud Hypervisor VMM's end

### Who ends a stocked Cloud Hypervisor VMM's KVM VM

[vmm/README.md](../vmm/README.md#process-pool) says a process with a KVM VM exits only once the kernel has torn the VM down. A
Cloud Hypervisor VMM holds its VM's last descriptor, so its last thread ends the VM, and every VM's end on the host takes one RCU
barrier in turn: under a burst of kills a VMM's exit took 44 ms at the median, and the kill waits for that exit. **Reading taken**: a
stocked VMM's build copies its VM's descriptor through the VMM's pidfd (`pidfd_getfd`) once the VM is made ahead, and keeps the copy
only where `/proc/<pid>/fd` names exactly one `anon_inode:kvm-vm` and the copy reads back as one. A VMM not held at its build (spawned
inline or adopted) is held at its kill, by the same scan, before its `SIGKILL`. The release hands the copy to one of 32 closer threads,
so no kill and no release waits for the VM's end, and closes that run together share the barrier. A VM that is not found or not copied
(no ptrace right over the VMM, a kernel before 5.6) ends in the VMM's exit, as before, logged at debug level: a hold never fails a
build or a kill. The kill still waits for the exit, at most its 2 s bound: the slot, the transit generation and the charge are released
only at the exit, so a kill that answered at the signal would starve a burst's next creates.
