# Working in the AgentRun repository

The design in `docs/` is the one input of this implementation and is authoritative. Read
`docs/README.md` (reading paths), `docs/architecture/crates.md` (every crate: what it owns, must not
own, depends on, its core types and milestone), `docs/architecture/workspace.md` and
`docs/implementation/build.md` (code rules), and the defining pages of what you build. Where the
design is ambiguous, take the reading that best serves performance, availability and density, and
say so in your report. A wire field changes in `specs/` first.

## Code rules (`scripts/verify.py` enforces most of them)

1. **Errors.** Each crate's error is a snafu enum with `#[agentrun_error::stack_trace_debug]`
   placed above `#[derive(Snafu)]`; never `#[derive(Debug)]` on it. Every variant has
   `#[snafu(implicit)] location: snafu::Location`; an internal cause field is `source`, an external
   one is `error` with `#[snafu(source)]`. Implement `agentrun_error::ErrorExt` (`status_code`,
   `as_any`); a wrapper delegates to its source. Crate boundaries may use `agentrun_error::BoxError`.
   No `thiserror`; `anyhow` only in a binary's `main`. Example: `crates/common/error/src/lib.test.rs`.
2. **Crate roots** declare `#![forbid(unsafe_code)]`, or `#![deny(unsafe_code)]` with a visible
   `#[allow(unsafe_code)]` on the smallest item and a `// SAFETY:` comment on every unsafe block.
   Prefer a safe wrapper (`rustix`, `nix`, a `-sys` crate of the workspace).
3. **Tests.** Unit tests live in a sibling file: `foo.rs` ends with
   `#[cfg(test)] #[path = "foo.test.rs"] mod tests;`. No inline `mod tests { }`. Integration tests in
   `tests/` start with `#![allow(clippy::unwrap_used, clippy::expect_used)]`. Vector tests read only
   `fixtures/vectors/` (from a crate: `env!("CARGO_MANIFEST_DIR")` + `../../../fixtures/vectors`).
   A test that needs Linux is marked on the smallest item (`#[cfg(target_os = "linux")]`) and says why.
4. **Code never cites a design document**: no `docs/` path, page name, anchor or design record ID
   (`DR-…`, `M-…`, `KP-…`) in code, comments, strings, tests, scripts, schemas or fixtures.
5. **Dependencies** come from the root `[workspace.dependencies]` (`workspace = true`); a new one is
   added there with a one-line justification. Every declared dependency is named by production code;
   a test-only one is a dev-dependency. Respect the layering rules of `docs/architecture/crates.md`
   (for example: a `common` crate depends only on `common` crates; only binaries link
   `agentrun-allocator`, with `use agentrun_allocator as _;` in the entry file).
6. **Lints** (`-D warnings`): no `unwrap`/`expect` outside tests (return typed errors), no
   `std::sync::Mutex` (use `parking_lot`), `std::sync::RwLock` for read-write locks, no disk sync
   outside publication, backup or a consistency cut. Maps on per-request hot paths use `ahash`.
7. **Platforms.** Everything builds, lints and unit-tests on Linux and macOS. Linux-only code (KVM,
   io_uring, ublk, userfaultfd, netlink, nf_tables, cgroups, vsock) is gated on the smallest item
   with `#[cfg(target_os = "linux")]`, with a portable fallback or a typed `unsupported` refusal so the
   crate still builds and its logic tests still run on macOS. Pure Linux crates must pass
   `cargo check --target x86_64-unknown-linux-musl`.
8. **Identities** are defined and derived only in `agentrun-identity`; validated shared vocabulary
   lives in `agentrun-domain`; generated wire models live in the wire crates. Never redefine one.

## Working beside other agents

- The workspace's members are `crates/*/*`: a new crate directory without its `Cargo.toml` makes the
  whole workspace unloadable for everyone. Create a new crate in one step: write `Cargo.toml` and
  `src/lib.rs` (or `main.rs`) first, then grow it.
- Keep scratch files under your own subdirectory of the scratchpad (named after your target-dir
  name); never write into another agent's.

## Commands

```sh
cargo test -p <crate>
cargo clippy -p <crate> --all-targets -- -D warnings
cargo fmt -p <crate>
python3 scripts/verify.py --skip cargo-deny,e2b-conformance,doc-commands,store-postgres
npm run codegen && npm run check:codegen      # after a change under specs/
```
