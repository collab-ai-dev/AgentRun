# Open questions

| Field | Value |
|---|---|
| Status | Register. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | Every question this design leaves to a later measurement or to the team, with what AgentRun does meanwhile, and the owner's choices settled on 2026-11-30, with the options not taken |
| Owner area | decisions |
| Depends on | [decisions/register.md](register.md), [product/capabilities.md](../product/capabilities.md#excluded) |

Each open entry keeps sandbox-lab's behavior until a run named in [implementation/benchmarks.md](../implementation/benchmarks.md), or the team at the
milestone it names, decides it. On 2026-11-30 the owner settled every choice this design had left to the owner: **follow sandbox-lab**. D-3 and D-16 are
withdrawn ([register.md](register.md#deviations-from-sandbox-lab)), the exclusions of [product/capabilities.md](../product/capabilities.md#excluded) stand
(sandbox-lab builds none of them), a standalone fork answers as sandbox-lab's does ([lifecycle/snapshot-fork.md](../lifecycle/snapshot-fork.md#fork-on-a-standalone-node)),
and each entry under [Settled](#settled-sandbox-labs-behavior) keeps sandbox-lab's behavior. A settled entry keeps its options as the record of what a later
measurement could reopen.

The entries found while building each part of the design live in the parts below; this page keeps the open measurements and team choices
and the settled entries. A new entry goes into the part of its area, under a 'Found while' section that names the work that met it.

| Part | Holds |
|---|---|
| [open-questions-m0.md](open-questions-m0.md) | The gaps and conflicts the M0 implementation met in this design, with the reading it took. Found while building M0 |
| [open-questions-node.md](open-questions-node.md) | The gaps the node's lifecycle verbs, disks, memory folds, mounts, network policy updates, startup builds and acceptance harnesses met, with the reading each took. Found while building the macOS acceptance harness; building the node's lifecycle verbs; running the acceptance scenarios on the simulated backend; reviewing the local copy-on-write path; building the pause of the disks alone and the memory folds; building diagnostics, the application at boot and toolkit builds; finishing the disks-alone pause, the archive commit and the reverted handoff; building the live network policy update; building exports, toolkit mounts and live mounts in a guest; building the live mount provider; building the startup checkpoint build on the node; building the persistent root-disk checkpoint and the maintenance loop; lifting the small refusals of takes, restores and environment updates; running the remaining acceptance vectors on the simulated backend; restoring a published snapshot on another node |
| [open-questions-control-plane.md](open-questions-control-plane.md) | The gaps the cell's lifecycle, warm stock and registered starts met, with the reading each took. Found while building the cell's lifecycle and stock; building registered starts, mount slots and zip toolkits; running the remaining acceptance vectors on the simulated backend |
| [open-questions-artifacts.md](open-questions-artifacts.md) | The gaps publication, toolkits, the standalone catalogs, remote reads, the portable formats and the encode of layered memory met, with the reading each took. Found while validating on Linux; building publication, toolkits and the standalone catalogs; building remote reads (M6); building template publication from a sandbox; building the encode of a layered checkpoint's memory; running the remaining acceptance vectors on the simulated backend |
| [open-questions-mobility.md](open-questions-mobility.md) | The gaps handoffs, migrations, protection and the rounds of a running handoff met, with the reading each took. Found while building mobility and protection; building the rounds of a running handoff; building the encode of a running handoff's rounds |
| [open-questions-disks.md](open-questions-disks.md) | The gaps that scratch disks, cuts of running disks and disk versions met, with the reading each took |
| [open-questions-mounts.md](open-questions-mounts.md) | The gaps that live mounts, toolkits and exports met once the node carried them through captures, restarts and moves, with the reading each took. Found while asking the capture rules at every capture |
| [open-questions-vmm-guest.md](open-questions-vmm-guest.md) | The gaps the VMM backends, the runs on real KVM, the VMM process pool and the guest agent met, with the reading each took. Found while building the Cloud Hypervisor series; running the acceptance scenarios on real KVM; running migrations and the VMM process pool on Firecracker; building the guest agent's hooks, reclaim, supervision and diagnostics; building Cloud Hypervisor's layered captures; rendering a cold boot's reclaim, page reporting and kernel features; deciding Firecracker's features by their proofs |
| [open-questions-sentry.md](open-questions-sentry.md) | The gaps the sentry on the switcher, its pages of numbers and its dump tool met, with the reading each took. Found while running the sentry on the switcher; building the pages of numbers; building the sentry's dump tool |

## Open measurements and team choices

### Starts in flight per node, cell against node

The API server's artifact planner passes over a node with 16 starts in flight (`api_server.max_starting_per_node`), while the node's own starts lane follows its CPUs up to
256. **Meanwhile**: both bounds, as built. Measurement with several replicas and nodes.

### Far joins

A read that joins a flight past the bytes the flight delivered waits for the prefix; how such a join is served (a second request for its own range, or a wait) is not decided.
Measurement.

### Peer transport cost

The time and provider CPU of a peer read over HTTP/2 on TLS 1.3 are not measured against the transport it replaced. Measurement.

### Started device sweep

A device a dead remote process had started (quiesced, its server's pid set) is never swept, and a process that dies between removing an immutable device's record and writing its
kept record leaves an unrecorded started device; both leak until a host reset. **Options**: take the mark's lock at recovery of a started device; write the kept record first. Low
cost; decide at implementation.

### Egress worker qualification

No flow goes through an egress gateway; worker throughput, latency and density are not qualified, and the 256 KiB socket budget per proxied connection limits throughput on long paths.
Measurement.

### Toolkit fetch overlap

A create's toolkit image fetch runs before its VM's restore, not beside it. Measurement.

### PVM qualification

A PVM node's runtime acceptance on a cloud provider's PVM host has not run. Measurement.

### Scheduler concurrency

Scheduler concurrency and independent progress of requests under load are not settled upstream. Measurement with the scheduling scale harness
([implementation/benchmarks.md](../implementation/benchmarks.md#scheduling-scale-harness)) has settled part of it here: a replica that is offered more than
its engine can place keeps every node live and refuses the excess at the tenants' queue limits (M-28). What stays open: the gate that holds a round back counts
the answers that wait for the engine, not the creates sent and not answered, so a replica whose processors are taken by other work still builds up a backlog
(37,000 to 118,000 answers at 40,000 creates a second on a laptop with twice its load) and answers late, up to the callers' deadline. **Meanwhile**: the tenants'
`max_admitted_operations` and `max_queued_operations` bound both. A bound on the creates under way in a replica needs a run on a deployment's host, because one that
is too low lets silent nodes hold back others' creates.

### OverlayBD release

The portable layer and ZFile formats must read in upstream OverlayBD's tools; the source pins no release, and its one recorded differential used a vendor
build (`v1.0.18-aenv.1`). **Meanwhile**: M0 pins a `containerd/overlaybd` release by its archive's SHA-256 and runs the differential of
[artifacts/formats.md](../artifacts/formats.md#interoperability) against it before any portable vector is frozen. Team, at M0.

### Speculation mitigations in a sentry guest

Decided by the source on 2026-11-16 and designed here: a template's `sentry_options.cpu_mitigations` (default false) keeps the guest's mitigations,
and `indirect_branch_barrier` adds an indirect branch barrier for the sentry ([sentry/README.md](../sentry/README.md#when-a-guest-runs-it)).
What stays open: the barrier's cost at the current switcher revision is not measured (an IBPB cost about 3.1 us a switch at revision 11, M-39). **Meanwhile**:
the default stays `mitigations=off`. Owner: none; a measurement at milestone M10 settles the cost.

### Windows firmware source

The qualified Windows firmware is pinned by size and digest only; the source names no project, version or build for it (its macOS firmware is EDK2's
Cloud Hypervisor release). **Meanwhile**: the firmware is an input the operator supplies, checked by digest at qualification. Team, at M9: record the
build that produced it, or qualify EDK2's Cloud Hypervisor build for Windows.

## Settled: sandbox-lab's behavior

### Base lock in a restore burst

Restores of one template map their runs under one lock of the base file, so a burst waits on it (M-5: 312 ms against 26 ms with a copy of the base each; M-6). With pieces,
joins of 4 and runs kept whole in a publication, 1,000 restores at once over one base still spend about 100 ms of each load on the lock for 186 pieces (M-273), and that
burst is the reversal condition of [memory.md](memory.md#mm-2-a-run-cap-that-grows-with-memory-joins-of-4-pages-restores-mapped-in-pieces). **Settled**: one shared
base under its lock, pieces, joins of 4, runs kept whole. **Options not taken**: a seal join of 16 pages (87 of 186 pieces gone for 3.0 MiB more in the layer, a load of 32 ms against
97 ms; the copy runs inside a guest's stop, M-274); a join of 64 (151 gone for 10.2 MiB, 13 ms); a window of loads per base (15 % in a probe, M-272); a copy per restore (costs
disk and memory density); finer locking (costs patch size).

### Node store writer on a start's answer path

A start holds the node store's one writer on its answer path (group commit is in progress upstream). **Settled**: one writer per database, as built.

### Round fetch after a target restart

A target that restarted seconds before a running move failed a round's fetch in about 10 ms, so the move ended as `target_failed`. **Cause**: the source's view of the members trails
the cell by a refresh, so it does not name the target's new incarnation yet, and the target took the first answer of the one peer it has to ask. **Settled**: that answer is busy, also where the
view still names the node's incarnation from before its restart, and a read with one peer to ask waits it out until the read's deadline
([open-questions-mobility.md](open-questions-mobility.md#smaller-readings-of-the-rounds)). **Option not taken**: the source publishes a round before it asks.

### Control process memory at CPU-sized lanes

The control process's component request is 256 MiB, while after a burst at 256 starts it held 351 to 511 MiB (M-288). **Settled**: the request stays 256 MiB, and admission
sells the rest.

### VMM threads on two NUMA nodes

With a VMM's event loop and vCPU threads on two NUMA nodes, bulk vsock transfers are up to a quarter slower (M-309). **Settled**: the scheduler places
threads, and no CPU is pinned (the owner's rule). **Options not taken**, since both pin CPUs: one NUMA node's CPU set for each VMM; the event loop's affinity to its vCPUs' node.

### A reap during a split between the API servers and the admin worker

The lost-node reap reads the admin worker's own view of a node. Where API server replicas still reach a node and only the admin worker does not, a
tenant's explicit pause of an `on_expiry: kill` sandbox goes unseen by the reap, which might tombstone it. **Settled**: a node the worker has no stream to is unreachable only
when no API server heard it either, asked in one call to each server for all such nodes of a round ([control-plane/workers.md](../control-plane/workers.md#lost-node-reap)). What stays open is a node that hangs on
the stream the worker holds and answers an API server: its reap follows the worker's probe alone (D-52 covers the node's own pauses).

### Live epoch retirement

A node that spends its marks while serving refuses native creates until restart. Retiring while serving closes every running guest's admission at once. **Settled**: as built; a node retires its epoch only at a restart.

### Device starts in a burst

Where the driver resizes started devices, the node keeps 128 disk devices and 128 memory devices started from the remote process's start. A burst of more than 128 distinct
images or checkpoints starts each further device on its path, and the first such burst also adds it: no added device of those shapes is stocked there. No such burst is
measured at these counts. On the 6.8 driver a started device fits only its exact shape, so the node keeps 128 added devices of each kind instead. **Settled**: the counts
as built; more devices started ahead would cost about 1.5 MiB of host memory each (M-297).

### Image device read-ahead

A served image device mapped as a pmem device keeps the host's read-ahead (4 MiB under a common tuning), and outside a burst's read advice a guest's fault reads that
window around itself into the device's page cache. The node sets read-ahead only on memory devices. **Settled**: as built; image devices keep the host's read-ahead
(128 KiB on them would cost one ioctl a device).

### First reads of overlay images

A build that recorded no overlay root's images' first reads left a first start across nodes to fetch each of their reads from the origin as the guest faulted, and
the image's own hint (its filesystem's metadata) names none of the files a start opens. Reopened on 2026-12-08 and **settled**, as sandbox-lab: **the build records
them**. Where the build node's VMM maps a served device as a pmem device, the recorder maps each image from a recording device of the remote process, and the build
publishes each recorded image's first reads in an image-reads document its root names ([artifacts/formats.md](../artifacts/formats.md#image-reads-document)); a `hot`
node that does not hold an image decoded warms that image's record, cut at `hydration.hot_image_cap_bytes`, and a start over a served image device plays it back
([artifacts/remote-reads.md](../artifacts/remote-reads.md#the-record-of-first-reads)). A node whose VMM maps images as drives, or decides no DAX, records none; its
images keep their own hint. **Options not taken**: the image's own hint alone; a hint from a first start on the build node (a second start to pay for, and a hint
that comes after the build's root); nothing (the images are often decoded locally; a node that has not yet decoded them reads them from the origin).

### A memory device's window cost

The first guests of a burst wait about a millisecond for each window of pages a memory device serves, and read about a hundred of them in turn. **Settled**: as built.
**Options not taken**: map from files what the node holds hot; hand a read to the pool without the runtime's lock; a prefault that yields while guests wait; a larger inline budget for
memory devices.

### Receive-side limits

A guest's bandwidth has a ceiling on its transmit side only. **Settled**: as built, with no receive-side limit (one would cost a per-packet check).
The rate of a guest's new flows was without a limit too. **Settled again on 2026-12-27**: 500 a second past a burst of 2,000, for TCP and for every other protocol, since one guest could fill the connection tracking table all guests of a node share ([node/network/enforcement.md](../node/network/enforcement.md#the-hubs-packet-path)). It is checked at the first packet of a flow and costs no per-packet check.

### Live mount provider

No production live mount provider exists; the verification provider holds every credential of the node in one process. A take picks a node with stock without reading its mount room.
**Settled**: sandbox-lab's scope: the verification provider for drills and CSI providers for production; a take reads no mount room. A managed node takes the verification provider only with `mounts.allow_shared_mount_server = true`.

### macOS cold create

A cold macOS create waits for macOS to start its third-party daemons and to name its interface (23 to 30 s observed). **Settled**: as built; a cold create waits for them.

### Pods in the sentry on a plain Kubernetes node

Answered by the owner on 2026-11-17: production runs no Kubernetes and no containerd in a sentry guest, so a sentry guest needs no
container service. A pod runs in the sentry only on a plain Kubernetes node, whose own containerd starts each container of the pod
through `agentrun-sentry-oci`, named by a RuntimeClass ([sentry/oci.md](../sentry/oci.md#where-it-runs)). What stays open is what such
a node needs, which the source has not designed either: its kernel with the switcher, booted with `aspace=on`, `ia32_emulation=off` and
`oops=panic` (the node's own boot line has no `oops=panic`); `agentrun-sentry` and `agentrun-sentry-oci` on the node, which the tools drive
does not serve; a runtime handler of containerd's runc shim whose binary is `agentrun-sentry-oci`, and a RuntimeClass that names it; and
the boundary, since the sentry is then the only one between a pod and the node's kernel, at costs approved only for a guest of the
platform. **Settled**: the runtime is specified and qualified from a drill in a sentry guest; no production path runs it.

### Store durability after a lossy restore

The control store's invariants (a tenancy is never given twice, fences rise, a version number is never reused, copy states move forward) assume that no
acknowledged commit is lost. The source leaves durability to the operator's database (synchronous replication was proposed and rejected by the owner;
the stated objectives are a recovery point of 10 minutes and a recovery time of 30), and no step after a point-in-time restore or a lossy failover reconciles
what nodes acted on: a node may hold a run at a tenancy the store no longer records, have ended a run after a lost `committed`, or have deleted a kept copy
on a lost release. **Settled**: sandbox-lab's behavior: the operator's database keeps its commits; after a restore that may have lost commits, the
runbook drains every node and evacuates before admission reopens ([operations/runbooks.md](../operations/runbooks.md#restore-the-control-store)). Neither synchronous replication nor a reconciliation from the nodes' rosters is designed.

### Operator sandbox lifetime

The Kubernetes resources carry no lifecycle field, so an operator-made sandbox runs to the deployment's default TTL and ends. The source's reconcile does not name what follows, and its dedupe by label rests on a
list that may lag a create, so two reconciles close together create twice there. **Settled**: the resources carry no lifecycle field. A `Sandbox` whose sandbox ended is never made again, and a batch replaces a replica that ended.
A create carries no idempotency key, so the operator records it in the resource's status before it is sent and repeats it only after a whole list, taken once no list can lag it
([control-plane/operator.md](../control-plane/operator.md#create)). A key on the public create would make the wait of 150 s unnecessary; it is not built.

### Store layout migration

Neither the node store nor the control store migrates a database of another layout: a node rebuilds from empty node directories after an evacuation, and the control
store has no in-place path across layouts. **Settled**: sandbox-lab's behavior: each store refuses another layout at open.

### Re-pin of a template version to a later release

A template version pins its tools image and its kernel for its life ([guest/boot-contract.md](../guest/boot-contract.md#tools-releases-and-pins)), so a
kernel fix reaches a template only through a new version. The source's owner asked for a re-pin of a version to a later release; it is not built.
**Settled**: as built; a fix reaches a template through a new version, and no version moves to a later release.
