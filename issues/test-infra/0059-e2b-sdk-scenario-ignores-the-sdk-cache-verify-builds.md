---
id: 59
title: "r2.e2b.sdk looks for the pinned SDK only under ~/.cache: it misses the venv verify.py builds under AGENTRUN_E2B_SDK_CACHE or XDG_CACHE_HOME"
type: test-infra
labels: [type/test-infra, area/harness, priority/p3]
status: closed
opened: 2026-12-08
closed: 2027-01-01
milestone: none
resolution: "fixed in 1f72c517"
---

## Summary

`scripts/verify.py` builds the pinned E2B SDK's virtual environment under
`AGENTRUN_E2B_SDK_CACHE`, else `XDG_CACHE_HOME/agentrun/e2b-sdk`, else
`~/.cache/agentrun/e2b-sdk`. The acceptance scenario `r2.e2b.sdk`, run by the `tests` gate on the
simulated backend, looks only in `$HOME/.cache/agentrun/e2b-sdk` when `AGENTRUN_E2B_SDK_PYTHON` is
unset. With either variable set, the gate builds the SDK where the scenario never looks, and the
`tests` gate fails with `the pinned E2B SDK is not installed`. The fix is in the working tree (not
committed).

## What is not validated

`r2.e2b.sdk` (simulated) in `scripts/verify.py`'s `tests` gate on a host whose cache is moved.

## Current environment and why it falls short

On the x86_64 host the cache is `AGENTRUN_E2B_SDK_CACHE` on a data disk. The gate's `tests` run
failed 1 of 86 scenarios for this reason alone.

Also, by design (the runner ignores no scenario), on a fresh host the `tests` gate fails until the
SDK's venv exists. The gate order runs `tests` before `e2b-conformance`, which builds it, and the
documented command `--skip ... e2b-conformance` never builds it. A host's first run should build
the venv once (`e2b-conformance`, or `verify.e2b_sdk_python()`).

## Required environment

None beyond the SDK's venv.

## Evidence

```text
---- r2.e2b.sdk ----
the pinned E2B SDK is not installed: set AGENTRUN_E2B_SDK_PYTHON (the verification script's e2b-conformance gate builds it)
test result: FAILED. 85 passed; 1 failed; 37 ignored
```

## Proposed next steps

1. Working tree: `e2b_sdk` in `crates/tools/bench/tests/acceptance/r2.rs` resolves the cache as
   `verify.py` does.
2. Consider saying, in the `tests` gate's failure or the build page, that a fresh host builds the
   SDK first.

## Acceptance criteria

- [x] With `AGENTRUN_E2B_SDK_CACHE` set, the `tests` gate finds the SDK `verify.py` built.

## Review against sandbox-lab (2026-12-08)

Sandbox-lab names one interpreter (`SANDBOX_E2B_PYTHON`, `scripts/ci.sh:260-268`) and fails before the first
gate when a prerequisite is missing (`scripts/ci-lib.sh:62-75`). Verdict: AgentRun is better at building the
SDK; sandbox-lab is better at having one source of truth. Recommendation: in `scripts/verify.py` `gate_tests`,
call `e2b_sdk_python()` and pass `AGENTRUN_E2B_SDK_PYTHON` to `cargo test`, as the conformance gate does; this
removes the scenario's copy of the cache path and its pinned version string.

## Fix (2026-12-08)

What changed: the `tests` gate of `scripts/verify.py` builds the pinned SDK's environment once
(`e2b_sdk_python()`, which honours `AGENTRUN_E2B_SDK_CACHE` and `XDG_CACHE_HOME`). It then runs
`cargo test` with `AGENTRUN_E2B_SDK_PYTHON` naming it, as the `e2b-conformance` gate does.
`r2.e2b.sdk` reads only `AGENTRUN_E2B_SDK_PYTHON`: its copy of the cache path and version is gone.
`docs/implementation/build.md` gate 17 says the tests gate names the environment it builds. A
fresh host's first `tests` gate builds the SDK, even with `e2b-conformance` skipped.

Tests: with `AGENTRUN_E2B_SDK_CACHE` set to a scratch directory, `e2b_sdk_python()` built the
environment there. `gate_tests` (its `cargo test` captured) passed that interpreter as
`AGENTRUN_E2B_SDK_PYTHON`. `r2.e2b.sdk` passed with it on the simulated backend.

## References

- `scripts/verify.py` (`e2b_sdk_python`), `crates/tools/bench/tests/acceptance/r2.rs` (`e2b_sdk`)
- Issue 0019
