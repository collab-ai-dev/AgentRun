# Resize

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The state machine of a resize of a running sandbox's vCPUs and memory; the boot shape and the size; what a resize does to the cgroup, the VMM and the guest; disk resize |
| Owner area | lifecycle |
| Depends on | [lifecycle/README.md](README.md), [vmm/jail.md](../vmm/jail.md#per-vcpu-cgroups), [vmm/firecracker.md](../vmm/firecracker.md#vcpu-threads-in-a-prepared-cgroup), [contracts/api/sandboxes.md](../contracts/api/sandboxes.md#resize-and-touch) |

## Boot shape and size

A VM is built with a **boot shape** and runs at a **size** within it.

| Term | Fields | Changes |
|---|---|---|
| Boot shape | `vcpus_max`, boot memory, `resizable`, `mem_max_mib`, `mem_movable` | Never, for the VM and for every checkpoint of it. A restore takes the shape the checkpoint records. |
| Size | vCPUs (1 to `vcpus_max`), memory (boot memory plus whole steps of 128 MiB up to `mem_max_mib`) | By a resize, while the sandbox runs |

The resize maxima are declared **at create**: the request's `vcpus_resize{max_vcpus}` gives the VM's `vcpus_max`, and its
`mem_resize{mode, max_mib}` gives `mem_max_mib`, with `mem_movable` set exactly for `mode: grow_and_shrink`
([contracts/api/sandboxes.md](../contracts/api/sandboxes.md#create)). A fixed boot runs exactly its size. A resizable boot starts
all `vcpus_max` vCPUs in the VMM and the guest brings up only its size (`maxcpus=` on the kernel
command line); the other vCPUs stay offline in the guest. A boot with `mem_max_mib` has a region of
unplugged memory (virtio-mem) that a resize plugs in whole 128 MiB steps. `mem_movable` makes the
guest online plugged memory as `ZONE_MOVABLE`, which holds no page of the guest kernel, so the
guest can empty a block and give it back: only such a sandbox can shrink its memory.

The charge is the size, not the boot shape: a resizable sandbox is charged what it runs at.

## What a resize does

A resize request names a target vCPU count, a target memory, or both. A grow and a shrink in one
request are refused: they are sent as two. A grow is held to the tenant's `sandbox_vcpus_max` and
`sandbox_mem_mib_max`; a shrink never is. A create whose `vcpus_resize.max_vcpus` or
`mem_resize.max_mib` is above that ceiling is refused, since no resize could reach it. Quota is not
changed: it counts sandboxes.

The disk and egress rates follow the vCPUs, each of the four parts by itself. A rate at the class's
ceiling for the old count is the class's: it becomes the ceiling for the new count. A lower rate is
the sandbox's own: it stays, and it is lowered where the new ceiling is below it. A resume that names
`vcpus` does the same. A change of memory alone moves no rate. A caller that asked for exactly the
ceiling is therefore treated as one that asked for nothing. The limits of flows are of the sandbox and of no
vCPU: they stay as its create named them, and the node refuses a resize that would change them.

The API server gives the node 30 s and waits 15 s longer, so the caller hears what size a slow
guest reached.

Under the VM's own lock, the driver does these steps in order:

1. For a memory grow: admit the growth in the node's capacity ledger, then raise the VMM's cgroup
leaf `memory.max` to what the new size lets the VMM hold.

2. For a vCPU change of a resizable VM: write the leaf's `vcpus` child `cpu.max` to
`vcpus × 100000` in each `100000` µs period, then the leaf's CPU weight. The vCPU threads run only
in that child ([vmm/jail.md](../vmm/jail.md#per-vcpu-cgroups)). The guest agent onlines or
offlines vCPUs to match ([guest/linux-agent.md](../guest/linux-agent.md#resize)).

3. For a memory change: ask the VMM to set the plugged size to the size less the boot memory, then
read the plugged size every 5 ms until the VMM counts it plugged or the deadline passes.

4. A shrink waits until the guest has unplugged the memory, has unplugged nothing for 10 s, or the
deadline passes. It then asks for what the guest kept rounded up to 128 MiB, and lowers
`memory.max` to that size's, never below `memory.current`. The 10 s cover one full block: the guest
gives memory back 128 MiB at a time, and none of a block is counted until each of its 32,768 pages
has moved. Moving one can cost a host page fault or a fetch from the origin, so a full block takes
seconds on a nested host or in a guest restored over a device. The bound is twice what the
start-up proof ([below](#host-proofs)) allows an empty block.

5. Apply the rate limiters where the request names limits.

6. Record the size reached in the VMM's owner manifest and answer it.

| Failure | Disposition |
|---|---|
| A fixed VM; a vCPU change of a VM that is not resizable; a smaller memory of a VM that is not `mem_movable`; a size that does not fit the boot; a cgroup raise or cap that fails | `not_applied`: nothing changed |
| A failure after both the cgroup and the VMM moved | `indeterminate`: a grow keeps the larger charge it committed first; the operation is reconciled by running it again |
| A shrink that the guest cannot complete | Not a failure: the answer states the size reached, which is larger than asked |

### What a refused resize answers

The node checks a resize before it writes anything, and a refusal records no operation. Each dimension is the named value or the
current one.

| Request | Answer | Why |
|---|---|---|
| The size the sandbox runs at | `200`, nothing changes | The shrink path of a size the row already has |
| A smaller memory of a boot declared `mode: grow`, whatever the size | `409 lifecycle_conflict` | The boot gives memory back another way: a pause of kind `filesystem_only` and a resume that names the size. Checked first, so a size below the boot memory answers the same |
| A size the boot shape does not hold: another vCPU count or memory of a fixed boot, a memory change of a boot that declared no `mem_resize`, vCPUs or memory above the declared maximum, memory below the boot memory, memory between two 128 MiB steps | `400 unsupported_combination` | No sandbox of this boot shape runs at it, now or later |
| A grow of one dimension and a shrink of the other | `400 invalid_request` | Sent as two requests |

A resume that names a size answers `409` where a resize answers `400` for a dimension the boot does not change or a value above
its maximum ([below](#a-resume-that-names-a-size)): the paused sandbox is what the size conflicts with, and its checkpoint keeps
the shape. A memory between two steps is `400` in both.

### The node's order, by direction

**A grow:**

1. Refuse as capacity while the node drains or host pressure is not `normal`.

2. Reserve the added memory against host memory.

3. Commit the row at the target size, with the request's limits and the operation `prepared` and `indeterminate`, through the
admitted-step path; a closed admission or no room puts the row back and refuses as capacity.

4. The driver's steps above raise the cap, the weight, `memory.max` and the rate limits, plug the memory and wait. `not_applied`
gives the charge back and ends the operation `not_applied`; any other error keeps the larger charge.

5. The guest onlines vCPUs to exactly the count and plugged memory of at least the plugged size within the deadline; a failure is
a retryable driver error, and the operation stays `prepared` and `indeterminate`.

6. Commit `applied`.

**A shrink, or a size the row already has:** the guest offlines vCPUs first; the driver lowers the cap, unplugs, lowers
`memory.max` to what the guest kept and answers the size reached; the guest reclaims over what it kept; one commit records the
size reached, the limits and `applied`.

The deadline is the lesser of the budget and 60 s; the VM's handle leaves the registry for the call and goes back after. Only an
`applied` operation replays its record; any other runs again, and a rerun at the row's size takes the shrink path, which is how a
grow interrupted after its charge finishes (recovery and a caller's retry both do this).

## A resume that names a size

A resume may name `vcpus` and `mem_mib`.

**The API server** refuses, before anything else, a size above the tenant's `sandbox_vcpus_max` or `sandbox_mem_mib_max`
(`400 invalid_request`): a boot has no later resize to hold the ceilings. Its node request carries the size and, where `vcpus`
is named, the limits that the owner's record gives [at that count](#what-a-resize-does). Once the local
resume answers ready it reads the owner's record; where the record already has the target (always after a cold boot), nothing
more happens, otherwise it resizes through the ordinary path under the operation `v8(resume operation ‖ "resume-resize")`, so a
retried resume resizes once. An archived resume applies the size only to an archived start (a resume that joins a pending
restore runs at that restore's size and is resized after): a cold boot takes the size as the restore's resources and the limits
at its vCPUs; a memory restore checks the bounds below and that the size is on a 128 MiB step, places with room for the larger
of each dimension, and is resized after the restore.

**The node**, after the network is resolved and before it plans, checks the size; a refusal writes nothing and records no
operation. Each dimension is the named value or the current one, and a size equal to the current one does nothing. A vCPU
change needs `vcpus_max` and a count in `1..=vcpus_max`; a memory change needs `mem_resize` and at most `max_mib` (each `409`
otherwise).

- **A cold boot** (a checkpoint of the disk alone): `max_mib - target` must be a multiple of 128 MiB (`400`); any size up to
`max_mib`, smaller included, and a mixed grow and shrink are allowed; a vCPU change needs limits (`400`), which replace the
row's. The boot reserves host memory at the new size and commits `resuming` at it, so the charge rises at that commit; a
refusal after the operation is prepared writes the row back `paused` at the new size with the operation `not_applied`, and the
row keeps that size.

- **A memory restore**: a memory shrink without `grow_and_shrink` is `409` (pause with kind `filesystem_only`); a mixed grow and
shrink is `400`, and so is a size the boot cannot run at (a memory below its boot memory, or between two steps of 128 MiB), which
the resize after the restore would refuse; the row is unchanged and the guest is restored at its paused size, and the API server resizes it after.

**Recovery.** A `resuming` resume with no VM adopted restores again at the row's size (for a cold boot, the target written at the
first commit); the stored request is read only for its kind. A memory restore whose VM is adopted is finalized. **A cold boot
whose VM is adopted is not**: the guest never received its environment and application, so recovery quarantines the row and
ends the operation `operation_outcome_ambiguous` ("a boot over a checkpoint's disk was interrupted after its VM started"). No
resize runs at recovery: the resize after a resume is the API server's, under its derived operation.

Booting at `vcpus_max` and onlining in the guest is accepted. A hard CPU cap uses `cpu.max`. No
resize pins a vCPU to a core.

## Host proofs

A node offers resizable VMs only after its start-up proofs pass:

| Proof | What it checks | On failure |
|---|---|---|
| vCPU cgroup proof | Firecracker: a VM of 2 vCPUs in a resizable process capped at one has both vCPU threads in its `vcpus` child and no other VMM thread there; a kernel worker that KVM starts from a vCPU thread (`PF_USER_WORKER`) may share it. Cloud Hypervisor: no VM; the binary lists `vcpu_cgroup`, the host kernel is Linux 6.0 or later, and a scratch leaf takes a threaded `vcpus` child with the `cpu` controller ([vmm/host-qualification.md](../vmm/host-qualification.md#feature-matrix)) | The node runs no resizable VM and keeps no resizable stock |
| Memory resize proof | A 128 MiB VM onlining movable memory plugs one 128 MiB step and gives it back within 5 s | The node starts no VM whose memory grows, or none whose memory shrinks |

A resizable VM takes only a resizable pooled process, and a fixed VM only a fixed one
([vmm/README.md](../vmm/README.md#process-pool)).

## Disk resize

A sandbox's writable disk keeps the size its template sets. Growing a writable disk of a running
sandbox is not in the final target: [product/capabilities.md](../product/capabilities.md#excluded)
states the reason; the owner approved the exclusion, as sandbox-lab builds none.

## Transition table

| From, command | Fence | Commitment point | After success | Process death |
|---|---|---|---|---|
| `running`, resize | Lock; the request's run; the boot shape | A **grow** first commits the row at the target size with its operation `prepared` and `indeterminate`, through the admitted-step path, so the charge rises before the host's bounds do; then the driver moves the host and the guest. A **shrink** is written only once it is done | `running` at the new size, `200` | Control during a grow: recovery runs the stored request again under recovery access, which brings the host and the guest to the size the row is charged for. During a shrink: the row keeps the larger size and charge, never less than what the guest can use. A driver answer of `not_applied` gives a grow's charge back with the operation's end; any other error keeps the larger charge. VMM: the run ends as a VMM exit. |

A resize is bounded at 60 s. A request that grows one resource and shrinks the other is refused, because no single order
serves both. Replay: an exact replay answers the recorded size; a conflicting replay answers
`idempotency_conflict`. A resize writes nothing to the control store.
