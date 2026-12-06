---
id: 13
title: "Guest agent runs no sentry of its own; diagnostics list only OCI sentries"
type: feature
labels: [type/feature, area/guest, area/sentry, priority/p2]
status: closed
opened: 2026-12-04
closed: 2026-12-06
resolution: fixed in c9a1f99
milestone: M10
---

## Summary

The Linux guest agent starts no sentry of its own. Its diagnostics' `sentries` list therefore
names only the sentries the OCI runtime (`agentrun-sentry-oci`) started, and a lease request paces
no watchdog.

## Motivation

The design has the agent of a sentry guest start the sentry after its move into the `user` cgroup,
so no tenant code runs before it (`docs/guest/linux-agent.md`, start step 7;
`docs/sentry/integration.md`, "Start"); with `agentrun_sentry_tenant_root=off` the sentry starts with
the first execution. Without it, a sentry guest's executions that do not go through the OCI runtime
have no sentry, diagnostics cannot see one, and the lease paces no watchdog.

## Current behavior

- `crates/guest/agent-core/src/sentries.rs`: reads the OCI runtime's index of its sentries
  (`SentryIndex` of `crates/sentry/sentry-control/src/index.rs`); the only writer is
  `crates/sentry/sentry-oci/src/index.rs`.
- `docs/decisions/open-questions.md`, "Readings of the diagnostics recorder", **Still open**: "the
  agent starts no sentry of its own, so `sentries` lists only the OCI runtime's sentries, and a
  request of the lease paces no watchdog."

## Proposed solution

Build the agent's sentry start as the design states it (start step 7, the tenant-with-no-root
variant, the two sentry threads: log drain and control reader), register the sentry where
diagnostics read it (beside the OCI runtime's index, keeping one writer per entry), and pace its
watchdog from the lease.

## Alternatives considered

- Route the agent's executions through the OCI runtime: one path, but adds containerd to guests
  that do not otherwise need it.

## Acceptance criteria

- [x] In a sentry guest, an execution the agent starts runs under a sentry listed by diagnostics.
- [x] A lease request paces that sentry's watchdog.

## Resolution

- `c9a1f99` builds the agent's sentry (`crates/guest/linux-agent/src/sentry/`):
  - its start at boot with a tenant root, or with the first execution as the one user without one;
  - the read-ahead of its binary before the cgroup move;
  - the start's steps, the log drain and the control reader;
  - its end: the group killed and waited for, every process ended with 137;
  - executions and sessions in it, and the memory guard's setting and ends for memory.
- Diagnostics read it in process, ahead of the OCI runtime's index, and each look of a lease asks its `Health`, which
  paces its watchdog. The agent writes no entry of the index, so each record keeps one writer.
- The code began as an uncommitted draft for this issue in an agent's worktree. That draft never built the sentry at the
  agent's start; this commit adds that and lands the rest.
- Both criteria are met with a fake sentry over the real control channel (macOS and Linux unit tests). Neither has run
  in a real sentry guest: that needs the x86_64 switcher kernel, so the run moves to issue 0017.
- Not built: the sentry's view of the mounts (start step 11 and "Mounts"); it moves to issue 0048.
- Readings: `docs/decisions/open-questions-vmm-guest.md` ("The agent's own sentry").

## References

- `crates/guest/agent-core/src/sentries.rs`, `crates/sentry/sentry-control/src/index.rs`,
  `crates/sentry/sentry-oci/src/index.rs`
- `docs/guest/linux-agent.md`, `docs/sentry/integration.md` ("Start", "The tenant with no root"),
  `docs/sentry/confinement.md` ("The index", "The watchdog")
- Commit `1a7bf44`
