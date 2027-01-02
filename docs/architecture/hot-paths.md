# Hot paths

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | Each hot path (create, restore, exec, guest I/O, network, teardown, placement): what it may not touch, the mechanisms that keep it fast, and the optimizations it keeps from sandbox-lab with their evidence |
| Owner area | architecture |
| Depends on | [AGENTS.md](../AGENTS.md), [architecture/budgets.md](budgets.md), [implementation/benchmarks.md](../implementation/benchmarks.md) |

## What no hot path touches

| Forbidden | Instead |
|---|---|
| A control store read or write | The catalog, the policy snapshot, kept reads; durability only where data is published |
| A synchronous persistence barrier (fsync) on a node | Shards run `synchronous=OFF`; a host reset ends the guests with it |
| An RPC round trip to a coordinator | Offline-verified tickets; node-local idempotency; facts streamed by nodes |
| A wait on another sandbox's node | Bounded dispatch tasks; one grant per create |
| A per-request allocation of shared state | Immutable snapshots behind atomic pointers; sharded tables on cache lines of their own |

## Paths

| Path | Mechanisms | Page |
|---|---|---|
| Create | Take-first; no store write; fair admission in memory; a sample of 4 nodes; the node's ledger under one lock beside its writer; pre-built slots and devices; a VMM process pool whose processes hold their KVM VM and the threads every guest has, each under its filter; a VMM's leaf at ten times a vCPU's weight until its guest answers | [lifecycle/create.md](../lifecycle/create.md) |
| Restore | The root carries what a cold restore reads first; one shared base mapped in pieces, with or without layers; the base's data runs told in the load and found once per file, so no VMM seeks the base; the base's data pages found once per file for the run table; a published layer keeps its seal's runs whole; run cap `max(1024, bytes / 4 MiB)`; joins of 4 pages; memory and disk devices started ahead of demand where the driver resizes (128 of each kind), else taken from the stock of added devices; a memory device read around its faults by the node's 128 KiB, and a page at a time where 64 or more unanswered restores share it; readahead and hedging; no hash of payloads | [node/memory/layers.md](../node/memory/layers.md), [artifacts/remote-reads.md](../artifacts/remote-reads.md) |
| Exec | One framed vsock connection; idempotency in memory; birth threads; no per-call log | [guest/linux-agent.md](../guest/linux-agent.md) |
| Guest I/O (disk) | A local COW writer in the VMM over an immutable base; direct I/O for served disks; a cut that drains nothing beyond 150 ms | [node/disks/README.md](../node/disks/README.md) |
| Guest I/O (remote) | Demand never queues behind background work; write-behind; a chunk crosses once; no guest read waits on a disk write or a budget | [artifacts/remote-reads.md](../artifacts/remote-reads.md#the-request-scheduler) |
| Network | Kernel gates as set elements; no chain per slot; a recycle is one transaction; the transactions that wait for a kept netfilter socket go as one batch; a TAP's counters read for that link alone, off the create's path; a request that meets a route on its way to running waits for the next route; kernel forwarding for trusted TCP and ICMP | [node/network/topology.md](../node/network/topology.md) |
| Teardown | The release behind the answer; paced destroys; one sweep pass for many generations | [lifecycle/delete-expiry.md](../lifecycle/delete-expiry.md) |
| Placement | No shared state across replicas; views by pointer; filed fair order; fault scores in eighths with one atomic read in a healthy cell | [control-plane/scheduling.md](../control-plane/scheduling.md) |

## Overload

Every process bounds its work, and past the bound it either waits without holding a thread or refuses at once with an answer
its caller can act on. Nothing degrades by queueing without limit.

| Process | Bound | Past the bound | The caller sees |
|---|---|---|---|
| API server | Each tenant's request rate; each tenant's create queue (`max_queued_operations`, 1,000) and running limit | Refused before any store write | `429 rate_limited`, `429 capacity_unavailable` (the tenant's own queue) or `429 quota_exceeded`, each with `Retry-After` ([contracts/errors.md](../contracts/errors.md#public-codes), [control-plane/scheduling.md](../control-plane/scheduling.md)) |
| Control store | `store.call_threads` (16) run, `store.call_queue` (4,096) wait holding no thread | Refused | `503`, retryable, with `Retry-After` ([control-plane/store.md](../control-plane/store.md#calls-and-transactions)) |
| Public ingress | A replica's client connections, and those of one address that showed no ticket; a replica's relays, a tenant's share of them and a sandbox's | A connection waits to be accepted, or the oldest silent one of the address ends; a relay is refused after its ticket passed, before an owner is looked for | A slower connect; `429 connection_limit` ([control-plane/ingress.md](../control-plane/ingress.md#bounds)) |
| Node control process | One lane per kind of call; the starts lane at 32 to 256 places by CPU; the restore gate (`node.max_concurrent_restores`, 1,024) | A lane waits, holding no thread, within the request's budget; the restore gate refuses before it writes a record | A slower answer, or `budget_exhausted` at the budget; a refused restore is retryable capacity, and the API server places it elsewhere ([node/control-process.md](../node/control-process.md#threads-and-bounds), [node/admission-and-capacity.md](../node/admission-and-capacity.md#failures)) |
| Remote process | Ring threads, the device I/O pool, cache write permits (32 for guests' runs, 16 for background) | A read or a write queues as a task holding no thread; a guest's read never queues behind a cache write | The guest sees latency. A backing that holds faults past the guest read deadline plus 30 s is ended by its keeper (`backing_lost`) ([node/remote-process.md](../node/remote-process.md#threads), [node/remote-process.md](../node/remote-process.md#the-keepers)) |
| Network process | Waits for a route bounded by `network.ingress.handshake_timeout_ms` (5,000); a node's and a sandbox's connection bounds | The wait ends; a connection past a bound is refused | `429 connection_limit`; a route still not running at the bound answers as the sandbox's state does ([node/network/ingress.md](../node/network/ingress.md)) |
| Egress worker | New flows of a guest (500 a second past a burst of 2,000), flows of a sandbox (`max_flows_per_sandbox`, 1,024), flows of a worker (12,800, a part of 128 for each sandbox), worker memory (2,560 MiB, which holds them all) | A new flow past the rate is dropped in the hub; one past a sandbox's limit or its part is refused before a task is spent on it | The guest's connection is refused ([node/network/egress-workers.md](../node/network/egress-workers.md#resource-limits)) |

## The performance catalog

Every optimization the design keeps, by path, with the page that specifies its mechanism and its evidence. An M-number is a
sandbox-lab measurement in [provenance.md](../provenance.md#measurements); "goal" marks a design goal, not measured, which a run
of [implementation/benchmarks.md](../implementation/benchmarks.md) decides. A developer implements the mechanism from its page;
this table is the checklist that nothing was left out. [Measured and not taken](#measured-and-not-taken) lists what was tried
and lost, so that nobody tries it again without new evidence.

### Create and restore: VMM and host

| Optimization | Mechanism | Evidence |
|---|---|---|
| A pool of VMM processes, per jail shape, at the floor a burst of 1,000 needs | [vmm/README.md](../vmm/README.md) | M-44, M-46, M-306 |
| Each pooled VMM holds its KVM VM and the first vCPU and block-worker threads, made ahead | [vmm/firecracker.md](../vmm/firecracker.md), [vmm/cloud-hypervisor.md](../vmm/cloud-hypervisor.md) | M-305, M-306, M-307, M-314, M-315 |
| Cloud Hypervisor's stock of empty VMMs | [vmm/cloud-hypervisor.md](../vmm/cloud-hypervisor.md) | M-92, M-316 |
| KVM requests in restore order: interrupt controllers ahead, ioeventfds after the memory slots | [vmm/firecracker.md](../vmm/firecracker.md) | M-308 |
| No in-kernel PIT | [vmm/firecracker.md](../vmm/firecracker.md) | M-89 |
| Virtio over PCI, not MMIO | [vmm/firecracker.md](../vmm/firecracker.md) | M-90 |
| Firecracker's vsock in the VMM's event loop | [vmm/firecracker.md](../vmm/firecracker.md) | M-309 |
| Cloud Hypervisor: interrupt routes at once, the guest's clock kept, pause and resume on a condition | [vmm/cloud-hypervisor.md](../vmm/cloud-hypervisor.md) | M-313, M-315, M-317 |
| Cloud Hypervisor takes its TAP queue as owned: no thread asleep on `rtnl` | [vmm/cloud-hypervisor.md](../vmm/cloud-hypervisor.md) | M-282 |
| Cloud Hypervisor's merged receive buffers and offloads | [vmm/cloud-hypervisor.md](../vmm/cloud-hypervisor.md) | M-93 |
| A pool's `SIGKILL` sent to every VMM before any is reaped | [vmm/README.md](../vmm/README.md#process-pool) | M-306 |
| The spawn's descriptor table shared, then a low block unshared with `close_range`; `RLIMIT_NOFILE` 2,048 a VMM | [vmm/jail.md](../vmm/jail.md#spawn) | goal |
| Pool refills paced: one build while hot work that shares a lock runs and for 100 ms after; an empty Cloud Hypervisor stock builds on the CPUs hot work leaves | [vmm/README.md](../vmm/README.md#process-pool) | goal |
| Cloud Hypervisor built without the time zone database | [implementation/build.md](../implementation/build.md) | goal |
| The spawn waits on the child's pidfd and an idle inotify instance kept for it, with diagnostics taken before a kill | [vmm/README.md](../vmm/README.md) | M-310 |
| A child created inside its cgroup leaf (`CLONE_INTO_CGROUP`); the descriptor table shared, with only a low block unshared | [vmm/jail.md](../vmm/jail.md) | M-51 |
| A stock of 1,024 ready cgroup leaves | [vmm/jail.md](../vmm/jail.md) | M-45 |
| A leaf's `memory.max` written through a descriptor opened at spawn, off the cgroup lock | [vmm/jail.md](../vmm/jail.md) | goal |
| A VMM inherits its TAP descriptor: no attach by name under `rtnl`; a free TAP name asked over rtnetlink | [vmm/firecracker.md](../vmm/firecracker.md), [node/network/topology.md](../node/network/topology.md) | M-323 |
| A block device sized by its ioctl, not a seek | [node/disks/roots.md](../node/disks/roots.md) | M-284 |
| vCPU threads move themselves into a prepared cgroup through a descriptor, off the cgroup lock | [vmm/firecracker.md](../vmm/firecracker.md) | M-324 |
| The vCPU ID limit: no 128 KiB table allocation at the first vCPU | [vmm/firecracker.md](../vmm/firecracker.md) | M-322 |
| A VMM's cgroup leaf at ten times a vCPU's weight until its guest answers | [vmm/jail.md](../vmm/jail.md) | M-311 |
| A restore sends no limiter request for a bucket the checkpoint already has, nor where neither side has one: a template's start sends none | [vmm/jail.md](../vmm/jail.md#limits) | goal |
| One start bound and placement workers sized to the CPUs (32 to 256) | [node/control-process.md](../node/control-process.md), [node/admission-and-capacity.md](../node/admission-and-capacity.md) | M-287, M-288, M-290 |
| The control process's descriptor table sized at start | [node/control-process.md](../node/control-process.md) | M-289 |
| `nopvspin`: native queued spinlocks in every guest | [guest/boot-contract.md](../guest/boot-contract.md) | M-293 |
| The BPF JIT always on; the PTP classifier makes the JIT pack before the startup snapshot | [guest/boot-contract.md](../guest/boot-contract.md#kernel) | goal |
| The guest agent built with fat LTO at opt-level 3 | [implementation/build.md](../implementation/build.md#build-profiles) | M-325 |
| jemalloc with 16 arenas and `tcache_max:4096`; SQLite without its global mutexes | [implementation/build.md](../implementation/build.md#allocator-and-build-time-settings) | M-346, M-52 |

### Restore: memory

| Optimization | Mechanism | Evidence |
|---|---|---|
| One shared base mapped in pieces, not a copy per restore (a density choice: a copy is faster alone, M-2 and M-5; pieces and joins pay most of that back) | [node/memory/layers.md](../node/memory/layers.md) | M-6 |
| The run cap `max(1024, bytes / 4 MiB)` applied at capture time; seal joins of 4 pages; the greedy run plan | [node/memory/capture.md](../node/memory/capture.md#the-run-plan) | M-3, M-4, M-7 |
| The base's data runs told in the load, found once per file; a published layer keeps its seal's runs | [node/memory/layers.md](../node/memory/layers.md) | M-269, M-270, M-273, M-275 |
| Anonymous memory for a base's holes | [vmm/firecracker.md](../vmm/firecracker.md) | M-321 |
| One memory device for each set of generations, its page cache shared by every restore of a template | [node/memory/layers.md](../node/memory/layers.md#the-memory-device-as-a-source) | M-347 |
| Memory read advice: a device read around its faults (128 KiB), a page at a time in a burst (10 restores, 64 a device) | [node/memory/layers.md](../node/memory/layers.md) | M-53, M-299, M-303, M-312 |
| Memory device queues and fill threads; the node's prefault bound | [node/ublk-devices.md](../node/ublk-devices.md) | M-54, M-99 |
| Playback fetched while the VMM restores and installed by the device's prefault, read by read as the fetch lands, bounded by reads at once | [artifacts/remote-reads.md](../artifacts/remote-reads.md#playback), [node/memory/layers.md](../node/memory/layers.md#the-memory-device-as-a-source) | M-33, M-344, M-345 |
| A fault loop installs playback unless its chain is local | [artifacts/remote-reads.md](../artifacts/remote-reads.md#playback) | M-328 |
| A startup checkpoint's first reads recorded, at most 16,384 extents | [artifacts/remote-reads.md](../artifacts/remote-reads.md#the-record-of-first-reads) | M-294, M-304 |
| A flat image's `read_first` runs read ahead by the driver (an eighth of memory, 128 MiB to 1 GiB, 4,096 runs), not in a burst | [node/memory/layers.md](../node/memory/layers.md#catalog) | M-59, M-277 |
| Flat memory images decoded from a held chain, or linked from a startup build's own image | [node/memory/layers.md](../node/memory/layers.md#flat-memory-images) | M-292 |
| Filled parts in place of a part device; a handoff target over the empty base and a filled part | [node/memory/layers.md](../node/memory/layers.md#filled-parts), [lifecycle/migration.md](../lifecycle/migration.md) | M-31 |
| Hydration of running chains, bitmaps first and data newest first, so guests depend on no origin | [node/remote-process.md](../node/remote-process.md#the-hydration-pass) | M-34 |
| Hot data held ahead of starts under a budget | [node/remote-process.md](../node/remote-process.md#hot-data) | M-302 |
| Each served chain's metadata decoded once per process; checked chain documents cached | [node/memory/README.md](../node/memory/README.md#memory-chains) | goal |
| The pager (off by default): spans of 64 pages cut at served pages, faults coalesced, zero faults answered in the loop, pieces installed without a wake and woken once | [node/memory/layers.md](../node/memory/layers.md#the-fault-loop) | goal |
| Written pages from the dirty log, not pagemap | [node/memory/capture.md](../node/memory/capture.md) | M-57 |
| The dirty log after the first capture of a guest that runs on | [node/memory/capture.md](../node/memory/capture.md#start-the-dirty-log-after-the-first-capture) | M-98 |
| Captures written with `O_DIRECT`, no page cache charged | [node/memory/capture.md](../node/memory/capture.md#the-paused-capture) | M-30, M-56 |
| A page equal to the image beneath left out at the two ends of a run that a layered checkpoint publishes | [artifacts/encode.md](../artifacts/encode.md) | M-61, M-273 |

### Pause, capture and handoff

| Optimization | Mechanism | Evidence |
|---|---|---|
| A guest that runs on resumes before its memory layer is built (Cloud Hypervisor) | [node/memory/capture.md](../node/memory/capture.md) | M-333 |
| A round's pages copied out of the VMM | [node/memory/capture.md](../node/memory/capture.md) | M-334 |
| A booted Cloud Hypervisor guest takes a handoff's rounds | [lifecycle/migration.md](../lifecycle/migration.md) | M-332 |
| A handoff target imports only the objects it does not hold | [node/remote-process.md](../node/remote-process.md#explicit-peer-imports) | M-329 |
| An owned zero run checked by its mapping, never hashed; a held stop folds nothing | [artifacts/formats.md](../artifacts/formats.md), [node/disks/chains.md](../node/disks/chains.md) | M-330 |
| A Cloud Hypervisor checkpoint names its tools drive by identity, holding no copy | [vmm/cloud-hypervisor.md](../vmm/cloud-hypervisor.md) | M-331 |
| A layered publication's diff written as a kernel copy | [node/disks/roots.md](../node/disks/roots.md) | M-335 |
| A frozen cut writes no row inside the freeze | [node/disks/chains.md](../node/disks/chains.md#frozen-cuts) | goal |

### Restore and guest I/O: disks and remote reads

| Optimization | Mechanism | Evidence |
|---|---|---|
| A local copy-on-write writer in the VMM over an immutable base; no clone, no reflink | [node/disks/README.md](../node/disks/README.md) | M-348 |
| Allocate-ahead of 32 KiB chunks for small writes | [node/disks/operations.md](../node/disks/operations.md) | M-79 |
| Tiered folds and the chain index | [node/disks/chains.md](../node/disks/chains.md) | M-80 |
| Direct payload I/O for a disk writer | [node/disks/operations.md](../node/disks/operations.md) | M-85 |
| A sealed map read 16 pages a seek | [node/disks/format.md](../node/disks/format.md) | M-286 |
| A published disk laid out as its image and one sealed delta; served until laid out | [node/disks/roots.md](../node/disks/roots.md#laying-out-a-published-disk) | goal |
| A laid-out closure checked with no lock | [node/disks/roots.md](../node/disks/roots.md) | M-291 |
| A switch keeps the chain index mapped and copies no page of it | [node/disks/chains.md](../node/disks/chains.md#chain-index) | goal |
| A store-held base reached by a symlink, not a hard link per restore | [node/disks/chains.md](../node/disks/chains.md#chain-directories) | M-88 |
| Data directories, one a disk; a template homed by its snapshot's bytes | [node/disks/roots.md](../node/disks/roots.md#data-directories) | M-285 |
| 254 segments, indirect descriptors, multiple queues, one submission per drain | [vmm/firecracker.md](../vmm/firecracker.md#local-cow-engine) | M-81, M-82, M-86, M-91 |
| Cloud Hypervisor disk queues | [vmm/cloud-hypervisor.md](../vmm/cloud-hypervisor.md) | M-83 |
| The guest disk's optimal I/O size set to half the read-ahead | [vmm/firecracker.md](../vmm/firecracker.md#guest-disk-read-ahead) | M-84 |
| Disk layers in blocks of 16 KiB | [artifacts/formats.md](../artifacts/formats.md) | M-353 |
| Each sealed delta encoded once, by its file identity | [artifacts/encode.md](../artifacts/encode.md#who-runs-the-encode) | goal |
| Roots that carry what a cold restore reads first; seeds naming the holder | [artifacts/remote-reads.md](../artifacts/remote-reads.md) | M-8, M-9 |
| Scheduler class floors; demand never behind background work; write-behind; a background budget of 128 | [artifacts/remote-reads.md](../artifacts/remote-reads.md#the-request-scheduler) | M-70, M-107 |
| A background read of a complete local object takes no scheduler place | [artifacts/remote-reads.md](../artifacts/remote-reads.md#local-reads) | M-75 |
| Miss widening, doubling windows, read-ahead, hedging at p95, a stalled body given up | [artifacts/remote-reads.md](../artifacts/remote-reads.md) | M-71, M-72, M-73, M-74, M-105 |
| A guest read takes a joined run's chunks as they arrive | [artifacts/remote-reads.md](../artifacts/remote-reads.md#a-chunk-crosses-once) | M-343 |
| The decoded block cache, asked once more right before a decode; no reader waits for another's decode | [artifacts/remote-reads.md](../artifacts/remote-reads.md) | M-97, M-393 |
| One object filled by several streams | [node/remote-process.md](../node/remote-process.md#fills-and-hydration) | M-34 |
| A warm fetches only the chunks a sparse entry lacks | [node/remote-process.md](../node/remote-process.md#hot-data) | M-302 |
| Devices kept stocked and started ahead; 64 ring threads; inline polls (100 µs, a design goal) | [node/ublk-devices.md](../node/ublk-devices.md), [node/remote-process.md](../node/remote-process.md#threads) | M-77, M-297, M-298, M-301 |
| Provider choice by two random candidates and a cost of occupancy and latency | [artifacts/remote-reads.md](../artifacts/remote-reads.md#provider-choice) | goal |
| CRC32C per block, no hash of payloads on a restore | [artifacts/formats.md](../artifacts/formats.md) | M-76 |
| A startup build's images filled first and held whole, or served with `hydrate: false` | [control-plane/templates.md](../control-plane/templates.md#startup-checkpoints) | M-292 |

### Node control and store

| Optimization | Mechanism | Evidence |
|---|---|---|
| Nothing of the node store syncs; shards with one writer each | [node/store.md](../node/store.md) | M-42, M-52, M-283 |
| Bodies encoded and compressed before the writer; the roster stamp in a column | [node/store.md](../node/store.md) | M-336 |
| The sandboxes table indexes only what its live rows cannot answer | [node/store.md](../node/store.md) | M-337 |
| The log folded back as it grows; fewer holds of the writer | [node/store.md](../node/store.md) | M-338 |
| Background store work yields to starts | [node/store.md](../node/store.md#background-work-yields-to-starts) | M-327 |
| Admission in memory: the capacity ledger beside the writer, the launch ledger | [node/admission-and-capacity.md](../node/admission-and-capacity.md) | goal |
| Take-first warm stock; the oldest idle sandbox taken first | [node/warm-stock.md](../node/warm-stock.md) | goal |
| Metrics: static families, enum labels, one atomic an update, per-thread shards for hot series | [operations/metrics.md](../operations/metrics.md#the-metrics-library) | M-355 |
| No `fsync` on a node path (a lint enforces it; the image pool's import is the one exception) | [implementation/build.md](../implementation/build.md#lints-and-third-party-policy) | M-283 |

### Network

| Optimization | Mechanism | Evidence |
|---|---|---|
| Slot stock; a recycle is one transaction; one sweep dump for many zones | [node/network/topology.md](../node/network/topology.md) | M-10, M-46, M-47 |
| Shared conntrack deletes | [node/network/topology.md](../node/network/topology.md) | M-62 |
| Kernel gates and bindings as set elements; no chain per slot or policy; the policy table written once, at the start | [node/network/enforcement.md](../node/network/enforcement.md) | M-342 |
| Transactions waiting for one kept netfilter socket joined into one batch; an in-process nf_tables encoder | [node/network/enforcement.md](../node/network/enforcement.md) | M-278 |
| A TAP's counters read by the control process from a sysfs view | [node/network/topology.md](../node/network/topology.md) | M-279 |
| A request waits for a route on its way to running | [node/network/ingress.md](../node/network/ingress.md) | M-280 |
| Every relaying TCP connection without Nagle (`TCP_NODELAY`) | [node/network/ingress.md](../node/network/ingress.md) | M-341, M-352 |
| Egress worker buffer budget and spare groups | [node/network/egress-workers.md](../node/network/egress-workers.md) | M-63, M-64 |
| Sharded owner caches in the public ingress; a verified-ticket cache | [control-plane/ingress.md](../control-plane/ingress.md), [contracts/tickets.md](../contracts/tickets.md) | M-17, M-23, M-101 |

### Control plane

| Optimization | Mechanism | Evidence |
|---|---|---|
| A sample of four nodes, holders first | [control-plane/scheduling.md](../control-plane/scheduling.md#the-sample) | M-25 |
| The filed fair order | [control-plane/scheduling.md](../control-plane/scheduling.md#fairness) | M-26 |
| Interned names, packed tenants, 64 shards, one census per kind of create | [control-plane/scheduling.md](../control-plane/scheduling.md#the-sample) | M-25, M-26 |
| Offers and fill levels | [control-plane/scheduling.md](../control-plane/scheduling.md) | M-27, M-65, M-66 |
| A state change costs only the tenants it moved: the tenant map shared as chunks, unchanged sections told by pointer | [control-plane/facts.md](../control-plane/facts.md) | M-16, M-24, M-354 |
| A replica keeps one copy of what a node holds | [control-plane/facts.md](../control-plane/facts.md) | M-24 |
| One roster entry and one packed directory row a sandbox | [control-plane/api-servers.md](../control-plane/api-servers.md) | M-100 |
| The fact applier beside the engine, applying in batches; no shared state across replicas | [control-plane/scheduling.md](../control-plane/scheduling.md) | M-28, M-68 |
| A window of 1,024 admitted operations a tenant | [control-plane/scheduling.md](../control-plane/scheduling.md) | M-67 |
| Node connections opened at attach and kept; no request waits for a handshake | [security/isolation.md](../security/isolation.md), [control-plane/api-servers.md](../control-plane/api-servers.md) | M-69 |
| A lock-free rate limiter: one compare-and-swap on a padded atomic, no allocation | [contracts/api/README.md](../contracts/api/README.md#rate-limits) | goal |
| The deadline mirror in Redis: the control store does not scale with sandbox churn | [control-plane/store.md](../control-plane/store.md) | goal |

### Guest

| Optimization | Mechanism | Evidence |
|---|---|---|
| One framed vsock connection; four bounded writer lanes; no `fsync` in a transfer | [guest/linux-agent.md](../guest/linux-agent.md) | M-11 |
| `noatime` by default | [guest/boot-contract.md](../guest/boot-contract.md#filesystems-in-the-guest) | M-13 |
| `i8042.dumbkbd`; the listener polled before accept | [guest/boot-contract.md](../guest/boot-contract.md#kernel-command-line) | M-96 |
| A volatile overlay: no sync reaches the disk | [guest/boot-contract.md](../guest/boot-contract.md#boot-steps) | M-95 |
| The readiness gate's longest gap between connects 2 ms | [guest/linux-agent.md](../guest/linux-agent.md#readiness) | M-340 |
| The writable disk mounted with `noinit_itable`: no background zeroing writes blocks into every guest's disk and capture | [guest/boot-contract.md](../guest/boot-contract.md#boot-steps) | goal |
| Crypto self-tests and FIPS off: no self-test runs after the agent answers, into a startup checkpoint | [guest/boot-contract.md](../guest/boot-contract.md#kernel) | goal |
| cgroup2 with `favordynmods`, and every child born in the workload cgroup: no move waits for an RCU grace period | [guest/boot-contract.md](../guest/boot-contract.md#the-init-in-detail), [guest/linux-agent.md](../guest/linux-agent.md#start) | goal |
| A root process with pipes started by `posix_spawn`, no hook | [guest/linux-agent.md](../guest/linux-agent.md#identity-and-confinement) | M-15 |
| Free page reporting at order 6 (256 KiB) | [guest/boot-contract.md](../guest/boot-contract.md#kernel-command-line) | goal |
| Stream bytes carried as shared buffers, output frames written vectored | [contracts/guest-wire.md](../contracts/guest-wire.md) | goal |
| The SDK daemon brought up with one initialization and a kept credential | [contracts/e2b-facade.md](../contracts/e2b-facade.md) | M-341 |
| A toolkit export's reply in one write | [node/toolkits-and-exports.md](../node/toolkits-and-exports.md) | M-12, M-352 |
| The NFS live mount's cache | [node/mounts.md](../node/mounts.md) | M-296 |
| Guest reclaim by age, paced | [node/memory/README.md](../node/memory/README.md), [guest/linux-agent.md](../guest/linux-agent.md#start) | M-49, M-55 |
| Switcher answers and calls carried by the enter (sentry guests) | [sentry/switcher.md](../sentry/switcher.md) | M-19 |

### Measured and not taken

| Tried | Why it is not taken | Evidence |
|---|---|---|
| Dropping the clean page cache at every capture | A drop does not shrink the capture and costs each restored guest a reread; `drop_page_cache` stays an opt-in field of the request ([node/memory/capture.md](../node/memory/capture.md)) | goal (C-11) |
| A local resume reading its working set ahead | The guest's fault wait fell, but bursts of resumes got much slower: the reads queued ahead of the VMM's own restore | M-349 |
| Reflink clones of a rootfs | Cost grows with the source's extents and with callers; the local copy-on-write engine replaced them | M-348 |
| jemalloc `percpu_arena`, `background_thread`, `tcache:false` | 63 % more peak memory with nothing faster; no peak lowered; not the chosen trade | M-346 |
| Two decoded frames a generation for a memory device | About 60 ms slower restores at 100, 7-10 % more bytes decoded | M-351 |
| A byte budget for a playback's fetch | Let 5 or 6 of 16 streams run; replaced by a bound on reads at once | M-345 |
| Parts of a joined run handed to background work too | Read-back twice as slow | M-343 |
| A census of a shape reused across placement passes | More passes, no gain in admission | M-350 |
| An address of its own for each guest's TAP, instead of a generation | A recycle then changes a link's address, neighbour and route, which takes the kernel's one lock for links: 0.25 ms beside 256 slots and 1.77 ms beside 4,096, against one transaction of set elements | M-397 |
| A stock sized by the rate of arrivals, instead of by its misses | Sandboxes arrive in bursts with silence between, and an average forgets that: 1,040 misses against 104 for 200 starts every 2 minutes, replayed over 1,200 s; better in one pattern of four | M-397 |
| A smaller slot stock: 512 kept of at most 2,048, or 1,024 of 1,024 | A burst of 1,000 builds about half on its path, or nothing that a mass end frees can be kept | M-397 |
| Link requests of several builds sent as one | The kernel takes and drops its lock for each message: 5.5 against 9.7 ms for a build with one worker, and no gain with 16. Transactions of nf_tables are joined, where one commit serves many | M-397 |
| Pool threads and connections kept warm for a burst of creates | All of a burst reached the node at one moment and was answered later: 440 to 639 ms at the median against 204 to 228. A bound on the starts that work at once helped | M-397 |
| A packet queue or a TUN device for each egress worker | The queue needs a right in the worker with which it could open its own gate; the device needs a routing rule each, which every packet of the hub walks | design |
| A cgroup leaf used again | The page cache the last VMM read stays charged to it: the next tenant would start with it | design |
| Mapping a template's recorded runs in bulk at restore | Withholding a vCPU while the runs map cost more than the faults it saved ([decisions/open-questions.md](../decisions/open-questions.md)) | goal |

Every figure is in [provenance.md](../provenance.md#measurements); every value without one is a design goal, not measured, and [implementation/benchmarks.md](../implementation/benchmarks.md) names the run that decides it.
