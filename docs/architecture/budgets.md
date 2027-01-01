# Budgets

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | What one sandbox costs a host, what bounds the node's own processes, and what one sandbox and one node cost a cell |
| Owner area | architecture |
| Depends on | [node/admission-and-capacity.md](../node/admission-and-capacity.md), [node/remote-process.md](../node/remote-process.md#memory-bound) |

## Per sandbox

| Cost | Value | Label |
|---|---|---|
| Kernel memory of its network slot (TAP and elements) | About 116 KB | Evidence (sandbox-lab), M-10 |
| A stocked ublk device | 80 to 105 KiB (one queue of 64 tags), 195 to 275 KiB (four queues); two descriptors; no thread | Evidence (sandbox-lab), M-77 |
| A ublk device kept started (ahead of demand, or between two disks) | About 1.5 MiB of host memory: 0.7 to 0.8 MiB of slab the kernel does not reclaim, 0.6 MiB of other slab, 0.14 MiB of the remote process; no thread. An idle node that resizes holds 256 such devices, about 0.4 GiB | Evidence (sandbox-lab), M-297 (shared host: an upper bound); see [node/ublk-devices.md](../node/ublk-devices.md#disk-devices-kept-started) |
| The delta engine of a VMM | About 269 KiB (Firecracker) or 337 KiB (Cloud Hypervisor) of proportional memory over a raw disk, 3 descriptors, no thread | Evidence (sandbox-lab), M-87 |
| An idle booted 2 vCPU / 2 GiB sandbox | 100.2 MiB of host memory (Firecracker), 115.4 MiB (Cloud Hypervisor) | Evidence (sandbox-lab), M-94 |
| A restored 2 vCPU / 4 GiB sandbox of an application image, a fifth of them at work | 120 to 125 MiB of its VMM's leaf (Firecracker), 119 to 125 (Cloud Hypervisor), of 1,250 over 20 templates; 93 and 89 after three minutes of rest. AgentRun's own budget follows its first run | Evidence (sandbox-lab), M-395 |
| A stocked Firecracker VMM | About 2.5 MB charged, 1.5 to 1.6 MiB of proportional memory, 4 threads, about 850 KB of kernel memory (its KVM VM about 69 KB, its two waiting threads about 99.7 KB), one epoll; the control process holds its pidfd and one `memory.max` descriptor | Evidence (sandbox-lab), M-306 |
| A stocked empty Cloud Hypervisor VMM | 2,419 KiB of proportional memory, 4 threads, 25 descriptors with no VM and no threads made ahead (M-316); the VM made ahead adds 24 KiB, 68 KiB of kernel memory and 1 descriptor (M-314), and the threads made ahead about 0.41 MiB and 8 threads, 12 in all (M-315) | Evidence (sandbox-lab), M-314, M-315, M-316 |
| A cgroup leaf made ahead | 0.2 to 0.9 MiB of kernel memory, more on a host with more CPUs | Evidence (sandbox-lab) |
| The guest's records of a DAX image | 1/64 of the image: 64 bytes for each 4 KiB, 32 MiB for an image of 2 GiB. A restored guest shares them with its template; a booted one holds them itself, and still holds less than without DAX once its work reads the image | Evidence (sandbox-lab) |
| The guest agent | 3,456 KiB resident and 9 threads in an idle 512 MiB guest; its memory guard 256 KiB and one thread | Evidence (sandbox-lab), M-103 |
| A memory run at restore | 3.4 to 3.5 µs, two mappings, about 0.45 KB of kernel memory | Evidence (sandbox-lab), M-3 |
| A memory run at restore, in a burst over one base | One `mmap` 2.8 µs at 4 restores at once, 46 µs at 100, 205 µs at 1,000: the base-file lock | Evidence (sandbox-lab), M-271 |
| Descriptors in the remote process | 128 per sandbox `max_sandboxes` admits | Design goal, not measured |
| The VMM leaf's memory limit | Guest memory + resident overhead + `vmm_page_cache_mib` | Configuration |
| Charged on the ledger | Guest, overhead × overcommit, disk, a network slot; paused: disk only | [node/admission-and-capacity.md](../node/admission-and-capacity.md#what-a-node-sells) |
| An idle sandbox | No timer but the agent's connection keepalive, its reclaim pacer's look every 30 s and its look at the CPUs' free lists every 10 s; no thread in the node per sandbox (watches share one epoll); no polling | Rule |

## Remote process

The remote process has no memory limit, so its memory is bounded by construction ([node/remote-process.md](../node/remote-process.md#memory-bound)). For a node of 1,000 guests at the defaults,
the bounded terms are: decoded cache 128 MiB; indexes of open disk chains ≤ 1 GiB; documents ≤ 2 GiB in flight; write-behind 384 MiB; windows 512 MiB; background requests ≤ 512 MiB; guests' first windows 256 MiB; a provider's
buffered bytes 256 MiB; demand reads on the wire up to 1,024 first windows of 256 KiB (256 MiB); upload part buffers of 4 objects × 4 parts × 16 MiB (256 MiB) for each publication turn and
handoff step in flight; device queues about 190 to 270 MiB (1,000 devices at 195 to 275 KiB, M-77); the buffers of memory-device reads
waiting on a fetch 256 MiB (a read past them waits for room as a task that holds none); prefault buffers ≤ 40 MiB; decoded frames of 8 × 64 KiB for each open generation; origin sockets of up to
4 MiB of receive buffer each, which the kernel books twice; and frames and stacks. The devices the process keeps started
cost the host's kernel, not the process: 128 disk devices and 128 memory devices at about 1.5 MiB each (M-297). The process
runs 64 ring threads, 64 device I/O pool threads and the 64 workers of the device reads' runtime; 64 ring threads cost 48 threads more than 16 and no measured resident
memory (M-298). The page cache of the memory devices it serves is charged to its cgroup too. Their sum is a bound, not a
working figure: Evidence (sandbox-lab): the process peaked at about 6 GB at 1,000 restores of distinct checkpoints (M-33). `MemoryMin=4G` protects its first 4 GiB; a node sizes
its reservation for the measured peak, about 6 GiB at 1,000 guests.

## Node processes

| Process | Bound |
|---|---|
| Control | Lanes: reads 16, mutations 64, background 8, and starts one for each CPU of the host, from 32 to 256; placement workers as many as the starts; a blocking budget per term; its thread bound (548 to 996 threads at the defaults) checked at start against the host's limits; 333 resident threads at 240 workers against 108 at 16 (M-287) |
| Control, caches of base files | Data runs: at most 4,096 files × 1,024 runs × 16 bytes, 64 MiB by construction, a few KiB a template in practice; base data pages: at most 1,024 files × 65,536 runs × 16 bytes, 1 GiB by construction (Rule; [node/memory/layers.md](../node/memory/layers.md#data-runs-of-the-base)) |
| Remote | Its thread bound, checked at start against the host's limits |
| Network | `network.serving_threads` (16) and its blocking threads |
| Egress workers | 256 processes, at most 2,560 MiB each (a limit and no reservation; about 27 MiB with 50 idle guests), 50 executions a group |

## Cell

| Cost | Value | Label |
|---|---|---|
| Streams per node | `2 × (M + 2 × ceil(M / 4)) + 4` for M API server replicas | Rule |
| Per sandbox per API server replica | One roster entry (80 bytes) and one directory row (56 bytes), 140 bytes computed | Evidence (sandbox-lab): measured resident cost 475 bytes a sandbox at 500 nodes × 2,000 sandboxes (806 before the view's last change; an upper bound), and building the view of 1,000,000 sandboxes 3.0 s (M-100) |
| A node report absorbed by a replica | 65 to 66 µs full (200 tenants, 100 templates), 2.0 to 2.1 µs for one moved tenant | Evidence (AgentRun), M-16 |
| What a replica keeps of a node | 15.6 KiB at 200 tenants and 100 templates | Evidence (AgentRun), M-24 |
| Nodes per cell | No code bound; every replica dials every node twice | Design goal, not measured |
