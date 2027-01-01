---
id: 69
title: "A node that just started refuses networked creates for want of an egress worker group: the cell places on it before its first group is prepared"
type: bug
labels: [type/bug, area/node, area/control-plane, priority/p2]
status: closed
opened: 2026-12-08
closed: 2027-01-01
milestone: M8
resolution: "fixed in c032177a"
---

## Summary

A node sends `READY=1` and joins its cell before its egress supervisor has prepared any worker
group. A version becomes active only once its first group is prepared, and groups are prepared off
the create path. So a networked create placed within that window ends `network_unavailable` ("no
egress worker version is active", or "the egress worker supervisor is not running yet"). On the
x86_64 host, Cloud Hypervisor nodes started fast enough that the cell placed a create 0.4 s after
`READY=1`. `r2.cell-lifecycle.boot`, `.snapshot`, `r2.redis-loss` and `r2.replica-loss` failed in a
full run, and passed when run alone.

## Environment

- Host: x86_64 bare-metal KVM, kernel 7.0, Ubuntu 26.04; three nodes and two cell replicas of the
  acceptance harness; Cloud Hypervisor (not seen with Firecracker, whose nodes start more slowly).

## Steps to reproduce

1. A Cloud Hypervisor kit on x86_64; a full acceptance run (`--test-threads 1`).
2. The `r2.cell-lifecycle.*` scenarios: a create through the cell right after the nodes start.

## Expected behavior

"Exhausted prepared capacity returns a retryable error before the admission opens its gates"
(`docs/node/network/egress-workers.md`, "Groups and versions"). A node that has no prepared group
at all should not take a networked create in its first second: either it does not offer network
capacity to the cell until a group is prepared, or the cell retries the refusal on another node or
later.

## Actual behavior

```text
INFO agentrun_daemon::start: bind the control listener and send READY=1 process="control" step=17 total=27
INFO agentrun_daemon::egress: the egress worker groups are taken back taken=0
WARN ... an operation ends with a failure ... ended network_unavailable: no egress worker place for
  ar1-...: no egress worker version is active                (0.42 s after READY=1)
r2.cell-lifecycle.boot: create by boot: 400 invalid_request: a node refused the create: InvalidRequest
```

When run alone, the same scenario hit the refusal once and still passed.

## Logs and evidence

As above. The client sees `invalid_request` for a refusal the node classed `network_unavailable`,
which also looks wrong: the placement maps `NodeErrorCode::NetworkUnavailable` to
`InternalCode::NetworkUnavailable` (`crates/control-plane/placement/src/engine.rs`). Where the 400
comes from is not traced.

## Analysis

- `EgressSupervisor::assign` answers `NoVersion` until `prepare` makes the first group of the
  candidate version (`crates/runtime/node/src/egress.rs`).
- The daemon makes the supervisor after `READY=1` (step 26, "start the background loops"), and
  `NativeFeed::assign` refuses until it is attached (`crates/runtime/daemon/src/native/feed.rs`).

## Proposed next steps

A design decision: hold the node's network capacity at zero in its heartbeat until the active
version has a prepared group (best for availability; no create is refused), or have the cell treat
`network_unavailable` from a node as retryable elsewhere. Then trace the `invalid_request` mapping.

## Acceptance criteria

- [x] A create placed on a node in its first second either waits for, or is placed past, the
      node's first egress group.
- [x] `r2.cell-lifecycle.*` pass in a full Cloud Hypervisor run on the x86_64 host.
      (run 5: all eleven)

## Review against sandbox-lab (2026-12-08)

Sandbox-lab awaits `Supervisor::prepare` on the start path (`crates/runtime/sandboxlet/src/daemon.rs:950`;
`daemon/egress/supervisor.rs:122-123, 513-569`): it takes back old groups, starts every spare group, activates
the version and installs the pool, and only then sends `READY=1` (`daemon.rs:1562`), starts the supervisor's
loop and builds the placement actor. The start order is the gate; a `NetworkUnavailable` is also a host fault
the scheduler retries elsewhere (`service/error.rs:566`, `crates/control-plane/scheduler/src/lib.rs:3115-3123`).

AgentRun spawns `prepare_workers` at the end of `ControlProcess` construction, after `READY=1` and the
placement owners (`crates/runtime/daemon/src/control.rs`). Run 4's node logs show each refused create within
0.4 s of `READY=1`.

Verdict: sandbox-lab is better on availability. Its cost (every spare group started serially before ready)
need not be copied.

Recommendation: in `control.rs`, prepare **one** group of the candidate version on a blocking thread before
step 17 (bind and `READY=1`), require the version active, attach the supervisor, and leave the other spare
groups to `prepare_workers`. Add the step to `docs/node/control-process.md`; it fits
`docs/node/network/egress-workers.md` (prepared groups, kept off the create path).

The 400 `invalid_request` the client saw is a second defect: the node answered `network_unavailable` as a
retryable host fault three times (three sandbox ids in its log), which should end in a 503, and the API's
message drops the refusal's detail. Tracked in issue 0071.

## Fix (2026-12-08)

The node is not ready before an egress worker group has a place, as in sandbox-lab, but it starts
**one** group before `READY=1`, not every spare group.

- `crates/runtime/daemon/src/control.rs`: a new start step 17, "prepare the first egress worker
  group", comes before "bind the control listener and send READY=1". The start order now has 28
  steps.
  - Right after the store opens, a blocking thread calls `crate::egress::first_group`. It runs
    beside steps 8 to 16 (probe, credentials, marks, VMM driver and its start proofs, engine), so
    the executable's retention and the group's `systemd-run` overlap them.
  - Step 17 joins that thread, attaches the supervisor to the native network, and dials the
    group's feed once.
  - `prepare_workers` still prepares the other spares, from "start the background loops".
  - The start logs `retain_ms`, `took_ms` ("an egress worker group takes executions") and
    `waited_ms` ("the start waited for the first egress worker group").
- `crates/runtime/daemon/src/egress.rs`: `first_group` replaces `supervisor`.
  - It takes the recorded groups back, retains and offers the installed executable, and, only
    where no taken-back group has a place, runs one `prepare` step. That step starts one group of
    the candidate and makes the candidate active.
  - It refuses the start if, after that step, no group has a place.
- `crates/runtime/node/src/egress.rs`: `EgressSupervisor::has_place`.

**When the first group fails.** The start is refused (`DaemonError`), which is sandbox-lab's rule:

- A node that cannot carry any guest's traffic would only fail every networked create it took.
- `Restart=on-failure`, `RestartSec=1s` and no start limit retry it every second, and a failed
  candidate is remembered in memory only.
- A node whose groups were recorded (every node that once ran a worker, including one holding
  networked sandboxes) has a place after it takes them back. It neither waits nor refuses.

Two alternatives were rejected:

- Serving with networked creates refused: this is the defect.
- Holding network capacity at zero: the sellable ceiling is fixed at start, outside these files.

Residual risks:

- Group records survive a host reboot while their transient units do not, so a rebooted node
  takes back groups that no longer run. This was already the case before this fix.
- An upgrade's candidate is still prepared in the background.

Design pages:

- `docs/node/control-process.md`: new step 17, steps renumbered 18 to 28.
- `docs/node/network/egress-workers.md`: "Groups and versions". A failed candidate is retried at
  the next start.

Readings:

- In run 4's node logs, the old start spent 365 to 371 ms between "the egress worker groups are
  taken back" and "agentrund serves". This was `retain` copying and hashing the 370 MB debug
  `agentrund`, now overlapped with steps 8 to 16.
- The time `systemd-run --service-type=notify` takes for the first worker was not measurable here,
  since the VM runs no `agentrund`. The new `took_ms` and `waited_ms` fields will give it in the
  next acceptance run.

Tests, on the x86_64 VM, all passing:

- `cargo test -p agentrun-daemon --lib --test cell --test mounts`.
- `cargo test -p agentrun-node --lib`, which includes
  `egress::tests::a_place_exists_only_in_a_prepared_group_of_the_active_version_with_room`.
- New daemon tests:
  - `a_start_retains_the_executable_and_starts_one_group_as_a_transient_unit_before_it_is_ready`
  - `a_restart_whose_groups_are_taken_back_starts_none_before_it_is_ready`
  - `a_start_whose_first_group_does_not_start_is_refused`
  - `a_start_with_no_executable_and_no_group_taken_back_is_refused`
- Changed tests:
  - The start-order test: the step comes after the engine and before `READY=1`.
  - The development-profile start: its status names the step before `READY=1`.
- `cargo clippy --all-targets -D warnings` is clean.
- The `r2.cell-lifecycle.*` acceptance run is still owed.

## References

- `crates/runtime/node/src/egress.rs` (`EgressSupervisor::assign`, `offer_version`)
- `crates/runtime/daemon/src/egress.rs` (`supervisor`), `crates/runtime/daemon/src/native/feed.rs` (`assign`)
- `crates/runtime/node/src/entry/admit.rs`
- `crates/control-plane/placement/src/engine.rs` (`node_internal`)
- Issue 0061

## Verification (2026-12-08, run 5)

Run 5 on the x86_64 KVM host (2026-12-08, the working tree of issues 0053 to 0074, the kit rebuilt with Cloud Hypervisor patch 0035): full acceptance with one worker, Cloud Hypervisor 73 passed, 0 failed, 51 ignored in 15 min 41 s (run 4: 54 passed, 18 failed); Firecracker 73 passed, 0 failed, 51 ignored in 18 min 56 s. Each ignored scenario names its reason (simulated backend only, or not built yet). Scoreboards `results/{ch,fc}-run5.json` under the host's run directory.
