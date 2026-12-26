# Milestones

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The ordered milestones of each release: what each builds and freezes, its host, its vertical slice, its tests, faults and measurements, and the exit that ends it |
| Owner area | engineering |
| Depends on | [product/releases.md](../product/releases.md), [architecture/workspace.md](../architecture/workspace.md), [vmm/host-qualification.md](../vmm/host-qualification.md), [implementation/test-strategy.md](test-strategy.md), [implementation/fault-injection.md](fault-injection.md), [implementation/acceptance.md](acceptance.md), [implementation/benchmarks.md](benchmarks.md) |

Each milestone states the user-visible capability, the crates of [architecture/workspace.md](../architecture/workspace.md#crates) it builds,
the contracts it freezes, the host it needs, the one path that runs end to end at its exit (the **vertical slice**), its tests by level of
[test-strategy.md](test-strategy.md#levels), its kill points by ID of [fault-injection.md](fault-injection.md), its benches by name of
[benchmarks.md](benchmarks.md#catalog), and its exit. A milestone never starts on a contract its predecessor has not frozen. Milestones of one
release may overlap where their contracts are frozen. A bench result counts only with the authority of
[benchmarks.md](benchmarks.md#authority); a run that cannot run is reported as not run.

The sentry (M10) reaches no AgentRun crate but the allocator, the error stack and the metrics encoder
([sentry/README.md](../sentry/README.md)), so its work may run beside M1 to M9 from M0's freeze; its exit needs M1's guest boot.

## M0 Foundations

| Item | Content |
|---|---|
| Release | R1 |
| Capability | None for a user. The repository builds, and every contract encodes and decodes as its vectors say |
| Builds | The cargo workspace and its `common` domain (identity, the error model and its table, the agent wire's framing), the `tools` domain (code generation, the vector copy check), the verification entry point ([architecture/workspace.md](../architecture/workspace.md#the-verification-entry-point)) Crates ([architecture/crates.md](../architecture/crates.md#the-crate-table)): `error`, `error-macro`, `allocator`, `metrics`, `metrics-macro`, `identity`, `api`, `internal-api` (models), `guest-wire` (framing), `fact-wire` (schema), `placement-wire` (schema), `domain`, `ticket` (vectors), `scheduling` (types), `network-policy` (vectors), `artifact-format`, `cow` (format), `layer-codec` (interop), `node-channel` (vectors), `codegen`, `bench` (tooling: the M0 codec measurement). |
| Freezes | [contracts/identity.md](../contracts/identity.md), [contracts/errors.md](../contracts/errors.md), every format of [vectors/README.md](../vectors/README.md#produced) and [vectors/README.md](../vectors/README.md#owed-at-milestone-m0), the schemas of `contracts/schemas/` as generated code |
| Host | Linux and macOS build hosts; no KVM. Python 3 with its standard library; the pinned code generation toolchain (`npm ci`); the `containerd/overlaybd` release that M0 pins by its archive's SHA-256 ([decisions/open-questions.md](../decisions/open-questions.md#overlaybd-release)) |
| Slice | On a fresh clone, `cargo build` generates the code from `specs/`; a test parses `ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6`, derives `ar1-t0a1b2c3-03c61udfy6ro45jtbq61g27uw-n9x8y7w6` from operation `0190f1e2-d3c4-7a5b-8c6d-7e8f90a1b2c3` and instance `0190f000-aaaa-7bbb-8ccc-0dddeeeefff0`, and maps every internal code to its public code |
| Tests | Unit; Vectors from the `fixtures/vectors/` copy ([vectors/README.md](../vectors/README.md#the-copy-in-the-implementation)); Contract (every enum value has a producer and a consumer); the boundary scripts of [architecture/workspace.md](../architecture/workspace.md#crates), each failing on a planted violation; the generated-file manifest; the check that no code cites `docs/` |
| Interoperability | LSMT and ZFile layers against the pinned OverlayBD reader and writer, as an unprivileged user in a chroot ([test-strategy.md](test-strategy.md#interoperability)), before any portable vector is frozen |
| Faults | None: M0 runs no process. Test doubles only |
| Measurements | `Codecs, CRC` (M-76) as a flow check; it decides nothing at M0 |

**Exit**: `check_vectors.py --m0` passes; the implementation's decoders decode the whole `fixtures/vectors/` copy as its expected files say; the
copy's `MANIFEST.sha256` equals `check_vectors.py --manifest`; the OverlayBD differential passes; CI is green on Linux and macOS.

**No private input.** Every input of M0 is public:

| Input | Source |
|---|---|
| The design and its vectors | `docs/`, the one input the team receives |
| Rust crates and the code generation packages | Public registries, locked by the workspace's lock files |
| The ticket vectors' Ed25519 and the LZ4 codec | RFC 8032; the public LZ4 block format |
| OverlayBD tools | A public `containerd/overlaybd` release archive, pinned by SHA-256 |
| CI hosts | Any Linux and macOS host; no hardware, kernel or account of sandbox-lab |

## M1 One VM

| Item | Content |
|---|---|
| Release | R1 |
| Capability | An operator boots one Linux guest on Firecracker and runs a command in it |
| Builds | The `vmm` domain: the driver interface and its IR ([vmm/README.md](../vmm/README.md#the-driver-interface)), the Firecracker driver, `upstream/` Firecracker with the changes of [vmm/firecracker.md](../vmm/firecracker.md); the jail ([vmm/jail.md](../vmm/jail.md)); the `guest` domain's agent core and Linux agent; the control process's start order to its listener ([node/control-process.md](../node/control-process.md#start-order)); `agentrund --doctor`; the tools drive Crates ([architecture/crates.md](../architecture/crates.md#the-crate-table)): `telemetry`, `guest-wire`, `capability`, `rtnl`, `vmm-ir`, `vmm-driver`, `vmm-firecracker`, `vmm-simulated`, `block-sys`, `node-config`, `agent-link`, `daemon`, `agent-state`, `agent-core`, `linux-agent`, `sentry-memory` (the agent's memory guard links it). |
| Freezes | [contracts/guest-wire.md](../contracts/guest-wire.md), [guest/boot-contract.md](../guest/boot-contract.md), the VM description ([vmm/README.md](../vmm/README.md#vm-description)), the owner manifest and claim ([node/restart-and-adoption.md](../node/restart-and-adoption.md#owner-lease)) |
| Host | x86_64; a probe of the running kernel, never its release ([vmm/host-qualification.md](../vmm/host-qualification.md#how-a-feature-is-decided)); Linux 6.3 or later, 6.8 functionally qualified; the required features `kvm`, `vhost_vsock`, `vmm_accounts`, `firecracker`, `firecracker_tap_queue`, `firecracker_vm_ahead`, `firecracker_threads_ahead`, `firecracker_memory_runs`, `cgroup_v2`, `clone_into_cgroup`, `erofs_utils`, `landlock` (ABI 4 or later) of [the feature matrix](../vmm/host-qualification.md#feature-matrix); the in-kernel irqchip ([KVM](../vmm/host-qualification.md#kvm)); `openat2`, `pidfd_open`, `pidfd_getfd`, `clone3`, `close_range` ([other interfaces](../vmm/host-qualification.md#other-kernel-interfaces)); ext4 for each data directory; systemd with `Type=notify`; root once for `--setup-host`; the pinned Firecracker commit and guest kernel ([pinned releases](../vmm/host-qualification.md#pinned-upstream-releases)) |
| Slice | `agentrund --doctor` passes; a harness calls the driver's `create` with a private flat copy of the image as the root disk; the agent's hello arrives on vsock; an exec of `/bin/sh -c 'echo ok'` answers `ok`; `kill` answers once the VMM has `SIGKILL`, and its pidfd reports the exit |
| Tests | Unit (IR, jail rules); Vectors (guest wire frames); Integration on KVM: boot and exec; the jail's ruleset, filters and cgroup leaf; a host without Landlock ABI 4 refused as `host.landlock` |
| Faults | KP-V1 (VMM killed during `create`), KP-G1 (agent stopped before its hello), KP-CR3 without a store: a restarted process's `discover` reports the VMM by its verified claim |
| Measurements | Levels `template` (500 ms) and `exec` (1.5 ms), design goals, as flows; `Tools boot`; `KVM guest` (M-96); `Spawn, cgroup spawn, VMM credentials` (M-51, M-48) |

**Exit**: a cold boot and an exec; the guest self-check's writer and direct-I/O reader run and agree on one boot; `--doctor` prints one line
per feature of the matrix with its choice.

## M2 Disks and memory

| Item | Content |
|---|---|
| Release | R1 |
| Capability | None for a user. A guest writes local copy-on-write disks and layered memory, is captured, folded and restored, through the driver interface and a test harness, before any node store |
| Builds | In `runtime`: the COW engine's node side (chains, holds, pins, cuts, folds, rebase), memory runs, capture and rounds; in Firecracker: the local COW engine, memory layers, the Diff snapshot into a layer, dirty page rounds, written pages ([vmm/firecracker.md](../vmm/firecracker.md#local-cow-engine)); the flat memory catalog and its reconcile ([node/memory/layers.md](../node/memory/layers.md#catalog)), without decode Crates ([architecture/crates.md](../architecture/crates.md#the-crate-table)): `cow` (engine), `chains`. |
| Freezes | [node/disks/format.md](../node/disks/format.md), the chain directories ([node/disks/chains.md](../node/disks/chains.md#chain-directories)), the run table ([node/memory/layers.md](../node/memory/layers.md#run-table)), the dirty set file ([vmm/firecracker.md](../vmm/firecracker.md#dirty-page-rounds)), the checkpoint directory ([lifecycle/pause-resume.md](../lifecycle/pause-resume.md#what-the-answer-promises)), the capture operations of [vmm/README.md](../vmm/README.md#operations) |
| Host | M1's host and: `io_uring` newer than 5.10.51 with ring restrictions; the delta root probes of [node/disks/roots.md](../node/disks/roots.md#filesystems) (`f_frsize`, `STATX_DIOALIGN`, `SEEK_DATA`/`SEEK_HOLE`, a punch, hard links, and `FS_IOC_FIEMAP` with allocate-ahead); dirty logging; `PAGEMAP_SCAN` (Linux 6.7) for the pagemap arm, both arms run; `CAP_SYS_PTRACE` for a round's copy; `vm.max_map_count` 1,048,576; two data directories (`node.data_dirs`) on two ext4 filesystems for the copies across disks ([node/disks/roots.md](../node/disks/roots.md#copies-across-disks)) |
| Slice | The harness boots a guest on a writer over a raw base; the guest writes; `snapshot` cuts every disk and the guest runs on; three cuts later a capture folds its hold at `fold_fanin` (4); `checkpoint` seals; a layered restore maps the checkpoint in pieces; three rounds and `give_back_rounds` run on a second guest |
| Tests | Unit; Vectors (the two worked examples of [node/disks/format.md](../node/disks/format.md#worked-examples)); Model: memory layers and disk chains with crashes between steps ([test-strategy.md](test-strategy.md#models)); the device dirty record against concurrent producers (V06); the capture failure table by disposition; Integration on KVM with one and four queues |
| Faults | KP-C1 to KP-C5, KP-L1 to KP-L4, KP-F1 to KP-F3, KP-R1, KP-R2, KP-M1, KP-M2, KP-RD1, KP-RD2; full, failing and slow delta roots (`dm-flakey`, `dm-error`, `dm-delay` of 200 ms against the 150 ms drain) |
| Measurements | `Local disk` (M-79, M-81 to M-87, M-90, M-91); `Local delta chain` (M-80, M-35); `Run caps, mapped runs, layered guests` (M-2 to M-7, M-30); `Capture writes, written pages` (M-56 to M-58, M-98) |

**Exit**: the rounds differential and the capture failure table pass; both models pass; M-2 to M-7 are measured and reported with their
authority; on two data directories, a capture that keeps a base of the other disk copies it on `EXDEV` and counts it in
`agentrun_node_base_copies_total`.

## M3 Node store and lifecycle

| Item | Content |
|---|---|
| Release | R1 |
| Capability | A node runs the lifecycle of [lifecycle/README.md](../lifecycle/README.md#state-machines) on one node and survives a restart of its control process with its guests |
| Builds | In `runtime`: the node store (shards, node database, lanes, the ledger), admission, the engine and the state machines of create, kill, pause, own pause, resume, snapshot, rollback, resize, touch, expiry, quarantine, the VMM exit watch and the agent probe; restart and adoption; the lifecycle verbs of [contracts/node-control.md](../contracts/node-control.md#verbs) as the harness's entry Crates ([architecture/crates.md](../architecture/crates.md#the-crate-table)): `node-store`, `launch`, `node` (engine), `node-api` (verbs). |
| Freezes | [node/store.md](../node/store.md#schema) and its layout version, the node state machines, the node-control verbs and [bodies](../contracts/node-control.md#bodies) |
| Host | M2's host and: `cgroup.threads` (Linux 6.0) and the vCPU cgroup and memory resize proofs ([lifecycle/resize.md](../lifecycle/resize.md#host-proofs)); the systemd descriptor store |
| Slice | Create by boot, pause, `SIGKILL` of the control process, adoption at restart, local resume under a new execution, snapshot, rollback, resize to 2 vCPUs, kill; the charge goes back only when the VMM's pidfd reports its exit |
| Tests | Unit; Model: the lifecycle model, every command in every state with a crash at every commit point; Contract: the node-control vectors; the writer hold counts of [node/store.md](../node/store.md#write-path) (create 2 and 0, local pause 3 and 1, local resume 2); Integration on KVM |
| Faults | KP-CR1 to KP-CR4, KP-P1 to KP-P8, KP-S1 to KP-S4, KP-RS1, KP-RS2, KP-K1 to KP-K4, KP-G2; a full or read-only shard filesystem (`store_degraded`, `unrecorded-kills`); a VMM `SIGKILL` (`vmm_exited`) and a cgroup OOM (`oom_killed`); a clock jump of the wall clock |
| Measurements | Level `snapshot` (50 ms, design goal); `Node store, node store burst` (M-42, M-52); `density` (M-94); `Guest reclaim` (M-49, M-55); `Agent guard` (M-103) |

**Exit**: the lifecycle and restart scenarios of [acceptance.md](acceptance.md#r1-standalone-node) pass; the guest self-check passes around
pauses and forks; a trace of the lifecycle suite shows no `fsync` or `fdatasync` on a shard file.

## M4 Native network

| Item | Content |
|---|---|
| Release | R1 |
| Capability | A guest reaches the network under a kernel-enforced egress policy, and a client reaches the guest through owner ingress with a ticket |
| Builds | In `runtime`: the hub, slots and their stock, the TAP queue, the sweep, the policy table, the deny set, admissions and marks, egress workers, DNS, owner ingress, the standalone ticket signer; the network process and its channel Crates ([architecture/crates.md](../architecture/crates.md#the-crate-table)): `ticket`, `tls`, `network-policy`, `node-channel` (net), `net`, `owner-ingress`, `egress` (worker), `bench-guest`. |
| Freezes | [the network channel](../contracts/node-channels.md#the-network-channel), [contracts/tickets.md](../contracts/tickets.md), [policy canonical bytes](../contracts/api/network-policies.md#canonical-bytes), [data-plane errors](../contracts/errors.md#data-plane-errors) |
| Host | M3's host and the native networking requirements of [node/network/topology.md](../node/network/topology.md#host-requirements): `nf_tables` with set element destroy, `conntrack`, `ip_forwarding`, `neighbour_limits`, `tun`, `network_tools`; `local_bind_detection` for the network process; root for the hub |
| Slice | A create with native egress and a policy that allows `allowed.test` and denies `203.0.113.0/24`; the guest reaches the allowed name and is refused the denied range; a client with a connect ticket reaches a guest port through owner ingress; a `SIGKILL` of the network process ends its connections while the kernel policy still holds |
| Tests | Vectors (policies, tickets); Unit (policy compile and lookup); Integration: the isolation scenario, DNS rebinding and ECH ([node/network/egress-workers.md](../node/network/egress-workers.md#dns-judged-by-answers)) |
| Faults | KP-N1 to KP-N3; a control process restart (the routes are stated again on the new channel) |
| Measurements | `Slot churn, conntrack, TAP datapath, hub hop` (M-10, M-46, M-47, M-62); `Egress load` (M-63, M-64); `TCP relay`; `Egress policy and runtime`; `Class isolation` |

**Exit**: the isolation scenario passes; a guest cannot reach its node.

## M5 Standalone product

| Item | Content |
|---|---|
| Release | R1 |
| Capability | A tenant uses a standalone node through the public API, the Rust SDK and the command line: templates built from OCI images, warm stock of running guests, scratch disks |
| Builds | The public API on the node ([contracts/api/README.md](../contracts/api/README.md)), running warm stock and the take ([node/warm-stock.md](../node/warm-stock.md#the-take)), template builds from OCI images ([artifacts/template-images.md](../artifacts/template-images.md#builds)), scratch disks, the CLI and the Rust SDK Crates ([architecture/crates.md](../architecture/crates.md#the-crate-table)): `mounts` (scratch), `image-builder`, `node` (warm stock), `node-api` (API), `cli`, `image-tools` (OCI), `sdk`. |
| Freezes | The public routes a standalone node serves, with `unsupported_combination` for the rest ([contracts/api/README.md](../contracts/api/README.md#surfaces)) |
| Host | M4's host; `mkfs.erofs` of erofs-utils 1.9.4 or later; `umoci` for the interoperability test |
| Slice | `agentrun` builds a template from a public OCI image, creates a sandbox (`delivery.warm: prefer`), runs an exec, a file transfer and a PTY, pauses, resumes, snapshots, rolls back and deletes it, through the CLI and again through the SDK |
| Tests | Contract: every route against its description; Interoperability: EROFS images against `mkfs.erofs` and the kernel reader, OCI layers against `umoci`; Acceptance: R1's list |
| Faults | KP-T1, KP-T2; a burst past the restore gate |
| Measurements | Levels `warm`, `snapshot`, `template`, `exec` (1, 50, 500 and 1.5 ms, design goals) with their first baselines of 10 exclusive reports ([benchmarks.md](benchmarks.md#baselines)); `snapshot --concurrency` (M-44, M-45, M-89); `Churn` (M-46, M-47); `Admitted density` (M-43); `Startup settle, overlay, freeze` (M-60, M-95) |

**Exit**: R1's acceptance list.

## M6 Remote data

| Item | Content |
|---|---|
| Release | R2 |
| Capability | A node restores a checkpoint it does not hold, from a durable origin or from a peer, and publishes its own |
| Builds | The remote process ([node/remote-process.md](../node/remote-process.md)): its channel, backings and keepers, the request scheduler, the origin client, fills, flatten, publication steps; ublk devices and their stock ([node/ublk-devices.md](../node/ublk-devices.md)); remote reads; the peer transport and range provider; publication jobs ([artifacts/publication.md](../artifacts/publication.md)); the encode and its selected result ([artifacts/encode.md](../artifacts/encode.md#the-selected-result)); flat memory image decode Crates ([architecture/crates.md](../architecture/crates.md#the-crate-table)): `singleflight`, `origin`, `layer-codec`, `remote-reads`, `uffd-sys`, `pager`, `ublk-sys`, `ublk`, `publication`, `node-channel` (remote), `remote`, `node` (remote paths), `image-tools` (remote). |
| Freezes | [the remote channel](../contracts/node-channels.md#the-remote-channel), [contracts/peer-transport.md](../contracts/peer-transport.md), the portable formats' behavior ([artifacts/formats.md](../artifacts/formats.md)), the object keys and copies ([artifacts/publication.md](../artifacts/publication.md#object-keys-and-copies)) |
| Host | M5's host and: `ublk` with `UBLK_F_USER_RECOVERY` and `UBLK_F_USER_RECOVERY_REISSUE` ([node/ublk-devices.md](../node/ublk-devices.md#recovery-by-a-new-remote-process)), the `ublk_drv` device limit 8192, `firecracker_memory_device`; an S3-compatible origin; a filesystem origin for single-host drills; two nodes; a delay emulator (`tc netem`); scratch on host NVMe |
| Slice | Node A publishes checkpoint C of a sandbox to the origin; node B, which holds nothing, restores a child of C from the origin; a third node restores C naming A as its holder and reads from A from its first read |
| Tests | Interoperability (ZFile and LSMT against OverlayBD); Unit and simulator of the fetch paths; Integration: publication lost replies, encode crash, shared device failure |
| Faults | KP-B1 to KP-B6, KP-E1 to KP-E5, KP-RS3, KP-RS4; origin latency, errors, `503`s and stalled bodies from a test double origin; peers that refuse, are busy or are partitioned; a corrupted chunk |
| Measurements | `1,000-restore populations` (M-33, M-53, M-59, M-64, M-75, M-77, M-78, M-88, M-102); `Fetch paths` (M-34, M-74); `Miss window` (M-70 to M-73); `Codecs, CRC` (M-76); `Devices, prefault, served disk, realization` (M-54, M-77, M-97, M-99, M-102); `Residual encode, equal pages` (M-61); `Template publish and start` (M-60); the remote process's bound of [architecture/budgets.md](../architecture/budgets.md#remote-process) |

The node-to-cell calls (`copies:present`, the ready transition) and the authorized restore descriptor are test doubles until M7.

**Exit**: cold restores from an origin and from a peer; the shared device failure scenario; the encode crash scenario.

## M7 Control plane

| Item | Content |
|---|---|
| Release | R2 |
| Capability | A managed cell: every capability of R2 in [product/releases.md](../product/releases.md#releases) |
| Builds, in order | M7.1 the API server, the control store on PostgreSQL (SQLite for development), Redis derived state, the fact plane, placement and the scheduler, the admin worker, the collector, the public ingress. M7.2 archive, archived resume, kept copies, fork across nodes. M7.3 registered templates, distribution, warm profiles, frozen stock, template publication from a sandbox. M7.4 toolkits and exports, live mounts, rate limits, usage and diagnostics. M7.5 the E2B facade and the Kubernetes operator with its manifests Crates ([architecture/crates.md](../architecture/crates.md#the-crate-table)): `internal-api` (M7.1 clients), `fact-wire` (M7.1), `placement-wire` (M7.1), `scheduling` (M7.1 policy), `mounts` (M7.4 live), `egress` (M7.4 exports), `node-api` (M7.1 streams), `cp-store` (M7.1), `cp-derived` (M7.1), `cp-placement` (M7.1), `cp-rules` (M7.2), `cp-api` (M7.1), `cp-e2b` (M7.5), `cp-admin`, `cp-collector` (M7.1), `cp-operator` (M7.5), `cp-sim` (tooling), `dp-ingress` (M7.1). |
| Freezes | [control-plane/store.md](../control-plane/store.md#schema), [contracts/fact-plane.md](../contracts/fact-plane.md), [contracts/placement.md](../contracts/placement.md), the node-to-cell calls ([contracts/node-control.md](../contracts/node-control.md#node-to-cell-calls)), the anchor transitions ([control-plane/anchors.md](../control-plane/anchors.md#transitions)), [contracts/e2b-facade.md](../contracts/e2b-facade.md), [control-plane/operator.md](../control-plane/operator.md) |
| Host | Three nodes of M6, two API server replicas, PostgreSQL, Redis, an S3-compatible origin; a Kubernetes cluster for the operator |
| Slice | A cell create taken from warm stock; an archived pause and its commit; an archived resume on the other node at tenancy 1; a delete that writes the tombstone; a collector round that deletes the consumed archive's copies |
| Tests | Model: anchors, collection, placement; Simulator; Contract: the pinned E2B SDK's suite (`e2b==2.26.0`); Integration and Acceptance: R2's list |
| Faults | KP-A1 to KP-A5, KP-AR1 to KP-AR4, KP-AP1, KP-W1 to KP-W3, KP-CL1 to KP-CL3; the store down; Redis down; partitions between replicas and nodes |
| Measurements | `Scheduling harness` (M-27, M-28, M-65 to M-68); `Placement` (M-25); `Placement concurrency` (M-100); `Placement rounds` (M-26); `Fact plane` (M-16, M-24); `Control store calls` (M-1, M-22); `Owner lookup` (M-17); `Ticket verify` (M-23, M-101); `TLS hop` (M-69); `Managed creates` (M-12); `Stock replay` |

**Exit**: R2's acceptance list, the delayed collector delete and the archived resume replay included.

## M8 Mobility and protection

| Item | Content |
|---|---|
| Release | R3 |
| Capability | A sandbox moves between nodes running or paused, a node is evacuated, a protected sandbox survives the loss of its host, and the node runs on Cloud Hypervisor and on PVM hosts |
| Builds | Handoffs, paused transfer, running migration and evacuation ([lifecycle/migration.md](../lifecycle/migration.md)); replica rounds and the recovery round ([lifecycle/protection-and-host-loss.md](../lifecycle/protection-and-host-loss.md)); the Cloud Hypervisor driver with [its changes](../vmm/cloud-hypervisor.md); the PVM node class ([vmm/pvm.md](../vmm/pvm.md)) Crates ([architecture/crates.md](../architecture/crates.md#the-crate-table)): `vmm-cloud-hypervisor`; and the M8 parts of crates built earlier: `node` and `node-store` (handoffs, replicas, custody), `remote` (peer imports and named-peer fetches), `publication` (the handoff's encode), `cp-admin` (the handoff, evacuation, replica and recovery rounds). |
| Freezes | `archives:handoff`, `:handoff-round`, `:abandon` and `replicas:commit`, `replicas:release` ([contracts/node-control.md](../contracts/node-control.md#node-to-cell-calls)); the handoff recovery row; the PVM KVM ABI class |
| Host | Two or more nodes that state a peer range endpoint; the pinned Cloud Hypervisor built with `io_uring`, `kvm`, `local-cow`; a PVM host with `kvm_pvm` and no vendor module ([vmm/host-qualification.md](../vmm/host-qualification.md#hosts-without-hardware-virtualization)); two hosts of different TSC rates for a restore across them |
| Slice | A running migration of a sandbox from A to B with three rounds, the stop, the commit and the confirm; then an operator retires B's incarnation and the sandbox restores from its replica on a third node |
| Tests | The guest self-check across rounds; R1's scenarios on Cloud Hypervisor and on PVM; Acceptance: R3's list |
| Faults | KP-H1 to KP-H9, KP-RP1, KP-RP2; the store down at a commit; a target that refuses the hold; a lost commit answer |
| Measurements | The stop (M-31); host-loss recovery (M-32); `Local disk` on Cloud Hypervisor (M-83); its stock (M-92) and offloads (M-93); `KVM guest`, PVM against hardware KVM; the owed runs "Stops and handoffs" of [benchmarks.md](benchmarks.md#owed-runs) |

**Exit**: R3's acceptance list.

## M9 Other guests

| Item | Content |
|---|---|
| Release | R4 |
| Capability | Windows, macOS and Android guests, their desktop services, and the browser RDP bridge |
| Builds | [guest/windows.md](../guest/windows.md), [guest/macos.md](../guest/macos.md), [the Android mode](../guest/linux-agent.md#android-mode), [guest/desktop-services.md](../guest/desktop-services.md), [control-plane/desktop-gateway.md](../control-plane/desktop-gateway.md) Crates ([architecture/crates.md](../architecture/crates.md#the-crate-table)): `desktop-protocol`, `dp-desktop-gateway`, `macos-agent`, `macos-desktop`, `macos-sys`, `windows-agent`, `windows-desktop`, `desktop-web`. |
| Freezes | The desktop protocol ([guest/desktop-services.md](../guest/desktop-services.md#protocol)); each profile's admitted operations and refusals |
| Host | Cloud Hypervisor with the macOS device changes; the Windows firmware the operator supplies, checked by digest ([decisions/open-questions.md](../decisions/open-questions.md#windows-firmware-source)); the third-party base images; the Android kernel with the ashmem change |
| Slice | A Windows create, an exec and a screen read through the gateway in a browser; a macOS create and an accessibility request; an Android create from its startup checkpoint |
| Tests | Acceptance: R4's guest list; a refusal for each refused operation of each profile |
| Faults | A hung agent service; a gateway session revoked on close and on fork |
| Measurements | Quiet-host restores of each profile, which replace the single readings of M-18 |

**Exit**: R4's guest acceptance list.

## M10 The sentry

| Item | Content |
|---|---|
| Release | R4 |
| Capability | Tenant processes of a sentry guest run in the sentry; containerd runs pods with `sentry-oci` |
| Builds | The switcher patch and the seven crates of [the sentry](../sentry/README.md), in the steps S1 to S10 of [its rebuild order](../sentry/README.md#rebuild-order) Crates ([architecture/crates.md](../architecture/crates.md#the-crate-table)): `sentry-kernel`, `sentry`, `sentry-control`, `sentry-memory`, `sentry-oci`, `sentry-fuzz`, `aspace-sys`. |
| Freezes | [The switcher interface](../sentry/switcher.md), the sentry's control channel, the OCI command line ([sentry/oci.md](../sentry/oci.md#the-command-line)) |
| Host | The pinned guest kernel with the switcher; a KASAN and lockdep build of it for S2; the pinned gVisor test sources and release; containerd for the OCI drills; Firecracker and Cloud Hypervisor nodes |
| Slice | A template with `sentry: true` boots on a node; the agent starts the sentry; `bash`, `git` and `python3` run in it; a containerd pod runs with `sentry-oci` |
| Tests | Each step's exit of [the rebuild order](../sentry/README.md#rebuild-order); the gate ([sentry/gates.md](../sentry/gates.md)); the drills of [sentry/oci.md](../sentry/oci.md#the-drills) |
| Measurements | [The sentry performance comparison](benchmarks.md#sentry-performance-comparison), which never stands in for the gate |

**Exit**: the gate passes in full.
