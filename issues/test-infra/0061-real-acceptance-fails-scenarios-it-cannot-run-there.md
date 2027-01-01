---
id: 61
title: "Real-backend acceptance fails eleven scenarios it cannot run there instead of naming them simulated-only"
type: test-infra
labels: [type/test-infra, area/harness, priority/p2, needs/real-kernel]
status: closed
opened: 2026-12-08
closed: 2027-01-01
milestone: none
resolution: "fixed in 1a062a2d"
---

## Summary

A full Firecracker run of the acceptance scenarios on the x86_64 KVM host failed 14 of 79. Eleven of
those failures are not product behavior. The scenario needed something only the simulated backend
gives, or the harness spent the step's budget building a tool. The run reported each as a failure
or a timeout, so they hid the three real failures (issue 0062). Fixed in the working tree by the
agent that ran the x86_64 regression. A real-backend run now reports these scenarios as
`simulated backend only` and names why.

## What is not validated

On a real backend these R1/R2/R3 vectors still have no run. The design's breakpoint harness
"holds it for a stall" as well as killing (`docs/implementation/fault-injection.md`, "The
breakpoint harness", step 2), but only the kill is built:

- `v01.idempotency-and-restart` (the hold at `adopt`), `v10c.seal-preparation-fails` (the hold
  at the snapshot's and the pause's capture return).
- `v10b.after-restore-hook-fails`: its hook fails through the simulated guest's workload.
- `v12.metadata-mismatch`, `v16.replica-commit-after-release`, `v23.lost-archive-commit` and
  `v24.resume-during-archive-commit`: they read the node's engine in process.
- `named.live-policy-update-refused`: it needs a node with no native network, and every real
  node runs one. Its Linux twin, `named.live-policy-update`, covers the real backend.

## Current environment and why it falls short

1. **A hold over a real backend kills.** `Host::break_at` maps a driver call to a kill point. Over
   a real backend `KillPoint::arm` runs `gdb -batch` with `continue` then `kill`, so the
   process dies at the breakpoint and `Breakpoint::release` does nothing. `v10c` then reads its
   sandbox from a dead control process (`cannot exchange a request`). `adopt` has no kill point
   at all, so `v01` waited 30 s (`the restart never adopted the VM`).
2. **A swallowed refusal becomes a timeout.** `node_state`, `replica_stage` and the polls in
   `v12` call `Node::control().ok()`. Over a real backend that call refuses ("reaches into the
   control process's engine in process"), the poll reads `none` and the scenario fails at its
   deadline (40 s to 120 s).
3. **The guest double is the simulated guest's.** `Controls::failing_hooks` acts only on the host
   workload behind simulated VMs, so the real guest never fails its hook.
4. **The CLI is built inside the step's budget.** `r1.cli.lifecycle`, `r1.cli.pause-resume` and
   `r2.cli.lifecycle` build `agentrun` with cargo when `AGENTRUN_CLI` names none and none lies
   beside the test binary. A test binary copied into a kit has neither, so the build (and a
   rustup channel sync) ran inside the 180 s step and the scenario reported a hung step.

## Required environment

None for the reporting. To run the vectors on a real backend: a hold at a kill point (gdb
non-stop mode with the stop released over its stdin), a kill point at adoption, and a guest-side
hook double. That is the follow-up this issue leaves open.

## Evidence

```text
run4 (Firecracker, x86_64): 65 passed, 14 failed, 44 ignored
v01   the kill point at adopt is not armed: no kill point at adopt / the restart never adopted the VM
v10c  get after the snapshot: cannot exchange a request with http://127.0.0.1:27358
v12   (a) the pause seals: not within 40000 ms
v23   the archive never reaches its commit (the node holds it `none`)
r1.cli.lifecycle  no answer within 180 s (a hung step)   [log: info: syncing channel updates for 1.97.1]
after the fixes, each alone: the three CLI scenarios ok with AGENTRUN_CLI set; the eight others
  "ignored, simulated backend only: <reason>"; all eight still pass on the simulated backend
```

## Proposed next steps

Working tree (not committed):

1. `crates/tools/bench/tests/acceptance/node.rs`: `Host::hold_at`, a breakpoint that is held and
   released, refuses a real backend as simulated-only. `v01` and `v10c` use it.
2. `crates/tools/bench/tests/acceptance/rest.rs`: `v10b`, `v12`, `v16`, `v23`, `v24` and
   `live_policy_update_refused` call `needs_sim` first, with their reason.
3. Kit: name a prebuilt CLI in `AGENTRUN_CLI` (the harness already reads it). Open: whether
   `cli::binary` should refuse rather than build when it runs outside a cargo target directory.

Later: build the hold means of the breakpoint harness and a guest hook double, then let these
vectors run on a real backend.

## Acceptance criteria

- [x] A real-backend run reports no scenario as failed or timed out for a simulated-only need.
      (run 5)
- [x] Each simulated-only scenario names its reason on the scoreboard.
      (run 5)

## Review against sandbox-lab (2026-12-08)

Sandbox-lab decides skips before a drill runs and counts them (`scripts/regression.sh:366-376`); AgentRun's
per-scenario simulated-only status with a reason is equivalent and finer. Its gdb harness is also kill-only
(`scripts/windows-launch-faults.py`), anchored to source text (weaker than AgentRun's `kp_` symbols), but it
has an **adoption** kill point: the node starts stopped (`bash -c 'kill -STOP "$$"; exec "$@"'`), gdb attaches
with pending breakpoints, then `SIGCONT`. It holds whole processes with `SIGSTOP`/`SIGCONT`, never with gdb
non-stop. It builds every release binary once before any drill (`regression.sh:269-292`).

Verdict: sandbox-lab is better on the adoption kill point, process holds and builds outside the clock;
AgentRun on kill-point symbols and reporting.

Recommendation: add an adoption row to `docs/implementation/fault-injection.md`, then a `kp_` symbol, and
start the restarted control process stopped through the shell wrapper; hold v01's VMM with
`SIGSTOP`/`SIGCONT` around the restart (check adoption's socket read bound first); keep v10c simulated-only
unless a fault device (dm-error) is added; build the CLI once in `runner::main` and refuse with
"set AGENTRUN_CLI" where no manifest directory exists.

## Fix (2026-12-08)

What changed:

- Kill point AD1 at a restart's adoption of a discovered VMM. Its row was added to
  `docs/implementation/fault-injection.md` first. That page's breakpoint harness step 2 now says
  how a point reached while the process starts is armed, and that a stall is a signal, never a
  debugger's. `kp_ad1(&SandboxId)` is in `crates/runtime/node/src/kp.rs`, called at the head of
  `recovery::adopt`. Unit test `recovery/mod.test.rs`: a restart killed at AD1 leaves the VMM, and
  the next restart adopts it with the same execution and backend IDs.
- Harness (`real.rs`, `node.rs`): `break_at("adopt", Entry)` over a real backend arms AD1 in the
  next control process. That process is started as `bash -c 'kill -STOP "$$"; exec "$@"'`. gdb
  attaches to the stopped shell with the breakpoint pending (`SIGSTOP` not passed), then sends
  `signal SIGCONT`. `Node::start_killed_at` runs a start that dies there. New scenario
  `r1.restart.ad1-killed-at-adoption` (in `r1.rs`, outside this issue's files).
- Holds are signals: `hold_at("adopt", Entry)` over a real backend `SIGSTOP`s the node's VMMs. It
  is held once the restarted listener accepts, and its release `SIGCONT`s them. The adoption's
  read of a VMM is bounded by one control request (2 s on Firecracker, 10 s on Cloud Hypervisor).
  `v01` stops the VMMs after the crash, and the probe's answer releases them at once. `v01` is no
  longer simulated-only. Any other hold is still refused as simulated-only.
- `v10c` stays simulated-only with its reason: it refuses the node database's writes while a
  capture is held, and a real node's database has no fault device under it. `v10b`, `v12`, `v16`,
  `v23`, `v24` and `named.live-policy-update-refused` keep their reasons (each reads the engine or
  the simulated guest in process).
- `cli.rs`: the CLI is built once before the first scenario (`cli::prepare` from `runner::main`)
  in the test binary's own profile. A test binary with no source tree beside it refuses with
  `set AGENTRUN_CLI to a built agentrun`.

Readings taken: the hold of v01 is the VMMs' stop, not the control process's, because the
adoption reads the VMM within its bound. A gdb non-stop hold was not built: a stall is a signal.

Tests: `cargo test -p agentrun-node` (the AD1 test); the whole simulated acceptance run with three
workers (86 passed, including `r1.restart.ad1-killed-at-adoption`, `v01.*`, `v10c` and the three CLI
scenarios with the CLI built before the first). Not run: AD1, v01 and the CLI build on a real backend.

## References

- `crates/tools/bench/tests/acceptance/node.rs` (`Host::break_at`, `Host::hold_at`, `Breakpoint`)
- `crates/tools/bench/tests/acceptance/real.rs` (`KillPoint`, `kill_point_of`, `needs_sim`)
- `crates/tools/bench/tests/acceptance/rest.rs` (`v01`, `v10b`, `v10c`, `v12`, `v16`, `v23`, `v24`)
- `crates/tools/bench/tests/acceptance/cli.rs` (`binary`)
- Issues 0057, 0062

## Verification (2026-12-08, run 5)

Run 5 on the x86_64 KVM host (2026-12-08, the working tree of issues 0053 to 0074, the kit rebuilt with Cloud Hypervisor patch 0035): full acceptance with one worker, Cloud Hypervisor 73 passed, 0 failed, 51 ignored in 15 min 41 s (run 4: 54 passed, 18 failed); Firecracker 73 passed, 0 failed, 51 ignored in 18 min 56 s. Each ignored scenario names its reason (simulated backend only, or not built yet). Scoreboards `results/{ch,fc}-run5.json` under the host's run directory.

`r1.restart.ad1-killed-at-adoption` and `v01.idempotency-and-restart` pass on both backends.
