---
id: 57
title: "Real-backend acceptance needs a network account per node and one scenario at a time; nothing sets up or says either"
type: test-infra
labels: [type/test-infra, area/harness, priority/p1, needs/real-kernel]
status: closed
opened: 2026-12-08
closed: 2027-01-01
milestone: none
resolution: "fixed in 24036ac0"
---

## Summary

On a host prepared only by `agentrund --setup-host`, every real-backend acceptance scenario
that starts a node other than `node-a` fails at the start of that node. That covers every cell,
every handoff, `r1.startup.shed` and the `named.*` and `v*` scenarios with two nodes. The run's
default of two scenarios at a time makes concurrent scenarios collide even with the accounts in
place. Neither prerequisite was written down or checked.

## What is not validated

On the x86_64 host before the change, 47 of 80 run scenarios failed, 36 of them with `the control
process did not serve ... agentrund: claim the node's marks`. That includes every `r2.*` cell
scenario, `r3.migration.*`, `r3.evacuation`, `r3.host-loss`, `named.rounds-differential*` and
`r1.startup.shed`.

## Current environment and why it falls short

- A node's mark claim is an nf_tables table (`ar_marks_<node>`, its comment
  `v1:<node>:<prefix>:<mask>:<net_uid>`). It outlives the node by design, so a restarted node
  recovers its marks. `Claim::decide` (`crates/runtime/net/src/marks.rs`) refuses a node whose
  `net_uid` another node's claim names. The design states the rule ("two nodes on one host need
  distinct accounts and ranges", `docs/node/network/README.md`). The acceptance harness's host
  setup is what misses it.
- The harness (`crates/tools/bench/tests/acceptance/real.rs`, `net_uid`) gives each node the
  account `agentrun-net-<node>` where the host has one, else the shared `agentrun-net` that
  `--setup-host` makes. With the shared account, the first node's claim refuses every other node
  name, even in later scenarios. Nothing makes the per-node accounts, and the refusal's reason was
  not printed (issue 0055).
- Real-backend scenarios reuse node names, mark ranges and guest subnets (`node-a` is always
  `10.40.0.0/24` and the first mark range). The runner ran two scenarios at a time by default, so
  two scenarios could start the same node name with the same claim.

## Required environment

A real-backend host with, besides `--setup-host`, the accounts `agentrun-net-node-a`,
`agentrun-net-node-b` and `agentrun-net-node-c` (system accounts, no login, as `agentrun-net`),
for example from a sysusers file:

```text
u agentrun-net-node-a - "AgentRun acceptance network process node-a" - -
u agentrun-net-node-b - "AgentRun acceptance network process node-b" - -
u agentrun-net-node-c - "AgentRun acceptance network process node-c" - -
```

A claim table left by a node that ran under another account must be deleted once
(`nft delete table inet ar_marks_<node>`).

## Evidence

```text
nft list tables (inet): ar_marks_node-a  comment "v1:node-a:2147934208:4294963200:970"   (970 = agentrun-net)
r1.startup.shed with the accounts: ok ("114 MiB of data" without reclaim steps, "53 MiB" with them)
```

## Proposed next steps

1. Working tree: the runner runs one scenario at a time on a real backend unless
   `--test-threads` says otherwise (`crates/tools/bench/tests/acceptance/runner.rs`). The harness's
   module documentation names the accounts (`real.rs`).
2. Decide whether `agentrund --setup-host` (or a harness preflight) makes or checks the accounts.
   A preflight that refuses a run whose scenarios name a node without its own account would turn
   36 opaque failures into one clear message.

## Acceptance criteria

- [x] A real-backend run on a host set up as documented starts every node it names.
      (2026-12-08, run 5 on both backends, slot 0)
- [x] A host missing an account fails the run once, saying which account to make.
      (2026-12-08, x86_64: two workers, so slot 1, with a `systemd-sysusers` on `PATH` that refuses;
      the run prints once `the run takes no slot of this host: the run's nodes need the network
      accounts agentrun-net-node-a-s1, agentrun-net-node-b-s1, agentrun-net-node-c-s1 (system
      accounts with no login): systemd-sysusers answered exit status: 1: ...`, runs no scenario,
      and makes no account)

## Review against sandbox-lab (2026-12-08)

Sandbox-lab runs drills side by side in slots (`scripts/acceptance-lib.sh`, `docs/architecture/engineering.md:341-445`):
ten planes per host, each with its own mark prefix, address ranges, ports and network account; a slot is
taken with `flock -n` (`acc_slot_claim`, `ACC_SLOT=auto` waits up to 600 s); `acc_plane_holder` refuses a plane
whose marks or account another node claims before touching anything; accounts are made on demand with
`systemd-sysusers`; teardown deletes the node's claim table and fails if anything is left.
`scripts/regression.sh` runs three lanes by default.

Verdict: sandbox-lab is better (parallel throughput, no manual accounts or `nft delete`, a refusal up front
instead of 36 opaque failures). AgentRun's serial default is a stopgap.

Recommendation: give each runner worker a slot held by `flock`; suffix node names with it (the existing name
hash then separates ranges); derive the account from the slot and create it in a real-backend preflight in
`runner::main`; refuse a slot whose `ar_marks_*` claim names another uid; delete a node's claim table when its
scenario ends.

## Fix (2026-12-08)

What changed (`crates/tools/bench/tests/acceptance/`):

- `slot.rs` (new): each runner worker runs in a slot. A slot is three node names (`node-a` to
  `node-c`, suffixed `-s<n>` past slot 0), each with a plane of its own: marks
  `0x{10000 + plane * 0x1000}` (4,096 of them), guest subnet `10.{40 + plane}.0.0/24` and account
  `agentrun-net-<node>`, with `plane = slot * 3 + letter`. Planes are fixed, not hashed: a hash of
  48 names into 200 ranges collides. Over a real backend a slot is held by `flock`
  (`slot-<n>.lock` under `AGENTRUN_ACCEPTANCE_SLOT_DIR`, default `/run/agentrun-acceptance`), so the
  workers of one run and of other runs never share one. The run waits up to
  `AGENTRUN_ACCEPTANCE_SLOT_WAIT` seconds (default 600) for a free slot. On the simulated backend a
  slot is the worker's index, so the suffixed names run on every change.
- Before it touches anything, a slot is passed over when any `ar_marks_*` claim on the host refuses
  one of its nodes. The harness decides this with the node's own `Claim::decide` over
  `nft -j list tables`. A slot is also passed over when one of its nodes' hub tags matches a node of
  an earlier slot or of a policy table on the host. `node-a-s6` has `node-c-s3`'s tag, so slot 6 is
  never taken. A table of the node's own name left under another account says how to delete it.
- `runner.rs`: the run takes its slots before the first scenario and makes the missing accounts
  with `systemd-sysusers` (run as root; the accounts stay on the host). A run that can take no slot
  or make no account fails once, naming why and which accounts. Both backends default to two
  workers. A scenario that never answers leaves its slot locked to its nodes: its worker takes
  another free slot or stops, and scenarios no worker could run are reported failed.
- `real.rs`/`node.rs`: `net_uid` names only `agentrun-net-<node>`. A real node's network names (hub
  and VMM namespaces, uplink, policy and claim tables) are removed when its scenario ends. At exit
  the run kills its children and removes what nodes of hung scenarios hold.
- `cell.rs` (outside this issue's files, one line): a cell's node names take the slot's suffix.

Readings taken: fixed planes rather than the name hash (a collision would refuse a node's claim
mid-run); accounts made by the run (no manual step) rather than checked.

Tests: `cargo test -p agentrun-bench --test acceptance -- --test-threads 3` (simulated, three slots,
suffixed names): 86 passed, 37 ignored (Linux/KVM only), and one failed: `r2.e2b.sdk`, which has no SDK
unless the gate names one (issue 0059), and passed with one named. Clippy of `agentrun-bench` passed. Not run: a real-backend run (needs a
KVM host and root).

## References

- `crates/tools/bench/tests/acceptance/real.rs` (`net_uid`, `node_file`), `runner.rs`
- `crates/runtime/net/src/marks.rs` (`Claim::decide`), `crates/runtime/daemon/src/setup.rs` (`SYSUSERS`)
- Issues 0017, 0055

## Verification (2026-12-08, run 5)

Run 5 on the x86_64 KVM host (2026-12-08, the working tree of issues 0053 to 0074, the kit rebuilt with Cloud Hypervisor patch 0035): full acceptance with one worker, Cloud Hypervisor 73 passed, 0 failed, 51 ignored in 15 min 41 s (run 4: 54 passed, 18 failed); Firecracker 73 passed, 0 failed, 51 ignored in 18 min 56 s. Each ignored scenario names its reason (simulated backend only, or not built yet). Scoreboards `results/{ch,fc}-run5.json` under the host's run directory.

The second criterion was exercised without making an account on the shared host: a refusing `systemd-sysusers` stood in for the real one (see the criterion).
