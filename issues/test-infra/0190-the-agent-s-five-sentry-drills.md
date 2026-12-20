---
id: 190
title: "The agent's five sentry drills: written"
type: test-infra
labels: [type/test-infra, area/sentry, area/guest, area/harness, priority/p2, needs/x86-kvm]
status: in-progress
opened: 2026-12-17
milestone: S10
---

## Status on this tree

This record was closed with "fixed in the commit that adds this file (the five drills written; the control server reads SO_PEERCRED itself)". The builds and runs it cites are KVM runs of an earlier tree, not of
this one, so they do not validate it. The change it describes is in this tree; the record stays in progress
until runs of this tree meet its acceptance, the agent-drills part of the regression (5 of 5 drills), and it is closed again only with those
run IDs.

## Summary

The regression's `agent-drills` part (issue 0210's runner) runs, by exact name, the agent's tests that start the
**real** sentry as the agent starts it, and fails by name on a drill the test binary does not hold. The agent's
crate held none (its only `#[ignore]` test was `reclaim`, which needs root), so the part reported `0 of 5 drills
pass` and could never pass. This issue writes the five drills, and fixes the one sentry defect they found: the
control server refused its launcher whenever the launcher was outside the sentry's PID namespace.

The record's earlier front matter said `in-progress`; its "What was done" and the gate runs show the work complete
(5 of 5 in `pt55`, `pt59` and `pt97`), so it is closed here.

## What is not validated

Before this work: the five drills of `docs/sentry/gates.md`, "The agent's drills", and the test table of
`docs/sentry/integration.md`, "Tests". Nothing ran the agent's start, end, view synchronization, strict release
and one-user start against the real sentry on a switcher kernel.

## Current environment and why it falls short

The agent's unit tests run without a guest kernel that has the switcher, so they use a fake sentry
(`fake.test.rs`). The drills need a guest with the switcher kernel and root; the regression runs them in a census
guest. The development Mac and a plain `cargo test` run none of them.

## Required environment

The x86_64 lab host with KVM and the switcher kernel, a census guest as root, the agent's test binary built with
the tree under test, and the sentry under test copied to the path where the agent looks for it.

## Evidence

```text
=== sentry::tests::a_dead_sentry_leaves_no_bind_and_no_control_directory
no such drill in the test binary
```

After the fix, regression `pt55`: `pass agent-drills 5 of 5 drills pass`, each drill printing `DRILL PASSES`; the
same in `pt59` and in `pt97` (the gate passing with the reference).

## What was done

Rule (`docs/sentry/gates.md`, "The agent's drills"; `docs/sentry/integration.md`, "Tests"):

- Fixed names, which the workload runs by exact name after checking that the binary lists them:
  `sentry::tests::a_dead_sentry_leaves_no_bind_and_no_control_directory`,
  `sentry::tests::a_sentry_that_closes_its_connection_is_ended_and_cleared`,
  `sentry::launch::tests::a_launch_into_the_sentry_keeps_its_oom_score_adj`,
  `sentry::tests::a_mount_reaches_the_sentry_below_the_bind_point_and_leaves_it_strictly`,
  `sentry::tests::a_tenant_with_no_root_runs_in_a_sentry_of_its_one_user_with_no_capability`.
- Each is `#[cfg(target_os = "linux")]` and `#[ignore = "…"]`, so a plain `cargo test` runs none; a guest runs the
  binary with `--ignored`, as root, on the switcher kernel. Each prints `drill: …` progress lines and finally
  `DRILL PASSES`, ends with status 0, within the workload's 120 s per drill.
- The sentry's path comes from `AGENTRUN_SENTRY_DRILL_BINARY`. The tests are
  `#[tokio::test(flavor = "multi_thread", worker_threads = 2)]`: the agent's start blocks (`ensure` waits on the
  view synchronization) and runs inside `spawn_blocking`.

Changes:

1. `crates/guest/linux-agent/src/sentry/mod.rs`: declares the fixture module `drill` under
   `#[cfg(all(test, target_os = "linux"))]`, between `fake` and `tests`.
2. New `crates/guest/linux-agent/src/sentry/drill.test.rs`, the shared fixture (every helper `pub(super)`):
   `binary()` (reads `AGENTRUN_SENTRY_DRILL_BINARY`), `tenant(path)` under `TENANT_TREE`, `mounts_below(place)`
   over `/proc/self/mountinfo`, `mount_tmpfs` and a strict `unmount`; `tree()`, which binds `/` non-recursively
   at the tenant tree and makes it private when it is not yet a mount point, so the agent's own directories under
   `/run` stay outside it, and reuses the bind for later drills; `DrillHost`, a `SentryHost` delegating to
   `system::KernelHost` that keeps a `try_clone()` of each control stream so a drill can write raw bytes;
   `drill(binary, tenant_root)` building the agent's sentry with
   `SentrySettings { barrier: false, userns: false, file_rules: true, tenant_root }`; `Drill::start` (runs `ensure`
   in `spawn_blocking` and panics with the error and the sentry's log), `Drill::log`, `Drill::write_raw`;
   `spawn_inside`, `spawn_of`, `run_inside` and `run_inside_as` (a pipe as target 1, answering stdout and the exit
   code).
3. `crates/guest/linux-agent/src/sentry/mod.test.rs`: four drills; `crates/guest/linux-agent/src/sentry/launch.test.rs`:
   one drill.
   - Dead sentry: a tenant tmpfs enters through a bind below the bind point; `SIGKILL` to the sentry's group
     leader; within 100 × 50 ms the control directory is gone, `!running.alive()`, `live()` is `None`, and no bind
     of the dead sentry holds the tenant filesystem.
   - Closed connection: a `/bin/sleep 300` runs inside; `write_raw(&[0xff; 8])` sends a frame whose length is
     above any the sentry takes; within 10 s the sentry's pid is gone, the sleeper's leader ends with 137, the
     control directory goes within 5 s, and `live()` is `None`.
   - OOM score: `ask_start` of `cat /proc/self/oom_score_adj` as root with kernel confinement and
     `oom_score_adj: Some(-500)` prints `-500` and exits 0. This drill uses `sentry_binary(&current_exe())`, the
     image path `/usr/bin/agentrun-sentry`, not the environment variable: the workload copies the sentry under test
     there.
   - Mounts: a tmpfs mounted before the start is visible inside; one mounted after is not until `sync_view()`, then
     is; a holder (`exec 9< …; sleep 60`) makes a strict release answer `Released::Busy` and the bind is put back;
     after the holder is killed the strict release is retried every 100 ms, up to 50 tries, until it succeeds, and
     the mount leaves the view.
   - One user: started for `TenantUser::new(1000, 1000, &[])`; the sentry proper (found under the waiting parent,
     its cmdline holding no `--netns-broker`) has all four UIDs and GIDs 1000, every capability set zero and
     `NoNewPrivs: 1`; a user process prints the same; a file it creates in `/tmp` is owned by 1000, a write to
     `/etc` is refused, and spawns as `(0,0)`, `(1001,1000)` and `(1000,0)` are refused.
4. The sentry fix, `crates/sentry/sentry/src/control/server.rs`, `peer_uid` (Linux): it no longer calls
   `rustix::net::sockopt::socket_peercred`, which types the peer's pid as a never-zero `Pid`. Under `--confine` the
   sentry unshares `CLONE_NEWPID` and forks, so its launcher (the agent or the OCI runtime) is outside its PID
   namespace and has pid 0 there: the answer read as an error and the launcher was refused. The new code reads
   `getsockopt(SOL_SOCKET, SO_PEERCRED)` into a zeroed `libc::ucred` and answers `Some(uid)` only when the call
   succeeds and the returned length is `size_of::<ucred>()`, under `#[allow(unsafe_code)]` with a `// SAFETY:`
   comment (the crate root is `#![deny(unsafe_code)]`). The cfg narrows from `any(linux, android)` to Linux; the
   fallback for other systems still answers the process's own UID. The seccomp rule (`getsockopt` with
   `SOL_SOCKET`, `SO_PEERCRED` read only; `docs/sentry/confinement.md`, the socket option table) still matches.
5. Same file, `Server::connection`: the `control peer refused` warn record carries `peer` (the UID read, or -1)
   and `launcher` (the expected UID).

Tests:

- The five drills above (ignored, Linux only).
- `crates/sentry/sentry/src/control/server.test.rs`, `the_peer_of_a_pair_of_this_process_is_its_own_user`: for a
  `UnixStream::pair()`, `peer_uid` of either end equals the process's UID; it runs on every host (on macOS
  through the fallback).

Pitfalls:

- In the mount drill the leader's `Exited` comes before the sentry has closed the files of every process of the
  group, so a strict release right after the holder ended may still answer busy: retry, do not assert success on
  the first try.
- `tree()` keeps its bind of `/` for later drills in the same binary run; the gate counts the sentries the drills
  leave, so each drill cleans its own mounts.

## Proposed next steps

- The same `rustix` `socket_peercred` call remains in `crates/runtime/net/src/channel/frames.rs`,
  `crates/runtime/mount-server/src/daemon.rs` and `crates/runtime/uffd-sys/src/passing.rs`. They will meet the
  same refusal when their peer is in another PID namespace; they are not changed here.

## Acceptance criteria

- [x] The five drills exist under their fixed names, ignored and Linux-only, each printing `DRILL PASSES`.
- [x] Regression `pt55`: `pass agent-drills 5 of 5 drills pass`; the same in `pt59` and `pt97`.
- [x] The `peer_uid` fix lets the census probes `obs-probe`, `obs-oci-probe` and `oci-spec-probe` reach their
  sentry or OCI runtime (issue 0210).

## References

- Design: `docs/sentry/gates.md`, "The agent's drills"; `docs/sentry/integration.md`, "Tests";
  `docs/sentry/census-probes-outside.md` (the `agent-drill` workload); `docs/sentry/confinement.md` ("Control
  channel", the peer check).
- Code: `crates/guest/linux-agent/src/sentry/drill.test.rs`, `crates/guest/linux-agent/src/sentry/mod.test.rs`,
  `crates/guest/linux-agent/src/sentry/launch.test.rs`, `crates/sentry/sentry/src/control/server.rs` (`peer_uid`,
  `Server::connection`), `crates/sentry/sentry/src/control/server.test.rs`.
- Issue 0210 (the runner whose `agent-drills` part found it), issue 0217 (verified with the drills, 5 of 5).
