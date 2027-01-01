# The jail: accounts, rulesets, cgroups, seccomp and CPU templates

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | What confines one VMM: how it is spawned, its account, its filesystem ruleset, its descriptors, its run directory, its cgroup leaf and vCPU child, its priority and limits, its seccomp filters, its network namespace, and the CPU template it runs under |
| Owner area | vmm |
| Depends on | [vmm/README.md](README.md), [security/isolation.md](../security/isolation.md), [node/network/topology.md](../node/network/topology.md), [lifecycle/resize.md](../lifecycle/resize.md) |

## Spawn

The control process starts a VMM with `clone3(CLONE_VM | CLONE_VFORK | CLONE_FILES | CLONE_CLEAR_SIGHAND | CLONE_PIDFD | CLONE_INTO_CGROUP)`. The child shares the control process's
descriptor table, so the clone copies none of it. The child then:

1. enters its network namespace (the node's empty namespace, [Network namespace](#network-namespace)),
sets `no_new_privs`, and restricts itself to its filesystem ruleset;

2. takes a table of its own with `close_range(bound, ~0, CLOSE_RANGE_UNSHARE)`, which copies only the
numbers below `bound`;

3. sets its standard descriptors, and gives each descriptor it inherits the number it is given (3 to
34: a jail's TAP queues from 3, then the vCPU cgroup descriptor for a resizable VM);

4. closes every other number below `bound`;

5. sets its directory, takes its account, and calls `execve` with an empty environment and, for Firecracker, the flags
`--enable-pci --create-vm-ahead --threads-ahead` ([vmm/firecracker.md](firecracker.md#vm-created-ahead)).

The parent holds a pidfd, which no reused pid can match. Creation inside the cgroup avoids the global
lock that a write to `cgroup.procs` takes.

What a child is given waits in a **spawn block**: low descriptor numbers the control process reserves
once at its start, each close-on-exec and none empty:

| Numbers | Hold |
|---|---|
| 3 to 34 | `/dev/null`: the numbers a child is given descriptors at |
| 35 | The shared `/dev/null`, the source of every standard descriptor |
| 36 on | Slots: a spawn leases one per descriptor it gives, copies the descriptor in, and puts `/dev/null` back when the clone returns; a spawn that finds too few idle slots waits for one |

A spawn's bound is its highest slot, so every child makes a table of 64 entries whatever the control
process holds. A spawn that gives more than 32 descriptors is refused before any process exists. The
control process reserves 2 slots per thread that can spawn at once. Evidence (sandbox-lab):
historical measurement on a shared host: at 10,000 descriptors held, a spawn returned in about
113 µs against 773 µs for a copy of the table.

## Account

| Item | Rule |
|---|---|
| User and group | `vmm.<backend>.account_base` (1,879,048,192) plus the VMM's process ID: an account of its own per VMM, above the ranges systemd gives people and containers |
| Groups | `agentrun-vmm` (`account_group`) and `/dev/kvm`'s group |
| Mask | `077` |
| Capabilities | None once it leaves user 0; the child reads them back with `capget` and fails the spawn where a set is not empty |
| Core dumps | `vmm.<backend>.core_dumps` (default on); off sets a core limit of 1 byte, so the kernel writes no core (a VMM's core holds its guest's memory) |
| Reclaim | At start, reclamation gives back what ended VMMs' accounts own |

The start-up probe refuses a node whose binary, kernel, `/dev/kvm`, `/dev/userfaultfd` (where used) or
node directory such an account cannot use, or whose `fs.protected_hardlinks` or
`fs.protected_symlinks` is off. The account allocator is best effort and adds no hot-path cost.

## Filesystem ruleset

Every VMM is held to a Landlock ruleset of its own, applied in the spawn child before `exec`. **Landlock is required**: a kernel below ABI 4 fails
host qualification, and there is no setting that runs a VMM without a ruleset ([D-18](../decisions/register.md#deviations-from-sandbox-lab)). The
ruleset uses the kernel's ABI up to 6 (from ABI 6, abstract Unix sockets and signals are scoped too). It grants no TCP port, so every
TCP `bind` and `connect` of a VMM is refused: a second wall behind its [empty network namespace](#network-namespace), which alone holds UDP:

| Grant | Access |
|---|---|
| The VMM binary | Execute |
| The guest kernels, the tools store, the decoded store and the assembled images of each data directory, and the first data directory's scratch bases | Read |
| The CPU profile directory (Cloud Hypervisor, on a node with a catalog) | Read |
| `/dev/kvm`; `/dev/urandom` (Cloud Hypervisor); `/dev/userfaultfd` where the node pages guests | Open |
| The VM's run directory | Read, write, the `ioctl`s of the device nodes there; make files only in `vmm/` |
| The VM's delta directory | Read and write its own files, the `ioctl`s of the device nodes there; make files only in its `capture/`, and only Cloud Hypervisor. `capture/` is lent to the VMM's account only while a capture's request runs |
| The VM's own display directory, `<node.run_dir>/display/<backend id>/`, on a node of desktop guests (Cloud Hypervisor) | Read and write; it makes no file there |

The ruleset reaches no `/proc`: a pagemap is passed as a descriptor the node opened. A VMM opens what it
restores (its memory base, the state it loads, a disk's base) and what a capture writes in its `vms/<id>` of
its shard's delta root, through hard links or made there ([Run directory](#run-directory)), so neither crosses
filesystems where the system directory and the data directories are apart; its control directory in the system
directory keeps its sockets and logs. A file is made readable by `account_group` the first time a VM uses it; the ruleset, not
the mode, decides what a VMM reaches. A rule names only a path that exists when its VMM is spawned, so
the start makes each store of the Read row that is missing before it spawns any VMM: a stocked VMM is
spawned before the node first fills a store, and could not read one made after it.

The ruleset is fixed before `exec`, so it names each delta directory exactly. A VMM spawned for its VM
gets that VM's chain directory. A VMM spawned before its VM is known (the stock, or a start that takes its
process before it lays its disks out) gets `vms/<backend id>` of every delta root, made at its spawn,
user 0's and `0755`, each with its `capture/`; the start lays its VM out in one of them and the others go
when it takes the process. A start that knows only its chain directory never takes a stocked VMM: no
ruleset grants `vms/` itself, so none reaches another VM's files.

The VMM opens a block device only through a node the node made where its ruleset grants `ioctl`s (it asks
the device's size and identity by `ioctl`, and makes no node itself): each served device's alias in the
chain directory becomes a node of the device in place, user 0's and readable by `account_group` (`0440`),
when the VM is given to its VMM; a Cloud Hypervisor restore's memory device is a node of its own as
`restore/memory-ranges`, readable by the restoring VMM's own group alone; a Firecracker restore's memory
device is a node in the run directory. A data directory must therefore not be mounted `nodev`.

## Descriptors

The child sets `RLIMIT_NOFILE`, soft and hard, to `network.ingress.max_sandbox_connections` (959) plus
1,024 (a constant: 1,983 in all at the defaults): every owner-ingress session is one connection to the VMM's
vsock socket, and one descriptor of the VMM; the rest covers devices, listeners, the node's own agent
connections and the streams that have named no port yet. A VMM sizes its descriptor table to its limit as it starts and keeps it in kernel memory for its life, so the
limit is never inherited from the control process (whose limit of 1,048,576 would give every VMM an
8.5 MiB table). A spawn whose limit would not cover a descriptor it gives is refused.

## Run directory

| Path | Owner | Holds |
|---|---|---|
| `vms/<id>/` | user 0, `0711` | The VM's sockets (moved there by the node), `owner.json`, drive symlinks, device nodes, `vmm.log` |
| `vms/<id>/vmm/` | The VMM's account | Where the VMM makes its API socket and log at start; the node moves each into `vms/<id>` (Firecracker: before the guest runs; Cloud Hypervisor: when its boot or its restore answers) and removes `vmm/`. Each is checked once it is moved, where the VMM cannot change it any more: a socket, or a regular file with one link, of the VMM's account. Anything else is removed and the VM refused |
| `vms/<id>/restore.memory-device` | user 0, readable by the VMM's group | Firecracker: a node of the memory device a restore maps |
| `<delta directory>/capture/` | user 0, `0700`; the VMM's account while a capture's request runs | A capture's outputs. The directory is in the checkpoint's shard, so nothing a capture writes crosses filesystems; a checkpoint on another filesystem refuses the capture before the pause. **Cloud Hypervisor** (`config.json`, `state.json`, and `memory-ranges` where no layer is lent): the VMM makes each itself with `create_new`, so the node can neither make it first nor link one in, and each moves into the checkpoint by a rename. The node takes the directory back to user 0 before it moves anything; a file moves only where it is regular, has one link and is the VMM account's, else the capture fails; each moved file becomes user 0's, and anything else is removed. **Firecracker** (the state file, and the memory file where no layer is lent): the node makes each empty in the checkpoint, gives it to the VMM's account and hard-links it in; the VMM opens each by that name and makes nothing there. When the request answers, the node takes the directory back to user 0, removes the links and gives each file back to user 0 |
| `<delta directory>/restore.vmstate`, `restore.memory` | The checkpoint's, readable by `account_group` | Firecracker: the checkpoint's state file, and a memory image that is not layered, hard-linked in for `PUT /snapshot/load` (in the checkpoint's shard, so no link crosses filesystems) and removed when it answers |
| `<delta directory>/<alias>` | user 0, `0440`, `account_group` | A node of each served device a chain stands on (an immutable root base, a shared lower, a memory device), made in place of the alias the layout links |

## Cgroups

The node owns `/sys/fs/cgroup/agentrun-<node id>-<8 hex of the system directory>/` under the root
cgroup, with `cpu` and `memory` required and `io` and `pids` as `vmm.cgroup_io` and `vmm.cgroup_pids`
decide (`auto` where delegated): they are enabled down to the leaves at every start, before any VMM starts.
`io` makes the kernel count what each VMM reads and writes, and sets no limit: a disk limit belongs in the VMM's own
token buckets, where the guest sees a slow disk and the VMM's other threads run on. `pids` bounds each leaf to 1,024
tasks (`pids.max`), several times the threads of the largest VMM, so that a VMM that runs away fails inside its own leaf.

| Group | Holds | Weight and limit |
|---|---|---|
| `vms/` | Every VMM | `memory.max` the node's schedulable memory |
| `vms/<backend id>/` | One VMM process | `cpu.weight` 1000 from when the leaf is made until its VM's guest answers, or 2 s after the claim at the latest; then 100 per vCPU of the size (1 to 10000). A best-effort VM gets `cpu.idle = 1` at its claim. `memory.max` (below) |
| `vms/<backend id>/vcpus/` | A resizable VM's vCPU threads, threaded, with `+cpu` in the leaf's `subtree_control` | `cpu.max` `vcpus × 100000` per `100000` µs |

1. At start the node creates the tree, proves `clone3` into a leaf of it (a child that ends at once, whose group the kernel
tells before it is reaped; a host that refuses it fails the start with the kernel's error and the leaf's path), and sets `vms/`
`memory.max`.

2. A leaf pool keeps `pool.process.ready_leaves` (1024) empty leaves for inline spawns; a pooled spawn
makes its own. The depth is measured: in bursts of 4,096 restores 32 at a time, 4 ready leaves gave 756
restores a second and 1,464 restores that waited more than 20 ms; 1,024 gave 840 and 654; 2,048 gave 860
and 191 (M-45). A leaf holds 0.2 to 0.9 MiB of per-CPU kernel memory, so the stock costs up to about 0.9 GiB
on a 240-CPU host; the kernel makes about 1,000 leaves a second.

3. The pool thread works in a fixed order each pass: it writes every CPU share that is due, removes at most one
retired leaf, then makes at most one leaf, so the starts behind an answered guest get its CPU first and a burst of
teardowns never holds back the leaves a create
waits for. It sleeps until its next work falls due; an answered guest, a best-effort claim, a take and a
retirement wake it at once. Each write runs outside the lock a create takes, and one that panics is a failed one. A removal retries every 200 ms, up to 50 times; a leaf whose VMM was killed and not seen to exit has 5 s to empty first. Writing
`cpu.weight` costs 43 to 45 us at the median and up to 171 us at p99 on 240 CPUs, which is why it is
written off the create's path; making a leaf 428 to 446 us at the median (M-51). The pool thread gives every
leaf it makes `cpu.weight` 1000; a leaf a create makes for itself gets it from the pool thread a moment
later, and a leaf the process pool's refill makes gets it in the refill. A claim records the share the VM is
owed and its deadline, 2 s from the claim; a best-effort VM's is due at the claim itself, so that it never competes with the
starts beside it. When the driver reports the guest's answer (a restore's or a cold
boot's agent answer), the pool thread writes the owed share; at the deadline it writes it anyway. Adoption
writes an adopted VM's owed share at once ([D-50](../decisions/register.md#deviations-from-sandbox-lab)). A
leaf whose VM ended is skipped; a failed write is counted (`vmm_cpu_shares_unwritten_total`) and the leaf keeps its weight. Measured (M-311): with
the leaf at 1000 until the answer, 99.5 to 100 % of 1,000 creates answered within 1,000 ms against 77.5 to
90.7 %; a weight of 10000 was no faster.

4. The driver writes a leaf's `memory.max` on the create's path, before the guest runs, through a descriptor
of the file that the control process opened when it made the process, so the claim walks no path of the
cgroup filesystem (an open by path took 3.6 to 4.5 ms of each create in a burst of 1,000; a leaf whose file
did not open is written by path): the guest's
memory plus the resident overhead (`capacity.overhead.memory_base_mib`,
`memory_per_guest_gib_mib`, `memory_per_vcpu_mib`) plus `capacity.memory.vmm_page_cache_mib`
(128), and on a PVM host the room of the guest's shadow page tables ([pvm.md](pvm.md#memory)). The page cache allowance is measured: a limit of the guest's memory plus 128 MiB held a guest
that wrote 900 MiB; a limit of 256 MiB made the kernel end the VMM; a `memory.high` froze the guest for
90 s (M-48). The node sets no `memory.high` on a VMM leaf. Under `vmm.capture_writes = buffered` a capture
raises the limit by the guest's memory before its pause and gives it back once the capture file is
written back. A grow raises it before the guest is plugged
more; a shrink lowers it once the guest gave the memory back, never below `memory.current`.

5. **A leaf is never reused**, because page cache stays charged to it.

6. A resizable slot's leaf gets its `vcpus` child when the leaf is made; the node opens the child's
`cgroup.threads` for writing and the VMM inherits it ([vmm/firecracker.md](firecracker.md#vcpu-threads-in-a-prepared-cgroup)).
The driver writes the child's `cpu.max` for the VM's size at the claim, after the leaf's `memory.max` and
before the VM is configured, on a boot and on a restore alike: the vCPU threads enter the child as the VM
boots or loads, so no guest instruction runs uncapped, and a VM whose cap cannot be written does not start
(`not_applied`). A resize writes it again ([lifecycle/resize.md](../lifecycle/resize.md#what-a-resize-does)).
Adoption writes it for the size the owner manifest records, as it writes the owed share: a control process
that ended between a cap's write and the record of its size left a cap of another size. A cap an adoption
cannot write is logged, and the VM is adopted.

### Per-vCPU cgroups

Each vCPU thread of a resizable VM moves itself into the `vcpus` child before its first instruction,
so `cpu.max` caps the guest's vCPUs at its size while the VMM's own threads stay outside the cap. A
hard CPU cap uses `cpu.max`. **No CPU is pinned.**

## Priority

A sandbox's class maps to the VM's priority:

| Class | CPU share | `oom_score_adj` | Guest reclaim age |
|---|---|---|---|
| `latency_sensitive` | Weighted by vCPUs | 500 | 30 s |
| `best_effort` | `cpu.idle` | 900 | 5 s |

The CPU share is applied by the pool thread, off the create's path, once the guest has answered or 2 s after
the claim, and a best-effort VM's at its claim; until then the leaf holds `cpu.weight` 1000, so the VMM a create waits on
runs before guests that already answered; the OOM score on the claimed
process, on the create's path, only where it differs from the one its stock's build gave it (500), since each write takes one lock
of the whole kernel; the reclaim age on a cold boot's
command line, and in the hello of every restored guest. A best-effort VMM raises the run-queue wait
of processes outside the node's tree on a kernel that preempts lazily, so the control process warns at
start of such a kernel, names `preempt=full` as the repair, and exports the mode (`host_preemption{mode}`); `scripts/doctor.sh`
says the same. It refuses nothing: the cost is latency. The priority and the limits are outside a checkpoint's compatibility: a restore
takes those of the sandbox it starts.

## Limits

A VM's ceilings are token buckets (bytes and operations), each holding `burst_secs` of its rate, from
the sandbox's limits that every start carries. A bucket gives its rate whatever the pace of the requests: an idle time
fills it once, and no fraction of a token is lost between two requests.

| Limit | Device | Boot | Restore |
|---|---|---|---|
| Disk | The rate limiter of each writable drive: the root and each writable data disk | Drive configuration | A drive update after the load, before the vCPUs run |
| Egress | The transmit limiter of each NIC | NIC configuration | A NIC update after the load, before the vCPUs run |

A restore writes whole each limiter the sandbox has otherwise than the checkpoint; a bucket the sandbox does not have is
written empty, so a checkpoint's limits never outlive it. Where the checkpoint's bucket is the sandbox's, or neither has a disk
or an egress bucket, the restore sends no limiter request for it: Firecracker restores a device's limiter with the device. The
time since the checkpoint counts as idle time of its bucket, by the wall clock, so a start of a template's checkpoint has a
full bucket even where the template's guest had spent its own, and a guest that is paused and resumed at once wins no credit.
Such a start sends no limiter request, two VMM API calls fewer before its vCPUs run. Cloud Hypervisor makes a disk's limiter
anew at each restore, full. A live change of
limits writes every limiter either side has. A node limits the transmit side of a guest's bandwidth only.

## Seccomp

Each VMM runs its upstream release's built-in seccomp filters with the additions each change states
([vmm/firecracker.md](firecracker.md), [vmm/cloud-hypervisor.md](cloud-hypervisor.md)). A pooled VMM's
threads made ahead install their kind's filter as the process starts; no rule is added for it. The node
never passes a custom or empty filter. In summary:

| Backend | Thread | Added | Removed |
|---|---|---|---|
| Firecracker | VMM | `ioctl(PAGEMAP_SCAN)`, `flock`, `ioctl(BLKROGET, BLKGETSIZE64, BLKGETDISKSEQ)` | `ioctl(KVM_GET_PIT2)` |
| Firecracker | API | `fcntl(F_DUPFD_CLOEXEC)` | — |
| Firecracker | Block worker | `flock`, the three identity ioctls | — |
| Cloud Hypervisor | VMM | `flock`, `fstatfs`, `ioctl(BLKROGET, BLKGETDISKSEQ)`, `ioctl(PAGEMAP_SCAN)` | `ioctl(SIOCSIFHWADDR)`, `ioctl(FICLONERANGE)` |
| Cloud Hypervisor | Virtio input worker | The common virtio rules plus `recvfrom`, `sched_getaffinity`, `set_robust_list` | — |

## Network namespace

No VMM runs in the host's network namespace. A VM with a network inherits copies of its jail's TAP
queues and runs in the node's one empty namespace; the TAP lives in the hub ([node/network/topology.md](../node/network/topology.md#the-hub)).
A VM with no network runs in the same empty namespace, `ariso-<tag>`, which holds only loopback,
down. The control process makes it at its first start, binds it under `/run/netns`, and opens the
same one at every later start, so VMMs that outlive a restart stay in it. Adoption refuses a VMM whose
`/proc/<pid>/ns/net` is another.

## CPU templates

1. A node with no `cpu.templates` derives one template from its host CPU identity; nothing applies
it: the guest sees the host CPU.

2. A node with a catalog asks its driver once, at start. The Firecracker driver reads the host with
Firecracker's CPU template helper (`template dump`); the Cloud Hypervisor driver asks `/dev/kvm` for
its supported CPUID (`KVM_GET_SUPPORTED_CPUID`), the MSRs it saves for a vCPU
(`KVM_GET_MSR_INDEX_LIST`) and its feature MSRs with their values (`KVM_GET_MSR_FEATURE_INDEX_LIST`,
`KVM_GET_MSRS`); off x86_64 Linux it refuses the catalog. A catalog file is in the helper's format on
either backend. The control process reads the files once, before it composes its driver, and
`agentrund --check` reads them too: a file that cannot be read or parsed refuses, naming it.

3. The node qualifies every template the host presents. A create pins the one that contains all the
others; none, or two maximal ones, refuses the start, naming each template's file, its digest and
why the host does not present it. The node states the set it qualified at its start; nothing asks
the driver again.

4. Firecracker gets the pinned body with `PUT /cpu-config` before every cold boot, the catalog
file's body as it was written, and the driver refuses a digest it did not qualify.

5. Cloud Hypervisor gets each qualified template as a CPU profile file named by its digest, named as
the create's `cpus.profile`; a profile names every register of the host's KVM. A snapshot and a
node that disagree on whether the guest has a profile refuse the restore.

**Cloud Hypervisor profile files.** The VMM builds a guest's CPUID from its KVM's supported CPUID and
clears every register no adjustment of the profile names, so the node renders each qualified template
against what its own KVM reported, and a profile is this node's alone (a restore names the file of the
node it runs on). Each register of the supported CPUID gets one adjustment `(host & mask) |
replacements`: a register the template constrains keeps the host's bits where the template has `x` and
takes the template's elsewhere; every other register is kept whole (`mask` all ones). An inverted bit
the template states as 1 and the host lacks reads as 0: the VMM refuses a bit its host lacks. An MSR the
template constrains is adjusted the same way, and every MSR of the index list and of the feature list is
required. The files are in `<node.run_dir>/cpu-profiles/` (user 0's, `0755`), each
`<hex of the digest>.json` (`0444`), written by a rename at every start; a file of a template no longer
qualified is removed. The driver makes the directory before it spawns any VMM, as a ruleset names only
what exists at its spawn.

A CPU template is named by the SHA-256 of its canonical body. A checkpoint restores only on a node that
qualified its CPU template, and under that template, also where the node pins another. A cold boot over the disks of a
pause runs under the node's pinned one, which the sandbox's record then states.

### Template content and containment

**Representation.** A template is a set of KVM capabilities, a map from (CPUID leaf u32, subleaf u32, register `eax`, `ebx`,
`ecx` or `edx`) to bits, and a map from MSR address u32 to bits. Bits are a width (32 for CPUID, 64 for an MSR), a mask of
specified bits and a value; their text is an optional `0b`, then one character a bit, most significant first: `0`, `1`, or `x`
for unspecified. An `x` is never read as 0; a wrong width or another character refuses the catalog.

**The field policy.** A register outside the policy is never comparable, so a template that constrains one is presentable
nowhere (it fails closed):

| Kind | Registers | A host presents the template where |
|---|---|---|
| Numeric | CPUID `(0x0,0,eax)`, `(0x8000_0000,0,eax)` | The template's value is at most the host's |
| Identity | `(0x0,0,ebx/ecx/edx)` (the vendor), `(0x1,0,eax)` (family, model, stepping), `(0x4000_0000,0,ebx/ecx/edx)` (the hypervisor signature) | The values are equal |
| Bitmask | `(0x1,0,ecx)`, `(0x1,0,edx)`, `(0x6,0,eax)`, `(0x7,0,ebx)`, `(0x7,0,ecx)`, `(0x7,0,edx)`, `(0x7,1,eax)`, `(0x8000_0001,0,ecx)`, `(0x8000_0001,0,edx)`, `(0x8000_0007,0,edx)`, `(0x8000_0008,0,ebx)`; MSR `0x10a` (`IA32_ARCH_CAPABILITIES`) | Every bit the template requires (specified and 1, less the exempt bits) the host specifies as 1 |

Left out on purpose: leaves `0x2` and `0x4` (cache descriptors), `0xb` and `0x1f` (topology, which KVM lets no template
override), `0x8000_0002` to `0x8000_0004` (the brand string), `0xd` (bitmaps mixed with sizes) and `(0x8000_0008,0,eax)` (two
widths in one word). A Numeric or Identity register must be wholly specified or wholly `x`; a partial one refuses the catalog.

**Inverted bits.** As a template enters, the bits whose 1 means *less* are forced to 1 and exempt from the host check: CPUID
`(0x7,0,ebx)` bits 6 and 13 (`FDP_EXCPTN_ONLY`, FPU CS/DS deprecated) and MSR `0x10a` bits 2 and 19 (`RSBA`, `RRSBA`).

**Presenting and containing.** A host presents a template where, for every register the template does not leave wholly
unspecified, the register is in the policy, the host has it, and its kind's rule above holds, and every KVM capability the
template names is the host's; otherwise the answer lists each exclusion. Template A is contained in B where B presents A.

**The digest** is `sha256:` and the hex SHA-256, over the normalized template, of `cpu-template\0`, then for each capability in
sorted order `kvm\0<name>\0`, then for each CPUID entry in ascending (leaf, subleaf, register) order `cpuid\0`, the leaf and
subleaf as big-endian u32, the register name, `\0`, the bits' text and `\0`, then for each MSR in ascending order `msr\0`, the
address as big-endian u32, `\0`, the bits' text and `\0`. The derived template of a node with no catalog is
`sha256:` and the hex SHA-256 of `cpu-host\0` and the host's CPU identity, with no content.

**Qualification**, in order: normalize every entry; validate it; refuse duplicate digests; qualify every entry the host
presents; none qualified refuses the start; of the qualified entries, those no other contains are maximal, and exactly one must
be, which becomes the pinned template (otherwise the start is refused as ambiguous). An unreadable host CPU with a catalog
refuses the start.
