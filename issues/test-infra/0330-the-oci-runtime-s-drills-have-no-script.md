---
id: 330
title: "Seven of the OCI runtime's drills have no script"
type: test-infra
labels: [type/test-infra, area/sentry, area/harness, priority/p2, needs/x86-kvm]
status: open
opened: 2027-01-02
milestone: S10
---

## Summary

The design qualifies `agentrun-sentry-oci` by eight drills in the guest of the census, and a ninth on a node. The
repository holds the eighth, the census's `obs-oci-probe` and `oci-spec-probe`. The other seven had no script.

## What is not validated

Every command of the runtime in one container's life; a CRI pod under containerd; the console; what an unfinished
`create` leaves; places below links and the working directory, and a `create` that waits for its sentry; the ends at a
memory limit; the user namespace.

## Current environment and why it falls short

The runtime's unit tests run over a host that is a stand-in. No container of it had run beyond what the two probes
start: one container each, with no network namespace, no limit, no terminal and no user namespace.

## Required environment

A guest of the switcher kernel with cgroup version 2, as root, with Python 3, a C compiler and the census's tools. The
CRI pod also needs containerd with its runc shim, `crictl`, four plugins of the container network interface and two
images.

## Evidence

`docs/sentry/oci.md`, "The drills", names each drill, its steps and what it passes on.

## Proposed next steps

1. One program with the drills, and a workload for each that the census's runner takes with `--extra`.
2. A builder of the CRI drill's archive, from pinned releases.

## Acceptance criteria

- [ ] Each of the eight drills has a script, judged by its own checks.
- [ ] The six that need no containerd pass in a guest.
- [ ] The CRI pod passes in a guest.

## References

- `docs/sentry/oci.md`, `docs/sentry/gates.md`
- `crates/sentry/sentry-oci`, `scripts/sentry-census/run.sh`
- Issue 0017
