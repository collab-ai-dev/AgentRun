# AgentRun

AgentRun runs untrusted code in microVM sandboxes: a single-host node runtime and a cell control
plane in one Rust workspace. The complete design is in [`docs/`](docs/README.md); start with its
reading paths. [`docs/AGENTS.md`](docs/AGENTS.md) is the documentation standard.

## Status

Every crate of the design's workspace is built: 85 crates, about 640,000 lines of Rust with their tests,
over milestones M0 to M10 of [`docs/implementation/milestones.md`](docs/implementation/milestones.md).
`python3 scripts/verify.py` passes every gate on macOS (5,731 tests).

What has run is the logic: every format against its golden vectors, every state machine against its
model, every service against fakes, and the control plane in a deterministic simulator. **Nothing that
needs a Linux host with KVM has run yet**: the VMM drivers against real Firecracker and Cloud Hypervisor,
ublk and userfaultfd, nf_tables, the guest agents in real guests, the sentry over the address space
switcher, and the acceptance scenarios of [`docs/implementation/acceptance.md`](docs/implementation/acceptance.md).
Linux-only code is compiled and linted for `x86_64-unknown-linux-musl` where no C dependency blocks it.
The design's open points and the readings taken meanwhile are in
[`docs/decisions/open-questions.md`](docs/decisions/open-questions.md).

## Layout

| Path | Holds |
|---|---|
| `docs/` | The design: the one input of the implementation. Code never cites it |
| `crates/<domain>/<component>` | The workspace's crates, named `agentrun-<component>` (`agentrun-vmm-`, `agentrun-cp-`, `agentrun-dp-` in their domains) |
| `specs/` | Every wire field: the OpenAPI documents, the protobuf schemas, the JSON Schemas. Wire fields change here and nowhere else |
| `fixtures/vectors/` | A byte-identical copy of the design's golden vectors, with `MANIFEST.sha256`. Tests read only this copy |
| `scripts/verify.py` | The verification entry point: every gate, in order |
| `tools/codegen/` | The OpenAPI half of code generation (Node) |

## Build and check

The toolchain is pinned by `rust-toolchain.toml` (Rust 1.97.1, edition 2024). A plain
`cargo build` needs no Node, Java or `protoc` and never writes source: each generated crate's
build script checks a manifest of its generated files.

```sh
cargo build --workspace
cargo test --workspace

# Every gate (format, lint, tests, contracts and code generation, boundaries, naming, documentation
# references). Four gates may be skipped where they cannot run:
python3 scripts/verify.py --skip cargo-deny,e2b-conformance,doc-commands,store-postgres

# Code generation (Node 20.19 or later, Java 11 or later):
npm ci && npm run codegen        # write
npm run check:codegen            # compare byte for byte

# The design's own checks:
python3 docs/tools/check_docs.py
python3 docs/tools/check_vectors.py --m0
python3 docs/tools/check_vectors.py --manifest | diff - fixtures/vectors/MANIFEST.sha256
```

## License

Apache-2.0; see [LICENSE](LICENSE).
