---
id: 13
title: "Guest agent runs no sentry of its own; diagnostics list only OCI sentries"
type: feature
labels: [type/feature, area/guest, area/sentry, priority/p2]
status: open
opened: 2026-12-04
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

- [ ] In a sentry guest, an execution the agent starts runs under a sentry listed by diagnostics.
- [ ] A lease request paces that sentry's watchdog.

## References

- `crates/guest/agent-core/src/sentries.rs`, `crates/sentry/sentry-control/src/index.rs`,
  `crates/sentry/sentry-oci/src/index.rs`
- `docs/guest/linux-agent.md`, `docs/sentry/integration.md` ("Start", "The tenant with no root"),
  `docs/sentry/confinement.md` ("The index", "The watchdog")
- Commit `1a7bf44`
