# Build and toolchain

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | Everything a developer needs to set the repository up and build every artifact from an empty clone: the toolchain and targets, the dependency catalog, build profiles, the allocator, lints and the third-party policy, code generation, the VMM binaries, the guest images, the control-plane images and the verification gates in order |
| Owner area | engineering |
| Depends on | [architecture/workspace.md](../architecture/workspace.md), [architecture/crates.md](../architecture/crates.md), [vmm/host-qualification.md](../vmm/host-qualification.md#pinned-upstream-releases), [guest/boot-contract.md](../guest/boot-contract.md), [implementation/milestones.md](milestones.md) |

[architecture/workspace.md](../architecture/workspace.md) says where code goes and the rules it keeps; this page says how it is
built. Every version below is a pin: a change of one is a reviewed change of this page and of the lock files.

## Toolchain and targets

| Item | Value |
|---|---|
| Rust | 1.97.1, with `rustfmt` and `clippy`, pinned by `rust-toolchain.toml`. `workspace.package.rust-version` is the same version: there is no separate minimum-supported window, and an upgrade moves both in one change |
| Edition and resolver | Edition 2024; resolver 3 |
| Workspace members | `crates/<domain>/*` for each domain of [architecture/crates.md](../architecture/crates.md), and `sdks/rust` |
| Targets | `x86_64-unknown-linux-musl` and `aarch64-unknown-linux-musl` (the guest agent; the static node binaries), `x86_64-pc-windows-gnu` (the Windows agent's cross-check, M9), `wasm32-unknown-unknown` (`agentrun-desktop-web`) |
| Hosts | The workspace builds, lints and unit-tests on Linux and macOS; KVM, network-namespace and vsock checks run on Linux/KVM only |

## Dependency catalog

Every dependency is declared once in the root `[workspace.dependencies]` with a justification; a crate names it with
`workspace = true`. These choices shape the architecture and are part of the design:

| Purpose | Crate and pin | Why this one |
|---|---|---|
| Async runtime | `tokio` 1 (`rt-multi-thread`, `macros`, `net`, `io-util`, `signal`, `time`, `sync`; `fs` and `process` only in the crates that need them, never in the guest agent), `tokio-util` 0.7, `tokio-stream` 0.1 | One runtime family for every process; no library starts a runtime of its own |
| HTTP | `axum` 0.8 (servers), `hyper` 1 and `hyper-util` 0.1 (HTTP/1 client), `http` 1, `tower` 0.5 | The node control API, the public API, the facade |
| gRPC and protobuf | `tonic` 0.14 with `tonic-prost` 0.14, `prost` 0.14.4; generation by `prost-build` 0.14.4 and `tonic-prost-build` 0.14 with `protoc-bin-vendored` 3.2.0 | No system `protoc` |
| Node store | `rusqlite` 0.41 (`bundled`, `backup`) | SQLite built with the flags of [Allocator and build-time settings](#allocator-and-build-time-settings) |
| Control store | `postgres` 0.19.14 (synchronous, called on the store's blocking threads), `tokio-postgres` 0.7.18 for its TLS traits only | [control-plane/store.md](../control-plane/store.md) |
| Derived state | `redis` 1.4 (`tokio-comp`, `connection-manager`, `script`; no default features) | The directory and the deadline mirror |
| Kubernetes | `kube` 4.2.0 (`client`, `derive`, `runtime`, `rustls-tls`, `ring`), `k8s-openapi` 0.28.0 (`v1_36`) | The operator only |
| TLS | `rustls` 0.23.46 or later with `ring` as the only provider, `tokio-rustls` 0.26, `hyper-rustls` 0.27, `rustls-native-certs` 0.8 | No OpenSSL |
| Signatures and digests | `ed25519-dalek` 2, `sha2` 0.10, `hmac` 0.12, `subtle` 2, `ring` 0.17 (AES-256-GCM and system randomness; rustls's provider already) | Tickets, peer identity, content names, a toolkit build's sealed source |
| Compression and checksums | `zstd` 0.14, `lz4_flex` 0.11, `crc-fast` 1.10 and `crc32c` 0.6, `flate2` 1 with `zlib-rs`, `tar` 0.4, `zip` 9 | Formats of [artifacts/formats.md](../artifacts/formats.md) |
| Kernel interfaces | `io-uring` 0.7, `nix` 0.29, `rustix` 1.1.6 or later, `libc` 0.2, `netlink-packet-route` 0.33, `netlink-sys` 0.9, `socket2` 0.6 | The engine, ublk, the network plane |
| Concurrency | `parking_lot` 0.12, `arc-swap` 1, `crossbeam-utils` 0.8, `ahash` 0.8.12, `memchr` 2.8.3 | The lock and hashing rules of [architecture/workspace.md](../architecture/workspace.md#unsafe-code-locks-hashing) |
| Errors, logs, CLI | `snafu` 0.8, `tracing` 0.1, `tracing-subscriber` 0.3 (`env-filter`, `json`), `clap` 4 | The error stack of [architecture/workspace.md](../architecture/workspace.md#errors) |
| Identity and data | `uuid` 1 (`v4`, `v5`, `v7`), `serde` 1, `serde_json` 1, `toml` 0.9, `jiff` 0.2, `ipnet` 2, `idna` 1 |  |
| Allocator | `tikv-jemallocator` 0.7 (`unprefixed_malloc_on_supported_platforms`) | [Allocator and build-time settings](#allocator-and-build-time-settings) |
| Tests | `proptest` 1, `loom` 0.7 (behind `cfg(loom)`), `tempfile` 3 |  |

## Build profiles

| Profile | Settings | Used for |
|---|---|---|
| `release` | `codegen-units = 1`, `lto = "thin"`, `strip = "symbols"`. **No `panic = "abort"`**: Cargo ignores panic settings in the bench and test profiles, so setting it here makes unwind and abort conflict in `cargo bench` | Every host binary |
| `guest-agent` | Inherits `release`; `lto = "fat"`, `opt-level = 3` | The Linux agent on the tools drive: every exec, file call and port forward of a guest runs through it. Evidence (sandbox-lab), M-325, lab host, musl, no default features: file 4,896,192 → 4,125,472 bytes, `.text` 2,819,358 → 3,268,558 bytes, build 46 → 67 s; the speed gain is not measured |
| `release-sentry` | Inherits `release`; `lto = "fat"`, `opt-level = 3`, `debug = "line-tables-only"`, `strip = "none"` | The sentry ([sentry/README.md](../sentry/README.md)); the tools drive takes a copy stripped of line tables |

**The symbols of a release program** are kept beside it, for a debugger and for the kill points of
[fault-injection.md](fault-injection.md#kill-points). The program is linked with them (`CARGO_PROFILE_RELEASE_STRIP=none`), and
`scripts/keep-symbols.sh target/release/agentrund` moves them into `agentrund.debug`. Both files carry the build ID of that link, so the
symbols of another build are told apart; the code of the program is the one that ships.

Firecracker's own release profile aborts on panic and is left as upstream sets it. Cloud Hypervisor is built at
`opt-level = 3` ([The VMM binaries](#the-vmm-binaries)).

## Allocator and build-time settings

Every workspace binary, the control plane's included, links `agentrun-allocator`, which installs jemalloc as the global
allocator on Linux and the system allocator elsewhere; the Linux agent and the code generator are exempt, and no library links
it ([architecture/crates.md](../architecture/crates.md)). The `unprefixed_malloc_on_supported_platforms` feature makes
jemalloc the process's `malloc`, so the bundled SQLite shares its heap. `.cargo/config.toml` bakes the settings in at build
time, each with `force = true`:

| Variable | Value | Why |
|---|---|---|
| `JEMALLOC_SYS_WITH_MALLOC_CONF` | `narenas:16,tcache_max:4096` | A bounded arena count for processes with hundreds of threads; `MALLOC_CONF` still overrides it at run time |
| `LIBSQLITE3_FLAGS` | `-USQLITE_ENABLE_MEMORY_MANAGEMENT -DSQLITE_DEFAULT_MEMSTATUS=0` | No global memory statistics mutex in SQLite ([node/store.md](../node/store.md)) |

Evidence (sandbox-lab): `tcache_max:4096` took the remote process's peak in a cell of 1,000 restores from 8,942 to 8,067 MiB,
restore p50/p99 from 6,114/7,435 to 5,734/7,111 ms and read-back p50 from 35,268 to 30,449 ms; every thread together waited
7.9 s on arena locks over a cell, 7 of 80,695 on-CPU samples, so the arenas stay at 16. **Not taken:** `percpu_arena:percpu`
(240 arenas: 63 % more peak memory, nothing faster), `background_thread:true` (no peak lowered) and `tcache:false` (a lower
peak and faster restores in one cell, not the chosen trade). All M-346. SQLite's two process-wide mutexes had made a step hold
its shard's writer 2.8 times as long (M-52).

## Lints and third-party policy

**Workspace lints** (`[workspace.lints]`, each failing under `-D warnings`): rustc `unsafe_op_in_unsafe_fn`,
`missing_debug_implementations`, `unexpected_cfgs` with `cfg(loom)` declared; clippy `undocumented_unsafe_blocks`,
`unwrap_used`, `expect_used`, `dbg_macro`, `todo`. A panic in a long-lived process ends the request that hit it, and one
between two updates under a lock leaves the next holder a half-made state, so an impossible state is a typed refusal.

**`clippy.toml`**: `allow-unwrap-in-tests`, `allow-expect-in-tests`, `allow-panic-in-tests`; `large-error-threshold = 256`;
disallowed methods `File::sync_all` and `sync_data` (std and tokio) and `rustix::fs::fsync` and `fdatasync`, except where data
is explicitly published, backed up or cut for consistency ([architecture/hot-paths.md](../architecture/hot-paths.md)); disallowed
types `std::sync::Mutex` and `std::sync::Condvar` (use `parking_lot`'s, which do not poison) and `parking_lot::RwLock` (use
`std::sync::RwLock`: `parking_lot`'s fair hand-off made writers and readers wait several times longer under contention).

**`deny.toml`**: licenses allowed Apache-2.0, BSD-2-Clause, BSD-3-Clause, BSL-1.0, CDLA-Permissive-2.0, ISC, MIT, Unicode-3.0,
Unlicense and Zlib, at confidence 0.8, private crates ignored; advisories fail on an unsound crate at any depth and on an
unmaintained one only among the workspace's direct dependencies, and warn on a yanked one; sources allow crates.io only (an
unknown registry or git source is denied); bans warn on duplicate versions.

## Code generation

Generated code is checked in and never hand-edited. A plain `cargo build` needs no Node, Java or `protoc` and **never writes
source**: each generated crate's `build.rs` checks a SHA-256 manifest over the canonical schemas, the generator configuration,
the generator scripts and the generated files, and fails with "run code generation" on drift.

| Input | Generator | Output |
|---|---|---|
| OpenAPI 3 documents (the public API, the node-control API, the E2B subset) | `@openapitools/openapi-generator-cli` 2.35.0 with generator 7.24.0, run through `npm exec --offline` (Node 20.19 or later, Java 11 or later; never a global generator or a machine path): `--generator-name rust`, models only (`models`, `modelDocs=false`, `modelTests=false`, `apis=false`, `supportingFiles=false`), `avoidBoxedModels=true`, `bestFitInt=true`, `preferUnsignedInt=true`. A post-pass adds `#[serde(deny_unknown_fields)]` where the schema says `additionalProperties: false`, adds `#![forbid(unsafe_code)]`, writes a `Debug` that prints `(secret)` for each member marked `x-agentrun-secret: true`, and runs `rustfmt --edition 2024` | `agentrun-api` (public), `agentrun-internal-api` (node control), `agentrun-cp-e2b`'s wire module |
| Protobuf schemas | `agentrun-codegen`, a Rust binary driving `prost-build` and `tonic-prost-build` with the vendored `protoc` | The wire crates of [architecture/crates.md](../architecture/crates.md) |
| The same schemas, for clients | `@bufbuild/protoc-gen-es` 2.13.0 (TypeScript); the OpenAPI generator (Python and TypeScript models) | Generated client models; the Rust SDK is generated models plus a thin hand-written layer ([contracts/api/README.md](../contracts/api/README.md)) |

The node-control schema in [contracts/schemas/internal-api.schema.json](../contracts/schemas/internal-api.schema.json) carries
its routes and its JSON Schema definitions; the repository's first step (milestone M0) writes it, and the public API of
[contracts/api/](../contracts/api/README.md), as OpenAPI 3.1 documents under `specs/`, from which the generators run.
`npm run codegen` writes; `npm run check:codegen` regenerates into a temporary directory and compares byte for byte. For the
OpenAPI documents it reads the manifest first. A manifest that does not hold means stale code, and the check fails without the
generator. One that holds, with every input and output as the base commit has them (the main branch's, or the parent of its last
commit), passes without it: that commit's own check answered for them. The generator runs only for a document that changed
since, where it finds a hand edit whose manifest was rewritten too.

**Before the Rust generator**, each 3.1 document is projected to 3.0: `contentEncoding`, `$schema` and `$id` are dropped;
`type: [T, "null"]` becomes `type: T, nullable: true` (any other union is refused); `const: v` becomes `enum: [v]`;
`oneOf: [X, {type: null}]` becomes `allOf: [X]` (X a reference) or X inlined, with `nullable: true`; every `integer` without a
format gets `int64`, so the Rust widths do not depend on the generator's guess.

**Checks that fail generation:** `info.version` is `1.0.0`; the route version (`v1`) matches `^v\d+$`, every versioned path uses
it and at least one route does; every local reference resolves and none is external; each operation's path parameters equal the
`{}` names of its path exactly and each is required; no model is unreachable from a path; YAML is read with unique keys, no merge
keys and no aliases; a member whose name sounds like a secret (a token, a key, a password, a ticket, an environment) states
`x-agentrun-secret: true` or `false`; each operation names who may call it in `x-agentrun-callers` (or takes the document's list, with the document's `security`), of
the roles that its credential schemes list in `x-agentrun-roles`. The API server's and the control store's route tests walk that list: each route admits
the callers it names and refuses each other one. The internal error code enumeration names a non-empty internal-only subset, and generation fails where one of
those codes appears as a value or a key anywhere in the public document: the mechanical half of "an internal code never reaches
the public contract".

**The generator jar** is pinned by version (7.24.0, no Docker) and by SHA-256 for each version (a version with no pin is
refused). It is placed before the npm wrapper runs: the checkout's copy, else the host cache (`AGENTRUN_CODEGEN_CACHE`, else
`$XDG_CACHE_HOME/agentrun/openapi-generator`), else downloaded and cached, from the central repository or its mirror, each asked
again after a wait; a copy whose digest differs is deleted, and each copy lands by one rename (each new worktree had downloaded the
jar again, and the central repository answered `429`). `check` keeps a digest
over the generator scripts, the lock files, the bundle and each output tree in `target/codegen-check/<name>.sha256`, and does not
run the generator again where nothing changed. The manifest `generated-files.sha256` holds
lines `<sha256>  <label>`, sorted by label, labels relative to the crate's checked-in directory.

**Protobuf**: the agent wire, node facts, placement and peer schemas. TypeScript through `protoc-gen-es`, Python through the
vendored `protoc` (`--python_out`, `--pyi_out`). Facts and placement are built with ordered maps (`btree_map(".")`), so an encoding
never varies with map order (a workload digest is over it); the facts package is compiled once and referenced by an extern path;
the seven stream byte fields are generated as `bytes::Bytes`, so a frame's payload is never copied. `npm run check:spec-routes`
compares the documents' routes with the servers' (a short list of paths a server does not serve yet is checked in), and
`npm run check:generated-typescript` compiles the generated TypeScript (TypeScript 5.9.3).

## The VMM binaries

Each VMM is built from its subtree under `upstream/` at the pin of [vmm/host-qualification.md](../vmm/host-qualification.md#pinned-upstream-releases),
with its patch series, for `<arch>-unknown-linux-musl`. Both link the first-party engine (`agentrun-cow`), its block bindings
and the error stack by path. The subtree keeps its own lock file, so the build **stages** that closure: it copies each crate's
`src` beside a manifest the build writes for it, never the workspace's manifest.

| VMM | Build |
|---|---|
| Firecracker | `tools/devtool -y build --release` in upstream's build container; the result must report version 1.17.0 or later and name the direct-I/O flag in its `--help` |
| Cloud Hypervisor | In the container image upstream's `scripts/dev_cli.sh` names, with the workspace's pinned toolchain mounted read-only (the host toolchain must include the musl standard library): `cargo build --locked --release -p cloud-hypervisor --features default,local-cow --target <arch>-unknown-linux-musl` with `CARGO_PROFILE_RELEASE_OPT_LEVEL=3` (upstream's default is `s`), upstream's fat LTO kept |

The **source digest** of a build covers the subtree, the staged closure's sources and generated manifests, the toolchain pin,
the features and the opt-level; a change of a crate outside the closure leaves it as it was. A binary is installed at a
content-addressed path, `<vmm>-v<version>-<arch>-source-sha256-<digest>-binary-sha256-<digest>`, beside a build record naming
the compiler and the container. The test strategy's "VMM source digest" is this digest.

## Guest images

| Image | Recipe |
|---|---|
| Guest kernel | [guest/boot-contract.md](../guest/boot-contract.md#kernel): source clone, Firecracker's CI base configuration, the fragment, `make olddefconfig`, the attestation |
| Tools drive | [guest/boot-contract.md](../guest/boot-contract.md#tools-drive): the static musl agent in the `guest-agent` profile, a static busybox pinned by SHA-256, static bubblewrap, the EROFS recipe and the manifest |
| Windows and macOS agent disks | FAT32 disks with fixed GUIDs ([guest/windows.md](../guest/windows.md), [guest/macos.md](../guest/macos.md)) |
| Template roots | From OCI images by `agentrun-oci-template` ([artifacts/template-images.md](../artifacts/template-images.md)), from milestone M5 |

Until M5 builds template roots, the acceptance harness takes any plain filesystem image (`--base-rootfs <file>`) as the
template's root, so M1 to M4 boot guests without the image builder. The base root build (`scripts/guest/build-base-rootfs.sh`)
makes that image from a pinned Alpine minirootfs; the drills that run a program in their guests (a web server as a template's
application, the egress and trim probes) need `python3` in it, which the build adds with `--packages python3`: the release's
own package manager installs the packages in a container made of the pinned tree, and the build records each installed
version beside the images, since such an image is the pinned tree plus what the release's repository held that day.

## Control-plane images

The control-plane binaries (store, store maintenance, API server, admin worker, collector, operator) build in one image and
the public ingress in another: a build stage `rust:1.97.1-bookworm` runs `cargo build --locked --release` for those packages;
the runtime stage is `debian:bookworm-slim` (glibc) with `ca-certificates`, a system user and group 65532, and a state
directory owned by it, mode 0700. Kubernetes manifests are kustomizations over these images
([operations/units-and-manifests.md](../operations/units-and-manifests.md)). Node binaries are not containerized: they install
as files with their systemd units.

## Gates in order

One entry script runs these gates in order; a failed gate stops the run. A gate that cannot run in an environment fails the
run, except the four the skip list may name (`cargo-deny`, `e2b-conformance`, `doc-commands`, `store-postgres`); the run prints a
`SKIP` line for each and its last line lists every gate that did not run, so a green run never hides one. A name that is not a
skippable gate is refused. **A suite that runs no test fails.**

1. **Contracts**: `npm ci --ignore-scripts`, the code generation check, every contract route served, the generated TypeScript
and Python compile.

2. **Format**: `cargo fmt --all --check` (never over `upstream/`).

3. **Crate names**: a package's name matches its `crates/<domain>/<component>` path.

4. **Dependency policy**: no `thiserror`; every binary but the exempt ones links the allocator and no library does; the
boundary rules of [architecture/crates.md](../architecture/crates.md#boundary-checks).

5. **Unused dependencies**: each normal dependency is named by production code; a test-only one is a dev-dependency.

6. **`anyhow` boundary**: no library module tree names `anyhow` (the simulator is exempt).

7. **Code rules**: every crate root declares `#![deny(unsafe_code)]` or `forbid`; no inline `mod tests { }`; a snafu error has
`#[stack_trace_debug]` and no derived `Debug`.

8. **Metrics text**: no source outside `agentrun-metrics` writes a `# HELP` or `# TYPE` line.

9. **Launch invariants** and **identifier time hints**: no first-party code outside an allow list reads the time a
UUIDv7-layout identifier carries ([glossary.md](../glossary.md)).

10. **Fixtures**: every contract fixture is named by a crate, a script, a schema or an SDK.

11. **Doc references**: no citation of a design document in code, scripts, schemas, fixtures, images or deployment files.
    The other way, a page may name the test that pins a rule, in brackets after the word `test`, and a name no crate has fails the gate.

12. **Upstream series**: each subtree is its last import plus its patch series, and no patch re-wraps an upstream line; the
guest kernel patches name the pinned tag and commit.

13. **Upstream tests**: Cloud Hypervisor's unit tests of the carried patches; Firecracker's in a staged copy, in a network
namespace with IPv6 off, one test at a time (they need Linux, root, `/dev/kvm` and `/dev/net/tun`).

14. **Shell**: `bash -n` over every script; a script that sorts or joins exports `LC_ALL=C`.

15. **Clippy**: `cargo clippy --workspace --all-targets --all-features -- -D warnings`.

16. **musl cross-check**: `cargo check` and `cargo clippy` of the guest agent in its shipped feature sets, and of the pure
runtime crates, for both musl targets. A host with no musl C compiler for a target whose closure compiles C runs the gate on the Linux host
`AGENTRUN_LINUX_SHELL` names, in that host's own target directory (`AGENTRUN_LINUX_TARGET_DIR` there, else a cache
directory).

17. **Tests**: `cargo test --workspace`; the control store's on SQLite. The acceptance scenario of the pinned E2B SDK runs the
interpreter gate 19 runs: the gate builds the SDK's environment once, as gate 19 does, and names it to the tests
(`AGENTRUN_E2B_SDK_PYTHON`); the scenario finds no SDK of its own.

18. **Store on PostgreSQL**: the control store's tests again on PostgreSQL, each test in a schema of its own. Run as root,
which `initdb` and the server refuse, the gate builds the tests as root and runs the cluster and each test executable as an
unprivileged account (`AGENTRUN_TEST_POSTGRES_ACCOUNT`, default `postgres`).

19. **E2B conformance**: the official E2B SDK against the facade on the simulated backend
([contracts/e2b-facade.md](../contracts/e2b-facade.md)). The suite is the one that the cell drill runs. Its target names what it can do, a case names what it needs, and the gate holds the exact
number of cases that ran and that were skipped.

20. **Formats differential**: the reader-independent half of the OverlayBD conformance corpus.

21. **Persistence boundaries**: SQL only in the stores' backend modules; no control-plane crate depends on the node; Kubernetes
crates only in the operator; generated types at every JSON input.

22. **Deployment configurations**: each configuration template parses with its binary's `--check`.

23. **Documented commands**: each command in the operator documentation names a real binary or script and only its options.

24. **Third-party policy**: `cargo deny check`, in the final run only (it fetches the advisory database).

**On a Mac.** Gates 13 and 16 need Linux: with `AGENTRUN_LINUX_SHELL` set to a command prefix that runs a command on
a Linux host where the repository is at the same path (for the development VM, `limactl shell agentrun --`), both run
there. That host needs the musl targets of the pinned toolchain, a musl C compiler for each architecture
(`<arch>-linux-musl-gcc`, or `<arch>-linux-gnu-gcc` to build one from the pinned musl release), and root, `/dev/kvm` and
`/dev/net/tun` for Firecracker's tests. Without it both fail; neither is skippable.

Privileged Linux suites (KVM, namespaces, ublk) run on a qualified host as the acceptance gates of
[implementation/test-strategy.md](test-strategy.md) say, not in this script.
