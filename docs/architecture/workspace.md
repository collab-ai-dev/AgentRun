# Workspace

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The AgentRun repository: its layout and crate boundaries, the contracts directory, code generation, the error model, tests, unsafe code, dependencies, locks and hashing, platforms, upstream sources, and the checks that enforce each rule |
| Owner area | architecture |
| Depends on | [contracts/README.md](../contracts/README.md), [implementation/test-strategy.md](../implementation/test-strategy.md) |

## Crates

All first-party code is Rust in one cargo workspace of 86 crates. Crates live at `crates/<domain>/<component>`, the Rust SDK at
`sdks/rust`; crate names are `agentrun-<component>` with domain prefixes `agentrun-vmm-`, `agentrun-cp-`, `agentrun-dp-`. Each
crate, its scope, its dependencies, its core types and its milestone are in [crates.md](crates.md), with the layering rules and the
checks that enforce them.

| Domain | Crates |
|---|---|
| `common` | Identity, the error model, metrics and telemetry, the public and internal API models, the agent, fact and placement wires, the desktop protocol, the domain and ticket types, TLS, singleflight, scheduling types and policy, network policy, artifact formats and the origin client, host capabilities, netlink |
| `vmm` | The VM IR, the driver interface, Firecracker, Cloud Hypervisor, simulated |
| `runtime` | The `agentrund` binary and its processes (control, remote, owner ingress, egress), the node store, launch plans, the COW engine and the local chains, the layer codecs, remote reads, the pager, ublk, publication, the node channels and configuration, mounts, the host network, the agent link, the image builder, the node's interfaces |
| `guest` | The agent state and core, the Linux, macOS and Windows agents, the desktop helpers and their raw bindings |
| `sentry` | The seven crates of the sentry ([sentry/architecture.md](../sentry/architecture.md#crates-and-the-platform-boundary)) |
| `control-plane` | Control store, derived state, placement and the scheduler, API server, E2B facade, admin worker, collector, operator, simulator |
| `data-plane` | Public ingress, desktop gateway |
| `tools` | Code generation, benches and the bench guest, CLI, desktop web client, image tools |

**Boundaries** (each enforced by a script in CI, which fails closed; [crates.md](crates.md#boundary-checks)): no `common` crate
depends on another domain; no control-plane or data-plane crate depends on `vmm`, `runtime`, `guest` or `sentry`; the COW engine's
closure stays the block bindings and the error stack, since both upstream VMMs link it; the node channel crate depends only on
`common` crates and the VM IR; no process crate names another process crate, and the remote process, the network process and an
egress worker cannot reach the node store or the engine; SQL appears only inside the backend modules of the two stores; only the
operator depends on Kubernetes crates; no hand-written type crosses an HTTP handler as input; a guest agent depends on nothing a
justification does not name.

## Contracts

`specs/` holds every wire field: the public and internal OpenAPI documents, the E2B subset, the protobuf schemas (node facts, placement, the agent wire, peer transport), the agent operation
schemas, the executable formats (local COW, memory runs, VM IR, image roots, guest environment, desktop), and their fixtures in `fixtures/`. **Wire fields change in `specs/` and nowhere
else**; the one exception is the node's own channels between its processes, whose schemas live in `agentrun-node-channel`, and the
sentry's control channel, whose schema lives in `agentrun-sentry-control`.

## Code generation

Generated code is never hand-edited: the build verifies a manifest of every generated file, so drift fails `cargo build`. Code generation runs only through a pinned toolchain (`npm ci`, `npm run codegen`, `npm run check:codegen`); no global generator and no machine-specific path in the repository. A versioned channel or record changes by its version rules, with its fixtures rewritten only
under the fixture-write switch.

## Errors

Every crate's error is a snafu enum with a `#[stack_trace_debug]` derive (never `#[derive(Debug)]`), `#[snafu(display(...))]`, an implicit `location`, and `source` for an internal error or
`error` with `#[snafu(source)]` for an external one. Each implements `ErrorExt`: `status_code`, `is_retryable`, `retry_after` map to HTTP semantics, and a wrapper delegates to its source. Crate
boundaries use a boxed error. `thiserror` is banned; `anyhow` only at a binary's `main`. One table maps every internal code to a public code ([contracts/errors.md](../contracts/errors.md#internal-codes)),
and a build check keeps it complete.

## Tests

Unit tests live in a sibling `foo.test.rs` (`foo.rs` ends with `#[cfg(test)] #[path = "foo.test.rs"] mod tests;`); integration tests in a crate's `tests/`. Contract tests check every route's
description against its handler ([implementation/test-strategy.md](../implementation/test-strategy.md)).

## Unsafe code, locks, hashing

| Rule | Detail |
|---|---|
| Unsafe | Only where necessary: first a safe wrapper (`nix`, `rustix`, a `-sys` crate of the workspace); otherwise the smallest module, a safe function around it, a `// SAFETY:` comment on every block; hand-written crates `#![deny(unsafe_code)]` with a visible `#[allow]` where needed; generated crates keep `forbid` |
| Locks | Host-side mutexes and condition variables are `parking_lot`'s (no poisoning: write no recovery; check the guarded state survives a panic between updates); read-write locks are `std`'s, recovered with `into_inner`; a standard mutex only where poisoning must fail closed, with a reason |
| Hashing | A map a hot path looks up per request, read, placement or connection uses `ahash`; other maps the standard hasher |
| Cache lines | Data that cores write at once, or that one core writes while other cores read or write the data beside it on one cache line, may go on cache lines of its own (`CachePadded`): an element of an array or a field of one structure. A new padding needs a measured gain: a profile or a bench that shows the shared line's cost before and less after, named by the change. Data no measurement names is not padded: `CachePadded` aligns its value to 128 bytes and rounds its size to a multiple of 128 on x86_64 and aarch64, on each instance |
| Dependencies | In the root `[workspace.dependencies]` with a justification, passing `cargo deny check bans`; any dependency of a guest agent or its shared crates needs a justification in its change |

## Platforms

The workspace builds, lints with `-D warnings` and unit-tests on Linux and macOS; Linux-only code is marked on the smallest item, with its imports and helpers. KVM, netns, reflink and vsock
runtime checks run on Linux/KVM only.

## Upstream sources

`upstream/` holds squashed `git subtree`s of Firecracker, Cloud Hypervisor, the guest kernel and other upstreams; each changes only as a listed patch with its logic in new files and only hook
lines in upstream files; no formatter runs over it; its dependencies and lock file are its own. The patch specifications are [vmm/firecracker.md](../vmm/firecracker.md),
[vmm/cloud-hypervisor.md](../vmm/cloud-hypervisor.md) and [sentry/switcher.md](../sentry/switcher.md).

## The verification entry point

One script runs every gate (format, lint, tests, contracts and code generation, boundaries, naming, documentation references, deployment configurations); its final form adds `cargo deny check`.
**Code never cites a design document**: no path, anchor or record ID of `docs/` in comments, errors, labels, scripts, configurations or fixtures; a script enforces it. The vector fixtures are a verified copy, not a citation ([vectors/README.md](../vectors/README.md#the-copy-in-the-implementation)).
