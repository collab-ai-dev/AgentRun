# Workspace: decisions and difficulties

| Field | Value |
|---|---|
| Status | Informative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The architecture-defining decisions of the workspace's crate decomposition: layering by crate rather than by directory, the crates merged and split from sandbox-lab's packages, and the closures the checks hold fixed |
| Owner area | decisions |
| Depends on | [decisions/README.md](README.md#how-to-read-a-record), [architecture/workspace.md](../architecture/workspace.md), [architecture/crates.md](../architecture/crates.md) |

Evidence is sandbox-lab's records DR-26, CP-DR-07, DR-87, DR-418 and DR-156 and its manifests at `311cb7b651` (which change nothing
in them since `83ea0d651b`): 100 packages, 485 normal first-party edges, 19 dev-only edges and no build edge, counted from the
manifests without a build.

## Decisions

### WS-1. Layers are rules per crate, checked over the whole graph

| Field | Record |
|---|---|
| Problem | sandbox-lab's directories are domains, not layers: 13 of its edges run against them (2 from `common` to `runtime`, 3 from the control plane and 1 from the data plane to `runtime`, 7 from `vmm` to `runtime`), and its one plane check names a single crate. The control process links the network process's crate for its channel (19 files of the engine name it) and reads its configuration defaults from the remote process's crate |
| Baseline | Thirteen layering rules stated per crate, each held by a check that fails closed ([architecture/crates.md](../architecture/crates.md#layering-rules)); formats, the origin client and the forwarded ticket metadata move to `common`; both node channels live in one crate that depends only on `common` crates and the VM IR |
| Alternatives | Keep layering by directory and add exceptions (each exception is a hole the next change widens); one check per claimed boundary as sandbox-lab has (two of its claimed boundaries have no check) |
| Cost | None at run time. The byte source of a layer read is generic and statically dispatched, so no block read pays a dynamic call (design goal, not measured) |
| Failure | A violating edge fails the build before it merges |
| Evidence | Inferred: the manifests and the boundary scripts, read without a run. DR-26, CP-DR-07, DR-87 |
| Qualification | The boundary checks of [architecture/crates.md](../architecture/crates.md#boundary-checks), each proved on a planted violation |
| Reversal | None foreseen |

### WS-2. 85 crates: a crate exists only for a reason the compiler holds

| Field | Record |
|---|---|
| Problem | Some of sandbox-lab's 100 packages split for a noun (a pure crate per type family, a client inside each caller), and one holds 155,000 lines whose internal boundaries are conventions |
| Baseline | A crate is a deployable's root, an owner of state, a format or a process nothing else may touch, something a consumer must link without its neighbours, or code that must stay free of I/O ([architecture/crates.md](../architecture/crates.md#the-crate-table)). 31 packages merge into 13 crates; the control process spreads over five crates of its own (configuration, node store, engine, interfaces, binary) and six others |
| Alternatives | Keep sandbox-lab's split (it carries the layering faults of WS-1); one crate per process (the channel, the formats and the codecs could then not be linked apart) |
| Cost | None at run time; none of the merges changes a behaviour |
| Failure | A merge that hides a boundary shows as a check that cannot be written; none was found |
| Evidence | Inferred from the manifests, the sources' module roots and their sizes; the table below. Not verified: whether the E2B facade checks rate limits through its backend interface in every path |
| Qualification | M0 builds the workspace's `common` crates and the checks; each later milestone adds the crates the table names |
| Reversal | A crate whose consumers need it without a neighbour it merged with splits again |

The merges and splits, by AgentRun crate:

| AgentRun crate | From | Reason | Evidence |
|---|---|---|---|
| artifact-format (common) | remote-format, artifact-types | Formats sat in `runtime` while 2 common and 2 control-plane crates need them; the collector cannot obey the plane rule otherwise | cp-domain `Cargo.toml:15`, vm-ir `:10`, admin `:23`, api-server `:38`; remote-format `lib.rs:1-12` |
| origin (common) | artifact-origin | The collector is the only deleter and must link the origin client | collector `Cargo.toml:16`, symbols `DurableOrigin, ObjectKey, ObjectKind, FilesystemOrigin` |
| ticket (common) | ticket + forwarded metadata of runtime ingress | The public ingress needs only the forwarded metadata keys and the SDK port from the node's ingress crate | dp-ingress `Cargo.toml:17`; uses `forwarded::{ForwardedMetadataKey, ForwardedScheme}`, `http::SDK_PORT` |
| guest-wire | agent-wire + agent models of api + guest names of vm-ir | The Linux agent links every lifecycle model and the VM description for a few constants | `crates/common/api/src/lib.rs:5-8` (`pub mod agent` over one `models`); linux-agent `Cargo.toml:21,27,40` |
| scheduling | scheduling-types, scheduling-policy | Both pure; every crate that takes the policy also takes the types (cp-api-server, placement-engine, scheduler, sim, bench) | manifests |
| network-policy | network-policy, egress | Both pure policy semantics from one document; egress core has no adapter | egress `lib.rs:1-5`, network-policy `lib.rs:1` |
| telemetry | logging, metrics-http | Both the process edge; metrics-http is 79 lines | sizes at HEAD |
| internal-api | wire-cp (internal) + per-process clients | One typed client per internal contract instead of one per caller | api-server `src/client.rs:1050` (`HttpControlClient`), admin `src/lib.rs:2357` (`store_url`) (inferred duplication) |
| block-sys | block-sys + copy helper of imgstore | The range broker and the Firecracker driver link the template store for one copy function | artifact-range `Cargo.toml:13` (`copy::copy_data` only); firecracker `driver/snapshot.rs:595` |
| chains | vmm-core chain modules + imgstore + sandboxlet disk and part modules | Chain files are node storage; drivers call cut and seal on them but own none | vmm-core `src/chains.rs:131-284`, `chains/memory.rs`, `deltas.rs:598`; runtime crates import `shards::ranked`, `Usage::of`, `SnapshotMemory` from vmm-core |
| layer-codec | remote-block, remote-codec, erofs | Pure codecs; the LSMT reader names the range broker's sources in 18 files, which drags the broker into every producer | remote-block `Cargo.toml:10`; `src/native/reader.rs` and 17 more |
| remote-reads | artifact-range, artifact-peer, remote-origins | remote-origins (700 lines) exists to share decisions made with the broker and the peer client | remote-origins `lib.rs:1-8`; its only use of launch is `RemoteSourceClass` (`Cargo.toml:15`) |
| publication | publication, durable-origin | durable-origin is what a publication stores and fetches; it depends on the channel client | durable-origin manifest (remote-client, remote-origins, remote-wire) |
| node-channel | node-channel, record-watch, remote-wire, remote-client, traffic channel and wire | One versioning rule and one vector set for both channels; the control process stops linking the network process crate | sandboxlet `Cargo.toml:58`; 19 engine files name `sandbox_traffic::channel/wire/routes` |
| owner-ingress | ingress, traffic (ingress half) | One process, one crate; the public ingress took only forwarded metadata from the session crate (moved to ticket), and the engine takes only the idle state of sessions, which the network channel carries | traffic `Cargo.toml:16`; dp-ingress uses `forwarded::*`, `http::SDK_PORT`; the engine uses `sessions::IdleState` (13 uses) |
| agent-link (kept) | relay | Both the control process (agent sessions, readiness, probes) and the network process (relay) dial guest agents, so the link cannot live in either process crate | engine uses `upgrade::AgentSession`, `RelayError::AgentRejected`, `upgrade::application_sync`; traffic `Cargo.toml:24` |
| egress | traffic (egress half), nfs-export | The egress worker serves the export server | traffic `src/egress` 6,244 lines; `node/toolkits-and-exports.md#export-server` |
| image-builder | image-builder, layer-encoder | Both encode a tree or a disk as an EROFS layer and remote image; one owner page | layer-encoder `lib.rs:1-8` |
| cp-placement | scheduler, placement-engine | The engine is the composition root of fairness, scheduler and node with one consumer | placement-engine `lib.rs:1-7` |
| cp-api | api-server, placement-api, rate-limit | The create boundary is an HTTP boundary of the API server; rate limits are its memory | placement-api `lib.rs:1-6`; rate-limit `lib.rs:1-8` |
| cp-e2b | e2b-api, wire-e2b | Generated models with one consumer | wire-e2b has 1 reverse dependency |
| image-tools | oci-template, remote-image | Two offline producers over the same builder | manifests |
| sandboxlet (155k lines) split | node-config, node-store, launch (absorbs arithmetic), mounts, net, node, node-api, daemon | Each piece owns state or a format nobody else may touch; today the boundaries are conventions inside one crate | `src/lib.rs:29-92` (64 modules); `src/service/` 72k lines; `src/store/` 8k + `store.rs` 3.7k; `config.rs` 4.5k + `config/` 2.9k |
| kept | agent-state + agent-core (DR-418); every `-sys` crate; the 7 sentry crates; fact-wire apart from placement-wire | Compiler-held boundary (no runtime; unsafe confinement; separate freeze discipline) | DR-418 Alternatives; proto-node `lib.rs:3-7` |

### WS-3. The COW engine's closure is fixed

| Field | Record |
|---|---|
| Problem | Both upstream VMM builds link the COW engine by path, and each VMM build's identity digests the source of what it links |
| Baseline | `agentrun-cow` depends only on the block bindings and the error stack, and a check refuses any growth of that closure ([architecture/crates.md](../architecture/crates.md#layering-rules), rule 3) |
| Alternatives | Let the engine link the chains or identity crates (every VMM build would then carry them and change identity with them) |
| Cost | None |
| Failure | A growth fails the build |
| Evidence | Inferred: each upstream lock file holds exactly four first-party crates (the engine, its block bindings, the error crate and its derive) |
| Qualification | The closure check |
| Reversal | None foreseen |

## Difficulties

None beyond the records: the decomposition is a packaging of mechanisms whose difficulties the other area pages hold.
