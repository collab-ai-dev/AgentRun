---
id: 21
title: "verify.py gates musl and upstream-tests cannot run on a bare Mac"
type: test-infra
labels: [type/test-infra, area/harness, platform/macos, priority/p3]
status: closed
opened: 2026-12-04
milestone: M0
closed: 2026-12-05
resolution: fixed in the commit that closes this issue (the musl gate runs itself through AGENTRUN_LINUX_SHELL; the Mac setup is on the build page)
---

## Summary

Two gates of `scripts/verify.py` fail on a Mac without extra setup, so a full local run there is
never green:

- `musl`: `cargo check` and `cargo clippy` of the pure runtime crates and guest agents for the musl
  targets. Crates whose closure compiles C need a musl C compiler: `CC_<target>`, or
  `<arch>-linux-musl-gcc` on `PATH`. Building musl with `<arch>-linux-gnu-gcc` is done on Linux
  only (`musl_compiler` refuses it elsewhere), so a bare Mac fails the gate.
- `upstream-tests`: runs the upstream trees' tests (`scripts/upstream.py test`). Off a Linux host
  with `/dev/kvm` it needs `AGENTRUN_LINUX_SHELL`, a command prefix that runs a command on such a
  host with the repository at the same path (for example `limactl shell agentrun --`).

Neither gate is in `SKIPPABLE`, so `--skip` cannot drop them.

## What is not validated

On a Mac without that setup: the musl cross-check (which CLAUDE.md requires of pure Linux crates)
and the upstream series' tests.

## Current environment and why it falls short

macOS 26.5.2 on Apple M3. No `<arch>-linux-musl-gcc` by default; no `/dev/kvm`. The Lima VM `agentrun` mounts the repository at the same path and can serve as the Linux
shell.

## Required environment

- `musl`: a musl cross toolchain for each musl target (`x86_64-linux-musl-gcc`,
  `aarch64-linux-musl-gcc` on `PATH`, or named by `CC_<target>`), or run the gate inside the Lima VM.
- `upstream-tests`: `AGENTRUN_LINUX_SHELL="limactl shell agentrun --"`, with root in the VM for
  Firecracker's tests.

## Evidence

`scripts/verify.py`: `gate_musl` (`musl_compiler` names the missing compiler), `gate_upstream_tests`;
`scripts/upstream.py` module doc for `AGENTRUN_LINUX_SHELL`. The workflow in `CLAUDE.md` runs
`verify.py --skip cargo-deny,e2b-conformance,doc-commands,store-postgres`, which still includes both.

## Proposed next steps

1. Document the Mac setup for both gates beside the commands in `CLAUDE.md` / the build page.
2. Optionally have both gates run themselves through `AGENTRUN_LINUX_SHELL` when it is set and the
   host lacks the tools, as `upstream.py test` already does.

## Acceptance criteria

- [x] A documented Mac setup makes `scripts/verify.py --skip cargo-deny,e2b-conformance,doc-commands,store-postgres`
      pass, including `musl` and `upstream-tests`.

## References

- `scripts/verify.py` (`gate_musl`, `musl_compiler`, `gate_upstream_tests`, `SKIPPABLE`), `scripts/upstream.py`
- `docs/implementation/build.md`, `CLAUDE.md` ("Commands")

## Resolution

- `scripts/verify.py`: `gate_musl` looks for each target's musl C compiler first; where one is
  missing on a host that is not Linux and `AGENTRUN_LINUX_SHELL` is set, the gate runs itself on
  that shell (`in_linux_shell`: `cd` to the same path, `verify.py --only musl`, with
  `AGENTRUN_LINUX_SHELL` unset there and `CARGO_TARGET_DIR` from that host's
  `AGENTRUN_LINUX_TARGET_DIR`, else `~/.cache/agentrun/verify-target`, so the two hosts' builds
  never mix). `upstream-tests` already ran `upstream.py test` through the shell.
- `docs/implementation/build.md`: "On a Mac" says what the Linux host needs (the musl targets, a
  musl C compiler per architecture or a GNU one to build it from the pinned release, root,
  `/dev/kvm` and `/dev/net/tun`) and that neither gate is skippable.

Run on the Mac (Apple M3, macOS 26.5.2) at `1dac6cb` with
`AGENTRUN_LINUX_SHELL="limactl shell agentrun --"`:
`python3 scripts/verify.py --skip cargo-deny,e2b-conformance,doc-commands,store-postgres` exits 0.
Every gate passes: `musl` ran in the Lima VM (both musl targets, `cargo check` and `clippy`);
`upstream-tests` ran Firecracker's 97 tests of 30 selections and Cloud Hypervisor's 123 of 41
there; `clippy`, `tests` and the rest ran on the Mac.

