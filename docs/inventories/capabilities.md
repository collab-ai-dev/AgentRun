# Capability inventory

| Field | Value |
|---|---|
| Status | Inventory. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | Every workspace package, unit, manifest, SDK, image recipe, contract, architecture page and open feature issue of sandbox-lab at the source checkpoint, with its place in the AgentRun final target and first release, any exclusion with its reason, and its owning anchor |
| Owner area | product |

## How to read a row

- **Final target** is `yes` for every built capability, every capability that an open feature issue marks in progress, and the four mandatory capabilities (the sentry and `sentry-oci`, macOS guests with their desktop, the desktop gateway, the Kubernetes operator).

- **First release** names the release of [product/releases.md](../product/releases.md) that first carries it: `R1` (standalone Linux node), `R2` (managed cell), `R3` (mobility and protection), `R4` (other guest profiles and the sentry). `tooling` is a development tool, built when the milestone that uses it starts.

- **Exclusion** is empty unless the item is not in the final target; the owner approved every exclusion of [product/capabilities.md](../product/capabilities.md#excluded) on 2026-11-30.

## Workspace packages

| Capability | sandbox-lab evidence | AgentRun crate | Final target | First release | Exclusion | Anchor |
|---|---|---|---|---|---|---|
| The framed protocol to g-agent after the HTTP Upgrade: generated protobuf envelope, `control_json` bodies, frame limits, the wire version. | `crates/common/agent-wire` | `agentrun-guest-wire` | yes | R1 |  | [contracts/guest-wire.md](../contracts/guest-wire.md) |
| Installs jemalloc as the global allocator on Linux for every binary but the exempted ones; `NAME` for start logs. | `crates/common/allocator` | `agentrun-allocator` | yes | R1 |  | [architecture/workspace.md#crates](../architecture/workspace.md#crates) |
| Generated models of the lifecycle and agent contracts. | `crates/common/api` | `agentrun-api`, `agentrun-guest-wire` | yes | R1 |  | [contracts/api/README.md](../contracts/api/README.md) |
| Artifact manifests and identities, and the generated artifact peer messages. | `crates/common/artifact-types` | `agentrun-identity`, `agentrun-artifact-format`, `agentrun-remote-reads` | yes | R2 |  | [artifacts/README.md](../artifacts/README.md) |
| What a node's host can do: each capability probed once, decided by its choice, logged and exported the same way. | `crates/common/capability` | `agentrun-capability` | yes | R1 |  | [vmm/host-qualification.md#feature-matrix](../vmm/host-qualification.md#feature-matrix) |
| Validated control-plane vocabulary: wire adapters, canonical request digests, warm keys and template references, and the checks the API server, `cp-store` and `sandboxlet` share. | `crates/common/cp-domain` | `agentrun-identity`, `agentrun-domain` | yes | R2 |  | [architecture/workspace.md#crates](../architecture/workspace.md#crates) |
| Typed desktop grants, helper requests and certificate descriptors; accessibility requests, answers and their bounds. | `crates/common/desktop-protocol` | `agentrun-desktop-protocol` | yes | R4 |  | [guest/desktop-services.md#protocol](../guest/desktop-services.md#protocol) |
| `StatusCode`, `ErrorExt`, `StackError` and `BoxedError`; re-exports snafu and the macro. | `crates/common/error` | `agentrun-error` | yes | R1 |  | [architecture/workspace.md#errors](../architecture/workspace.md#errors) |
| The `#[stack_trace_debug]` proc macro that writes `Debug` and `StackError` for snafu enums. | `crates/common/error-macro` | `agentrun-error-macro` | yes | R1 |  | [architecture/workspace.md#errors](../architecture/workspace.md#errors) |
| Every identifier, defined once: tenants, mount domains, sandboxes, node tags, nodes, executions, artifacts, content digests. | `crates/common/identity` | `agentrun-identity` | yes | R1 |  | [contracts/identity.md](../contracts/identity.md) |
| The stderr `tracing` setup, request IDs, the event and request series every process keeps, and phase timing (`perf`). | `crates/common/logging` | `agentrun-telemetry` | yes | R1 |  | [operations/metrics.md#logs](../operations/metrics.md#logs) |
| Counters, gauges and histograms with closed labels, the registry, the one encoder of the Prometheus text, and the export to files. | `crates/common/metrics` | `agentrun-metrics` | yes | R1 |  | [operations/metrics.md](../operations/metrics.md) |
| Serves `/metrics` for a registry on the address that a process names, or on its default loopback address. | `crates/common/metrics-http` | `agentrun-telemetry` | yes | R1 |  | [operations/metrics.md](../operations/metrics.md) |
| `#[derive(Label)]` and `#[derive(Collect)]`. | `crates/common/metrics-macro` | `agentrun-metrics-macro` | yes | R1 |  | [operations/metrics.md](../operations/metrics.md) |
| Network policy identities, the canonical form a policy compiles to, and how policies compose. | `crates/common/network-policy` | `agentrun-network-policy` | yes | R1 |  | [node/network/enforcement.md#policy-representation](../node/network/enforcement.md#policy-representation) |
| The generated node fact contract and the roster set, digest, journal, codec and consumer view both ends share. | `crates/common/proto-node` | `agentrun-fact-wire` | yes | R2 |  | [contracts/fact-plane.md](../contracts/fact-plane.md) |
| The generated placement gRPC protocol and checked conversions to scheduling types. | `crates/common/proto-placement` | `agentrun-placement-wire` | yes | R2 |  | [contracts/placement.md](../contracts/placement.md) |
| Wakes a task when a record file that another process publishes by rename changes, on inotify; the reader keeps a timer beside it. | `crates/common/record-watch` | `agentrun-node-channel` | yes | R2 |  | [artifacts/remote-reads.md](../artifacts/remote-reads.md) |
| The rtnetlink requests that set a link, an address, a neighbour and a route, sent with no `ip` process. | `crates/common/rtnl` | `agentrun-rtnl` | yes | R1 |  | [node/network/topology.md](../node/network/topology.md) |
| Pure, replayable policy: guarantees, HDRR, weighted DRF and bounded backfill. | `crates/common/scheduling-policy` | `agentrun-scheduling` | yes | R2 |  | [control-plane/scheduling.md](../control-plane/scheduling.md) |
| Transport-independent scheduling vocabulary and state machines, with no I/O. | `crates/common/scheduling-types` | `agentrun-scheduling` | yes | R2 |  | [control-plane/scheduling.md](../control-plane/scheduling.md) |
| One question in flight per key; concurrent askers share the first answer. Used by owner resolution in the API server and the ingress proxy. | `crates/common/singleflight` | `agentrun-singleflight` | yes | R2 |  | [control-plane/anchors.md#owner-resolution](../control-plane/anchors.md#owner-resolution) |
| The one Ed25519 sandbox capability ticket: signer and offline verifier. | `crates/common/ticket` | `agentrun-ticket` | yes | R1 |  | [contracts/tickets.md](../contracts/tickets.md) |
| Mutual TLS for the internal hops: one identity a process, a listener that serves TLS, cleartext or both (`Incoming`), and the pooled HTTP/2 and gRPC connectors. | `crates/common/tls` | `agentrun-tls` | yes | R2 |  | [security/keys-and-credentials.md#transport](../security/keys-and-credentials.md#transport) |
| Backend-neutral VM description: shape, devices, filesystems, NICs, capabilities and jail shapes. | `crates/common/vm-ir` | `agentrun-guest-wire`, `agentrun-vmm-ir` | yes | R1 |  | [vmm/README.md#vm-description](../vmm/README.md#vm-description) |
| Generated control-plane wire DTOs. | `crates/common/wire-cp` | `agentrun-api`, `agentrun-internal-api` | yes | R2 |  | [contracts/api/README.md](../contracts/api/README.md) |
| Generated models of the e2b REST subset this deployment serves. | `crates/common/wire-e2b` | `agentrun-cp-e2b` | yes | R2 |  | [contracts/e2b-facade.md](../contracts/e2b-facade.md) |
| Cloud Hypervisor backend for release line 55, built from `third_party/cloud-hypervisor`. Standard vhost-user-fs and hotplug. | `crates/vmm/cloudhv` | `agentrun-vmm-cloud-hypervisor` | yes | R3 |  | [vmm/cloud-hypervisor.md](../vmm/cloud-hypervisor.md) |
| The `VmDriver` trait, the capability matrix, config validation, cgroup leaves, the process pool, run-directory layout, a VMM's account, ruleset and own directory, the inputs every VMM reads, and the local COW chains of a VM's ... | `crates/vmm/core` | `agentrun-vmm-driver`, `agentrun-chains` | yes | R1 |  | [vmm/README.md](../vmm/README.md) |
| Firecracker backend: one external process per VM, a pre-spawned process pool, CPU templates, snapshots. | `crates/vmm/firecracker` | `agentrun-vmm-firecracker` | yes | R1 |  | [vmm/firecracker.md](../vmm/firecracker.md) |
| A development backend that runs the node control path with no KVM and no isolation. | `crates/vmm/simulated` | `agentrun-vmm-simulated` | yes | R1 |  | [vmm/README.md#the-simulated-backend](../vmm/README.md#the-simulated-backend) |
| Durable origins: one content-addressed interface over S3-compatible storage and a local directory. | `crates/runtime/artifact-origin` | `agentrun-origin` | yes | R2 |  | [artifacts/publication.md#object-keys-and-copies](../artifacts/publication.md#object-keys-and-copies) |
| The peer transport of the remote process: HTTP/2 on TLS 1.3 with raw Ed25519 keys, the range, root and document reads on one endpoint, and the connections it keeps to providers. | `crates/runtime/artifact-peer` | `agentrun-remote-reads` | yes | R2 |  | [contracts/peer-transport.md](../contracts/peer-transport.md) |
| The range broker: byte-range reads of immutable objects from sources, the sparse chunk cache, accounting. | `crates/runtime/artifact-range` | `agentrun-remote-reads` | yes | R2 |  | [artifacts/remote-reads.md](../artifacts/remote-reads.md) |
| Experimental local raw-base COW state and asynchronous I/O shared by both VMM adapters. | `crates/runtime/block-core` | `agentrun-cow` | yes | R1 |  | [node/disks/README.md](../node/disks/README.md) |
| Safe read-only Linux block-device identity, file extent and file mapping queries | `crates/runtime/block-sys` | `agentrun-block-sys` | yes | R1 |  | [node/disks/roots.md](../node/disks/roots.md) |
| The node's durable origin: publication roots, what a publication stores and fetches, and the request plane every origin call passes. | `crates/runtime/durable-origin` | `agentrun-publication` | yes | R2 |  | [artifacts/publication.md](../artifacts/publication.md) |
| Egress policy, mode selection and credentials, with no adapter. | `crates/runtime/egress` | `agentrun-network-policy` | yes | R1 |  | [node/network/egress-workers.md](../node/network/egress-workers.md) |
| A decoder of the EROFS layout a toolkit image and an overlay layer are written in: the superblock, the inodes and the directory blocks, with a test writer. | `crates/runtime/erofs` | `agentrun-layer-codec` | yes | R2 |  | [node/toolkits-and-exports.md](../node/toolkits-and-exports.md) |
| Template images from a file tree: tar layers applied into a tree, an EROFS overlay root, each encoded as a remote image; and a toolkit's EROFS image from a tar stream. | `crates/runtime/image-builder` | `agentrun-image-builder` | yes | R1 |  | [artifacts/template-images.md#builds](../artifacts/template-images.md#builds) |
| The template and snapshot store: content-imported flat images, and the one helper that copies a file (it never clones). | `crates/runtime/imgstore` | `agentrun-block-sys`, `agentrun-chains` | yes | R1 |  | [node/disks/roots.md](../node/disks/roots.md) |
| Owner ingress session identity, lifecycle fences and forwarded metadata. | `crates/runtime/ingress` | `agentrun-ticket`, `agentrun-owner-ingress` | yes | R1 |  | [node/network/ingress.md](../node/network/ingress.md) |
| Pure launch planning, admission and resource ownership for a start; no I/O and no clock. | `crates/runtime/launch` | `agentrun-launch` | yes | R1 |  | [node/admission-and-capacity.md](../node/admission-and-capacity.md) |
| What a sandbox wrote over an overlay root, read in user space from its disk's ext4 and its layers' EROFS with no mount, as the tar stream a layer is built from. | `crates/runtime/layer-encoder` | `agentrun-image-builder` | yes | R2 |  | [artifacts/template-images.md#layers-from-a-sandbox](../artifacts/template-images.md#layers-from-a-sandbox) |
| Mount declarations, proof-carrying endpoints, providers, the exporter, the ledger port and the orchestrator. | `crates/runtime/mounts` | `agentrun-mounts` | yes | R2 |  | [node/mounts.md](../node/mounts.md) |
| Host networking primitives for native networking: namespaces, links, nf_tables, admissions. | `crates/runtime/net` | `agentrun-net` | yes | R1 |  | [node/network/topology.md](../node/network/topology.md) |
| The read-only NFSv3 and MOUNT server of toolkit mounts and exports over EROFS images, with handles and listings that are functions of the image. | `crates/runtime/nfs-export` | `agentrun-egress` | yes | R2 |  | [node/toolkits-and-exports.md#export-server](../node/toolkits-and-exports.md#export-server) |
| What the node's own channels share: `major.minor` versions, frames, record helpers, golden fixtures, the peer check. | `crates/runtime/node-channel` | `agentrun-node-channel` | yes | R1 |  | [contracts/node-channels.md](../contracts/node-channels.md) |
| What a publication lays out and sends: a checkpoint's closure, its memory and disk chains, the send to the durable origin. | `crates/runtime/publication` | `agentrun-publication` | yes | R2 |  | [artifacts/publication.md](../artifacts/publication.md) |
| Byte relay: HTTP Upgrade to vsock and passed-descriptor pipes. | `crates/runtime/relay` | `agentrun-agent-link` | yes | R1 |  | [node/network/ingress.md](../node/network/ingress.md) |
| The remote process: every guest's remote memory and rootfs backing, fills, publication steps, the scheduler, the channel server. | `crates/runtime/remote` | `agentrun-node-config`, `agentrun-remote` | yes | R2 |  | [node/remote-process.md](../node/remote-process.md) |
| The strict OverlayBD Native v1 reader and writer, and `RemoteBlockManifestV1`. | `crates/runtime/remote-block` | `agentrun-layer-codec` | yes | R2 |  | [artifacts/formats.md](../artifacts/formats.md) |
| The control process's client of the remote channel and its watch on whether the remote process serves. | `crates/runtime/remote-client` | `agentrun-node-channel` | yes | R2 |  | [contracts/node-channels.md](../contracts/node-channels.md) |
| The ZFile block codec for disk layers and memory generations: layout, bounded encoder, random-access decode. | `crates/runtime/remote-codec` | `agentrun-layer-codec` | yes | R2 |  | [artifacts/formats.md](../artifacts/formats.md) |
| ublk supervision, queue workers and the safe device session. | `crates/runtime/remote-device` | `agentrun-ublk` | yes | R2 |  | [node/ublk-devices.md](../node/ublk-devices.md) |
| The remote plane's data formats: extents, publication chunks, block and memory manifests, the seal receipt. | `crates/runtime/remote-format` | `agentrun-artifact-format` | yes | R2 |  | [artifacts/formats.md](../artifacts/formats.md) |
| `RemoteMemoryManifestV1`, the generation chain, and the per-VM `userfaultfd` pager. | `crates/runtime/remote-memory` | `agentrun-pager` | yes | R2 |  | [node/memory/layers.md](../node/memory/layers.md) |
| What both node processes decide alike about a remote image's objects: origins, range identity, chain open, fill plans. | `crates/runtime/remote-origins` | `agentrun-remote-reads` | yes | R2 |  | [artifacts/remote-reads.md](../artifacts/remote-reads.md) |
| The remote channel as a contract: protobuf messages, backing specs and the records the remote process leaves. | `crates/runtime/remote-wire` | `agentrun-node-channel` | yes | R2 |  | [contracts/node-channels.md](../contracts/node-channels.md) |
| The node binary and engine: the control process, and the entry points of `sandboxlet remote`, `sandboxlet net` and `sandboxlet remote-ask`. | `crates/runtime/sandboxlet` | `agentrun-vmm-driver`, `agentrun-chains`, `agentrun-node-config`, `agentrun-node-store`, `agentrun-launch`, `agentrun-mounts`, `agentrun-net`, `agentrun-image-builder`, `agentrun-node`, `agentrun-node-api`, `agentrun-daemon` | yes | R1 |  | [node/control-process.md](../node/control-process.md) |
| The network process: owner ingress, the relay to each guest agent, native egress interception, the network channel, a desktop guest's screen and pointer. | `crates/runtime/traffic` | `agentrun-node-channel`, `agentrun-owner-ingress`, `agentrun-egress` | yes | R1 |  | [node/network/README.md](../node/network/README.md) |
| Raw ublk UAPI: ABI structures, command encoding and the `io_uring` submissions. | `crates/runtime/ublk-sys` | `agentrun-ublk-sys` | yes | R2 |  | [node/ublk-devices.md](../node/ublk-devices.md) |
| Raw `userfaultfd` UAPI: ABI structures, ioctl encoding, descriptor passing. | `crates/runtime/uffd-sys` | `agentrun-uffd-sys` | yes | R2 |  | [node/memory/layers.md](../node/memory/layers.md) |
| `cp-admin`: stateless fenced workers for durable operations, the fact and reap tenure, and quota reconciliation. | `crates/control-plane/admin` | `agentrun-internal-api`, `agentrun-cp-admin` | yes | R2 |  | [control-plane/workers.md](../control-plane/workers.md) |
| `cp-api-server`: the stateless public and internal API, authorization, owner resolution, lifecycle routing, tickets. | `crates/control-plane/api-server` | `agentrun-internal-api`, `agentrun-cp-api` | yes | R2 |  | [control-plane/api-servers.md](../control-plane/api-servers.md) |
| `cp-collector`: the only process that deletes from a durable origin, by acknowledged condemnation. | `crates/control-plane/collector` | `agentrun-internal-api`, `agentrun-cp-collector` | yes | R2 |  | [artifacts/collection.md](../artifacts/collection.md) |
| Rebuildable state in Redis or memory: the directory, approximate quota, deadlines. | `crates/control-plane/derived` | `agentrun-cp-derived` | yes | R2 |  | [control-plane/store.md#derived-state](../control-plane/store.md#derived-state) |
| The e2b-compatible REST facade the API server mounts, its simulated cell and the SDK conformance suite. | `crates/control-plane/e2b-api` | `agentrun-cp-e2b` | yes | R2 |  | [contracts/e2b-facade.md](../contracts/e2b-facade.md) |
| `cp-operator`: the Kubernetes intent adapter over control-plane REST. | `crates/control-plane/operator` | `agentrun-cp-operator` | yes | R2 |  | [control-plane/operator.md](../control-plane/operator.md) |
| The canonical synchronous create boundary and the one-time node workload encoding. | `crates/control-plane/placement-api` | `agentrun-cp-api` | yes | R2 |  | [control-plane/scheduling.md](../control-plane/scheduling.md) |
| The composition root that drives admitted placements onto nodes. | `crates/control-plane/placement-engine` | `agentrun-cp-placement` | yes | R2 |  | [control-plane/scheduling.md](../control-plane/scheduling.md) |
| The decisions of a pause, a kill, a pending restore and an obsolete run, as pure functions the cell's processes share. | `crates/control-plane/rules` | `agentrun-cp-rules` | yes | R2 |  | [lifecycle/archive.md](../lifecycle/archive.md) |
| Each tenant's request rate on the public APIs, as GCRA budgets in each replica's memory. | `crates/control-plane/rate-limit` | `agentrun-cp-api` | yes | R2 |  | [control-plane/api-servers.md#rate-limits](../control-plane/api-servers.md#rate-limits) |
| The placement worker: fairness arbitration, candidate selection, node connection actors, offers. | `crates/control-plane/scheduler` | `agentrun-cp-placement` | yes | R2 |  | [control-plane/scheduling.md](../control-plane/scheduling.md) |
| `cp-sim`: deterministic fault and scale workloads (`deadline-workload`, `node-workload`, `churn-workload`, `quota-dst`, `store-workload`, `scheduling`, `warm-workload`, `mobility-workload`). | `crates/control-plane/sim` | `agentrun-cp-sim` | yes | tooling |  | [implementation/test-strategy.md#models](../implementation/test-strategy.md#models) |
| `cp-store` and `cp-store-maintenance`: the authoritative anchor, operation, policy and artifact store, with backup and drill. | `crates/control-plane/store` | `agentrun-cp-store` | yes | R2 |  | [control-plane/store.md](../control-plane/store.md) |
| Stateless browser WebSocket and pinned RDP TLS adapter over guest port capabilities. | `crates/data-plane/desktop-gateway` | `agentrun-dp-desktop-gateway` | yes | R4 |  | [control-plane/desktop-gateway.md](../control-plane/desktop-gateway.md) |
| `ingress-proxy`: public ingress that verifies tickets offline and routes by node tag or read-only owner resolution. | `crates/data-plane/ingress` | `agentrun-dp-ingress` | yes | R2 |  | [control-plane/ingress.md](../control-plane/ingress.md) |
| The agent protocol's server in a Linux or macOS guest: connections, dispatch, exec, sessions, files and forwards; the Unix process, file and vsock code both share; Linux's PTYs, watches and bwrap isolated execution; and the ... | `crates/guest/agent-core` | `agentrun-agent-core` | yes | R1 |  | [guest/linux-agent.md](../guest/linux-agent.md) |
| The agent protocol's state with no I/O and no runtime: output rings by offset under one budget, byte budgets, the agent's bounds, remembered answers. | `crates/guest/agent-state` | `agentrun-agent-state` | yes | R1 |  | [guest/linux-agent.md](../guest/linux-agent.md) |
| The raw interface of the guest kernel's address space switcher: request numbers and structures | `crates/sentry/aspace-sys` | `agentrun-aspace-sys` | yes | R4 |  | [sentry/switcher.md](../sentry/switcher.md) |
| g-agent, PID 1 in a Linux or Android guest: the core below with the Linux platform, which serves mounts, filesystem readiness, quiesce and thaw, a restore's seed, hot plug and workspaces. Binary `g-agent`. | `crates/guest/linux-agent` | `agentrun-linux-agent` | yes | R1 |  | [guest/linux-agent.md](../guest/linux-agent.md) |
| The macOS guest's agent: the agent core with the macOS platform, a root launchd daemon serving the agent protocol over `AF_VSOCK`. Binary `g-agent-macos`. | `crates/guest/macos-agent` | `agentrun-macos-agent` | yes | R4 |  | [guest/macos.md](../guest/macos.md) |
| One-shot macOS accessibility helper outside the resident agent: tree reads, presses, values, focus and keys. Binary `g-desktop-macos`. | `crates/guest/macos-desktop` | `agentrun-macos-desktop` | yes | R4 |  | [guest/desktop-services.md#macos](../guest/desktop-services.md#macos) |
| Raw macOS accessibility and event bindings; empty off macOS. | `crates/guest/macos-sys` | `agentrun-macos-sys` | yes | R4 |  | [guest/desktop-services.md#macos](../guest/desktop-services.md#macos) |
| The guest's user-space kernel: starts, serves the control channel, and runs tenant processes in application address spaces | `crates/sentry/sentry` | `agentrun-sentry` | yes | R4 |  | [sentry/README.md](../sentry/README.md) |
| The sentry's control channel: its frames and their encoding, shared by the sentry and its launcher | `crates/sentry/sentry-control` | `agentrun-sentry-control` | yes | R4 |  | [sentry/confinement.md#control-channel](../sentry/confinement.md#control-channel) |
| A fuzzer of the sentry's system call dispatch, run as a process inside the sentry: random calls with adversarial arguments, one child at a time. | `crates/sentry/sentry-fuzz` | `agentrun-sentry-fuzz` | yes | R4 |  | [sentry/gates.md](../sentry/gates.md) |
| The Linux semantics of the sentry: processes, memory records, files, signals and the system calls of its tenant processes, on a platform trait | `crates/sentry/sentry-kernel` | `agentrun-sentry-kernel` | yes | R4 |  | [sentry/README.md](../sentry/README.md) |
| An OCI runtime with runc's command line: containerd's runc shim starts each container in a sentry of its own | `crates/sentry/sentry-oci` | `agentrun-sentry-oci` | yes | R4 |  | [sentry/oci.md](../sentry/oci.md) |
| The rules that end a process before the guest kernel's OOM killer, shared by the sentry and the Linux agent's memory guard; the charge of a program's loadable segments. | `crates/sentry/sentry-memory` | `agentrun-sentry-memory` | yes | R4 |  | [sentry/architecture.md](../sentry/architecture.md#crates-and-the-platform-boundary) |
| The native Windows guest service: the agent protocol over vsock, exec, files and forwarding. Binary `g-agent-windows`. | `crates/guest/windows-agent` | `agentrun-windows-agent` | yes | R4 |  | [guest/windows.md](../guest/windows.md) |
| One-shot native account, RDP listener and certificate setup outside the resident agent. | `crates/guest/windows-desktop` | `agentrun-windows-desktop` | yes | R4 |  | [guest/desktop-services.md#windows](../guest/desktop-services.md#windows) |
| Protobuf code generation for the agent wire, node facts, placement and artifact peer contracts; run only by `npm run codegen`. | `crates/tools/apigen` | `agentrun-codegen` | yes | tooling |  | [architecture/workspace.md#code-generation](../architecture/workspace.md#code-generation) |
| `sandbox-bench` and 62 `sandbox-bench-*` binaries; links `sandboxlet` for the measurements that need the engine. | `crates/tools/bench` | `agentrun-bench` | yes | tooling |  | [implementation/benchmarks.md](../implementation/benchmarks.md) |
| The probes and the CPU load that sandbox-bench-class-isolation runs inside its guests | `crates/tools/bench-class-guest` | `agentrun-bench-guest` | yes | tooling |  | [implementation/benchmarks.md](../implementation/benchmarks.md) |
| `sandbox`: node lifecycle calls through `sandbox-sdk`, and offline egress policy compilation. | `crates/tools/cli` | `agentrun-cli` | yes | R1 |  | [operations/README.md#command-line](../operations/README.md#command-line) |
| Rust browser UI for the pinned IronRDP WebAssembly client. | `crates/tools/desktop-web` | `agentrun-desktop-web` | yes | R4 |  | [control-plane/desktop-gateway.md#browser-client](../control-plane/desktop-gateway.md#browser-client) |
| `sandbox-oci-template`: one image of an OCI layout as a template, an EROFS overlay root. | `crates/tools/oci-template` | `agentrun-image-tools` | yes | R1 |  | [artifacts/template-images.md#builds](../artifacts/template-images.md#builds) |
| `sandbox-remote-image`: producer tooling for remote block images and the Native v1 conformance corpus. | `crates/tools/remote-image` | `agentrun-image-tools` | yes | R2 |  | [artifacts/formats.md](../artifacts/formats.md) |
| The Rust client of the node API and the cluster API | `sdks/rust` | `agentrun-sdk` | yes | R1 |  | [contracts/api/README.md#sdks](../contracts/api/README.md#sdks) |

## Units, manifests and host files

| Capability | sandbox-lab evidence | Final target | First release | Exclusion | Anchor |
|---|---|---|---|---|---|
| Control process unit | `deploy/systemd/sandboxlet.service` | yes | R1 |  | [operations/units-and-manifests.md](../operations/units-and-manifests.md#node-units) |
| Remote process unit | `deploy/systemd/sandboxlet-remote.service` | yes | R2 |  | [operations/units-and-manifests.md](../operations/units-and-manifests.md#node-units) |
| Network process unit | `deploy/systemd/sandboxlet-net.service` | yes | R1 |  | [operations/units-and-manifests.md](../operations/units-and-manifests.md#node-units) |
| Host files: sysusers, tmpfiles, udev rules, modprobe, sysctl, networkd | `deploy/systemd/sandboxlet.{sysusers,tmpfiles,rules,modprobe,sysctl}.conf`, `sandboxlet.network` | yes | R1 |  | [operations/units-and-manifests.md](../operations/units-and-manifests.md#host-files) |
| Control-plane units and target | `deploy/systemd/{cp-api-server,cp-store,cp-admin,cp-collector,ingress-proxy}.service`, `sandbox-cp.target`, `*.env.example` | yes | R2 |  | [operations/units-and-manifests.md](../operations/units-and-manifests.md#control-plane-units) |
| Control-plane Kubernetes manifests | `kubernetes/control-plane/*` | yes | R2 |  | [operations/units-and-manifests.md](../operations/units-and-manifests.md#kubernetes-manifests) |
| Data-plane Kubernetes manifests | `kubernetes/data-plane/*` | yes | R2 |  | [operations/units-and-manifests.md](../operations/units-and-manifests.md#kubernetes-manifests) |
| A balloon priority class (`PriorityClass sandbox-balloon`, value -1000, never preempting); no node DaemonSet exists at the checkpoint (removed with its configmap and RBAC) | `kubernetes/daemonset/*` | no | — | Not needed: nodes run under systemd only, and no controller accounts a balloon | [operations/units-and-manifests.md](../operations/units-and-manifests.md#kubernetes-manifests) |
| Kubernetes operator manifests (deployment, RBAC) | `kubernetes/operator/*` | yes | R2 |  | [control-plane/operator.md](../control-plane/operator.md#manifests) |

## Build and engineering files

| Capability | sandbox-lab evidence | Final target | First release | Exclusion | Anchor |
|---|---|---|---|---|---|
| Toolchain pin and targets | `rust-toolchain.toml`, `Cargo.toml` `[workspace.package]` | yes | R1 |  | [implementation/build.md](../implementation/build.md#toolchain-and-targets) |
| Dependency catalog | `Cargo.toml` `[workspace.dependencies]` | yes | R1 |  | [implementation/build.md](../implementation/build.md#dependency-catalog) |
| Build profiles | `Cargo.toml` `[profile.*]` | yes | R1 |  | [implementation/build.md](../implementation/build.md#build-profiles) |
| Allocator and build-time settings | `.cargo/config.toml`, `crates/common/allocator` | yes | R1 |  | [implementation/build.md](../implementation/build.md#allocator-and-build-time-settings) |
| Workspace lints | `Cargo.toml` `[workspace.lints]`, `clippy.toml` | yes | R1 |  | [implementation/build.md](../implementation/build.md#lints-and-third-party-policy) |
| Third-party policy | `deny.toml` | yes | R1 |  | [implementation/build.md](../implementation/build.md#lints-and-third-party-policy) |
| Code generation | `package.json`, `openapitools.json`, `scripts/codegen/`, `crates/tools/apigen` | yes | R1 |  | [implementation/build.md](../implementation/build.md#code-generation) |
| VMM builds | `scripts/install-firecracker-build.sh`, `scripts/install-cloud-hypervisor-build.sh`, `scripts/vmm-local-core.py` | yes | R1 |  | [implementation/build.md](../implementation/build.md#the-vmm-binaries) |
| Guest kernel and tools drive builds | `images/guest/build-firecracker-kernel.sh`, `images/guest/build-tools-drive.sh`, `images/guest/build-agent-disk.sh` | yes | R1 |  | [implementation/build.md](../implementation/build.md#guest-images) |
| Control-plane images | `deploy/control-plane.Dockerfile`, `deploy/ingress-proxy.Dockerfile` | yes | R2 |  | [implementation/build.md](../implementation/build.md#control-plane-images) |
| Verification gates | `scripts/ci.sh`, `scripts/ci-lib.sh`, `scripts/check-*.sh` | yes | R1 |  | [implementation/build.md](../implementation/build.md#gates-in-order) |
| Lossy log writer | `crates/common/logging` (`init_lossy`) | yes | R1 |  | [operations/metrics.md](../operations/metrics.md#logs) |

## SDKs and images

| Capability | sandbox-lab evidence | Final target | First release | Exclusion | Anchor |
|---|---|---|---|---|---|
| Rust SDK | `sdks/rust` (also a package row) | yes | R1 |  | [contracts/api/README.md](../contracts/api/README.md#sdks) |
| Guest kernel build | `images/guest/build-firecracker-kernel.sh` | yes | R1 |  | [guest/boot-contract.md](../guest/boot-contract.md#kernel) |
| Tools drive build and its tests | `images/guest/build-tools-drive.sh`, `test-build-tools-drive.sh`, `tools-init`, `resolv.conf` | yes | R1 |  | [guest/boot-contract.md](../guest/boot-contract.md#tools-drive) |
| Isolated execution helper build | `images/guest/build-bwrap.sh` | yes | R1 |  | [guest/boot-contract.md](../guest/boot-contract.md#tools-drive-build-checks) |
| SDK daemon build | `images/guest/build-envd.sh` | yes | R2 |  | [guest/boot-contract.md](../guest/boot-contract.md#tools-drive) |
| Agent disk build | `images/guest/build-agent-disk.sh` | yes | R4 |  | [guest/boot-contract.md](../guest/boot-contract.md#agent-disk) |
| macOS image preparation and OpenCore | `images/macos/prepare.sh`, `opencore.py` | yes | R4 |  | [guest/macos.md](../guest/macos.md#image-preparation) |
| Windows image preparation | `images/windows/{autounattend.xml,bootstrap.ps1,prepare.ps1,diagnostics.ps1}` | yes | R4 |  | [guest/windows.md](../guest/windows.md#image-preparation) |

## Contracts

| Capability | sandbox-lab evidence | Final target | First release | Exclusion | Anchor |
|---|---|---|---|---|---|
| Public cluster API | `specs/control-plane.yaml` | yes | R2 |  | [contracts/api/README.md](../contracts/api/README.md) |
| Internal control-plane API (node control, store) | `specs/control-plane-internal.yaml` | yes | R2 |  | [contracts/node-control.md](../contracts/node-control.md) |
| Standalone node API | `specs/sandbox-lifecycle.yaml`, `sandbox-lifecycle.schema.json` | yes (as one surface with the public API) | R1 |  | [contracts/api/README.md](../contracts/api/README.md#surfaces) |
| Agent API and wire | `specs/agent-api.yaml`, `agent-api.schema.json`, `agent-wire.proto`, `agent-frames.rs` | yes | R1 |  | [contracts/guest-wire.md](../contracts/guest-wire.md) |
| E2B facade contract | `specs/e2b-compat.yaml` | yes | R2 |  | [contracts/e2b-facade.md](../contracts/e2b-facade.md) |
| Node facts | `specs/node-facts.proto` | yes | R2 |  | [contracts/fact-plane.md](../contracts/fact-plane.md) |
| Placement protocol | `specs/placement.proto` | yes | R2 |  | [contracts/placement.md](../contracts/placement.md) |
| Artifact peer protocol | `specs/artifact-peer.proto` | yes | R2 |  | [contracts/peer-transport.md](../contracts/peer-transport.md) |
| Guest runtime and environment | `specs/guest-runtime.rs`, `specs/guest-environment.rs` | yes | R1 |  | [guest/linux-agent.md](../guest/linux-agent.md#environment) |
| VM description and snapshot formats | `specs/vm-spec.rs`, `firecracker-snapshot.rs`, `cloudhv-snapshot.rs` | yes | R1 |  | [vmm/README.md](../vmm/README.md#vm-description) |
| Memory run table | `specs/memory-runs.rs` | yes | R1 |  | [node/memory/layers.md](../node/memory/layers.md#formats) |
| Local COW layout | `specs/local-cow-prototype.rs` | yes | R1 |  | [node/disks/format.md](../node/disks/format.md) |
| Image root and content | `specs/image-root.rs`, `image-content.rs` | yes | R2 |  | [artifacts/formats.md](../artifacts/formats.md) |
| Desktop protocol | `specs/desktop.rs` | yes | R4 |  | [guest/desktop-services.md](../guest/desktop-services.md#protocol) |
| Generated models | `specs/generated/*` | yes (generated from the contracts) | R1 |  | [architecture/workspace.md](../architecture/workspace.md#code-generation) |

## Architecture areas

| Capability | sandbox-lab evidence | Final target | First release | Exclusion | Anchor |
|---|---|---|---|---|---|
| Invariants | `docs/architecture/invariants.md` | yes | R1 |  | [architecture/invariants.md](../architecture/invariants.md) |
| Security model | `docs/architecture/security.md` | yes | R1 |  | [security/README.md](../security/README.md) |
| Engineering practice | `docs/architecture/engineering.md` | yes | R1 |  | [implementation/README.md](../implementation/README.md) |
| Public data plane | `docs/architecture/data-plane.md` | yes | R2 |  | [control-plane/ingress.md](../control-plane/ingress.md) |
| Node processes and modes | `docs/architecture/node/README.md` | yes | R1 |  | [node/README.md](../node/README.md) |
| Control process | `docs/architecture/node/control-process.md` | yes | R1 |  | [node/control-process.md](../node/control-process.md) |
| Node lifecycle flows | `docs/architecture/node/sandbox-lifecycle.md` | yes | R1 |  | [lifecycle/README.md](../lifecycle/README.md) |
| Admission and capacity | `docs/architecture/node/admission-and-capacity.md` | yes | R1 |  | [node/admission-and-capacity.md](../node/admission-and-capacity.md) |
| VMM layer | `docs/architecture/node/vmm.md` | yes | R1 |  | [vmm/README.md](../vmm/README.md) |
| Guest agent and envd | `docs/architecture/node/guest.md` | yes | R1 |  | [guest/linux-agent.md](../guest/linux-agent.md) |
| Guest profiles | `docs/architecture/node/guest-profiles.md` | yes | R1 |  | [guest/README.md](../guest/README.md) |
| Sentry | `docs/architecture/node/sentry.md` | yes | R4 |  | [sentry/README.md](../sentry/README.md) |
| Storage | `docs/architecture/node/storage.md` | yes | R1 |  | [node/disks/README.md](../node/disks/README.md) |
| Memory | `docs/architecture/node/memory.md` | yes | R1 |  | [node/memory/README.md](../node/memory/README.md) |
| ublk devices | `docs/architecture/node/ublk-devices.md` | yes | R2 |  | [node/ublk-devices.md](../node/ublk-devices.md) |
| Remote process | `docs/architecture/node/remote-process.md` | yes | R2 |  | [node/remote-process.md](../node/remote-process.md) |
| Network | `docs/architecture/node/network.md`, `network-configuration.md`, `network-enforcement.md`, `network-workers.md` | yes | R1 |  | [node/network/README.md](../node/network/README.md) |
| Mounts | `docs/architecture/node/mounts.md` | yes | R2 |  | [node/mounts.md](../node/mounts.md) |
| Toolkits and exports | `docs/architecture/node/toolkits.md` | yes | R2 |  | [node/toolkits-and-exports.md](../node/toolkits-and-exports.md) |
| Windows desktop | `docs/architecture/node/windows-desktop.md` | yes | R4 |  | [guest/desktop-services.md](../guest/desktop-services.md#windows) |
| macOS desktop | `docs/architecture/node/macos-desktop.md` | yes | R4 |  | [guest/desktop-services.md](../guest/desktop-services.md#macos) |
| Control-plane shape | `docs/architecture/control-plane/README.md` | yes | R2 |  | [control-plane/README.md](../control-plane/README.md) |
| APIs and the E2B facade | `docs/architecture/control-plane/api.md` | yes | R2 |  | [control-plane/api-servers.md](../control-plane/api-servers.md) |
| Cluster lifecycle | `docs/architecture/control-plane/sandbox-lifecycle.md` | yes | R2 |  | [control-plane/anchors.md](../control-plane/anchors.md) |
| Control store and derived state | `docs/architecture/control-plane/store.md` | yes | R2 |  | [control-plane/store.md](../control-plane/store.md) |
| Workers, collector, operator | `docs/architecture/control-plane/workers.md` | yes | R2 |  | [control-plane/workers.md](../control-plane/workers.md) |
| Templates and warm stock | `docs/architecture/control-plane/templates-and-warm-stock.md` | yes | R2 |  | [control-plane/templates.md](../control-plane/templates.md) |
| Scheduling | `docs/architecture/control-plane/scheduling.md` | yes | R2 |  | [control-plane/scheduling.md](../control-plane/scheduling.md) |
| Fact plane | `docs/architecture/control-plane/fact-plane.md` | yes | R2 |  | [control-plane/facts.md](../control-plane/facts.md) |
| Artifacts | `docs/architecture/artifacts/README.md` | yes | R2 |  | [artifacts/README.md](../artifacts/README.md) |
| Artifact transport | `docs/architecture/artifacts/transport.md` | yes | R2 |  | [artifacts/remote-reads.md](../artifacts/remote-reads.md) |
| Artifact formats | `docs/architecture/artifacts/formats.md` | yes | R2 |  | [artifacts/formats.md](../artifacts/formats.md) |
| Template production | `docs/architecture/artifacts/templates.md` | yes | R1 |  | [control-plane/templates.md](../control-plane/templates.md) |
| Contracts and versioning | `docs/architecture/contracts.md` | yes | R1 |  | [contracts/README.md](../contracts/README.md) |
| Crate map | `docs/architecture/crates.md` | yes | R1 |  | [architecture/workspace.md](../architecture/workspace.md) |

## Open feature issues

| Capability | sandbox-lab evidence | Final target | First release | Exclusion | Anchor |
|---|---|---|---|---|---|
| Host-loss recovery of running sandboxes by replicas | Issue 133 (in progress) | yes | R3 |  | [lifecycle/protection-and-host-loss.md](../lifecycle/protection-and-host-loss.md) |
| A checkpoint whose lower is a pmem device restores on a node that does not hold the lower decoded | Issue 207 (in progress) | yes | R2 |  | [node/disks/roots.md](../node/disks/roots.md#lower-images) |
| Tenant reads of resource usage and logs | Issue 208 (in progress) | yes | R2 |  | [contracts/api/sandboxes.md](../contracts/api/sandboxes.md#usage-and-diagnostics) |
| Warm stock releases memory while it waits | Issue 457 (in progress) | yes | R2 |  | [node/warm-stock.md](../node/warm-stock.md#frozen-stock) |
| Explicit restart of a declared application | Issue 460 (in progress) | yes | R1 |  | [contracts/api/sandboxes.md](../contracts/api/sandboxes.md#application) |
| Android guests | Issue 478 (in progress) | yes | R4 |  | [guest/linux-agent.md](../guest/linux-agent.md#android-mode) |
| Hosts without hardware virtualization (PVM) | Issue 485 (in progress) | yes | R3 |  | [vmm/host-qualification.md](../vmm/host-qualification.md#hosts-without-hardware-virtualization) |
| macOS guests | Issue 488 (in progress); mandatory | yes | R4 |  | [guest/macos.md](../guest/macos.md) |
| A shared scale harness for scheduling policies and replica skew | Issue 503 (in progress) | yes | tooling |  | [implementation/benchmarks.md](../implementation/benchmarks.md#scheduling-scale-harness) |
| Sentry user-space kernel | Issue 508 (needs a decision); mandatory | yes | R4 |  | [sentry/README.md](../sentry/README.md) |
| `sentry-oci` | Issue 529 (in progress); mandatory | yes | R4 |  | [sentry/oci.md](../sentry/oci.md) |
| Attribution of an intercepted flow to the guest process that opened it | Issue 013 (deferred) | no | — | Not built and deferred upstream; adds a per-flow guest lookup on the egress path | [product/capabilities.md](../product/capabilities.md#excluded) |
| A live shared directory for a Firecracker guest (virtio-fs) | Issue 030 (open) | no | — | Not built; Firecracker has no virtio-fs; NFS live mounts serve the need | [product/capabilities.md](../product/capabilities.md#excluded) |
| Mounts of external storage products beyond the CSI and NFS providers | Issue 156 (open) | no | — | Not built; production providers come through CSI drivers | [product/capabilities.md](../product/capabilities.md#excluded) |
| An outbound credential that stays on the host | Issue 161 (needs a decision) | no | — | Not built | [product/capabilities.md](../product/capabilities.md#excluded) |
| Running resize of vCPUs and memory | Issue 190 (open); the resize call is built | yes (as built) | R1 |  | [lifecycle/resize.md](../lifecycle/resize.md) |
| A running sandbox's writable disk grows | Issue 191 (deferred) | no | — | Not built; the owner ranks disk resize low | [product/capabilities.md](../product/capabilities.md#excluded) |
| IPv4 destinations from an IPv6-only node (NAT64) | Issue 192 (deferred) | no | — | Not built and deferred | [product/capabilities.md](../product/capabilities.md#excluded) |
| A subscription to a sandbox's lifecycle events | Issue 211 (open) | no | — | Not built; operations and their event streams cover asynchronous work | [product/capabilities.md](../product/capabilities.md#excluded) |
| A domain rule that sends only the domain's TCP through the network process; an egress gateway | Issue 433 (open) | no | — | Not built | [product/capabilities.md](../product/capabilities.md#excluded) |
| A qualified Cloud Hypervisor backend on a managed node at current upstream | Issue 441 (open) | yes | R3 |  | [vmm/cloud-hypervisor.md](../vmm/cloud-hypervisor.md) |
| A live S3 mount kept across a pause and a resume on another node | Issue 442 (open); remount on resume is built for NFS live mounts | yes (as built) | R2 |  | [node/mounts.md](../node/mounts.md#remount-generations) |
| Publication of an overlay root with its source's memory | Issue 456 phase 1 built (DR-466, 2026-11-13); later phases open | yes (phase 1) | R2 |  | [artifacts/template-images.md](../artifacts/template-images.md#layers-from-a-sandbox) |
| Environment updates that reach every process launcher | Issue 458 (open); environment updates are built for the agent's launcher | yes (as built) | R1 |  | [contracts/api/sandboxes.md](../contracts/api/sandboxes.md#environment) |
| Windows images from AgentRun's own base | Issue 464 (deferred) | no | — | Deferred; Windows starts from an external preinstalled base | [product/capabilities.md](../product/capabilities.md#excluded) |
| A Windows diagnostics product entry and console | Issue 465 (deferred) | no | — | Deferred | [product/capabilities.md](../product/capabilities.md#excluded) |
| An extension of the macOS desktop: PTY sessions, and commands in the user's session | Issue 496 (open) | no | — | Not built; the macOS agent runs commands as root | [product/capabilities.md](../product/capabilities.md#excluded) |
| An extension of the desktop services: a live, interactive screen (beyond still images) | Issue 497 (open) | no | — | Not built; the macOS desktop service serves still screens, pointer, keys and accessibility, which the final target keeps | [product/capabilities.md](../product/capabilities.md#excluded) |
