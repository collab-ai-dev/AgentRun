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

**Runs**, 2027-01-02, in a census guest of the switcher kernel on nested x86_64 KVM (Linux 6.8 host, 12 processors), one
guest at a time. The CRI pod's archive was a stand-in made from what the host held: containerd 2.3.2 and crictl 1.36.0 of
its k3s, CNI plugins of the same, `alpine:3.20` and a pause image around a static program that waits. The pinned archive
of `scripts/guest/build-oci-drill-assets.sh` needs downloads and was not built.

The first runs found four faults of the runtime and the sentry, each fixed and run again:

| Drill | What it found |
|---|---|
| The console | The sentry's pump read a host terminal blocking and held the output; a resize of the console reached no tenant (no console follower ran) |
| Places | A working directory that is a file was created, and its sentry and mounts stayed |
| A CRI pod | `crictl exec -i -t`: the terminal answered its group by the table's numbers, and an interactive shell in the container's PID namespace stopped itself |
| A memory limit | Four allocators at 128 MiB: in two of six runs the hard limit was met, once with an OOM kill of the sentry. The watch waited for the first process's memory while the others charged past it |

The last run, with every fix, passed every drill in one guest: every command 39 checks, the console 12 (`RESIZE_OK`), an
unfinished create 22, places 34, a memory limit 33, the user namespace 38, the CRI pod 33 (`SANDBOX_READY`, `web-pod`, an
`inet 10.88.` line, `exec -i -t`, `got-term`, `teardown rc=0`). The memory limit passed twice more alone.

## Proposed next steps

1. One program with the drills, and a workload for each that the census's runner takes with `--extra`.
2. A builder of the CRI drill's archive, from pinned releases.

## Acceptance criteria

- [x] Each of the eight drills has a script, judged by its own checks.
- [x] The six that need no containerd pass in a guest.
- [x] The CRI pod passes in a guest (with the stand-in archive above).
- [ ] The CRI pod passes with the pinned archive of `scripts/guest/build-oci-drill-assets.sh`.
- [ ] The node drill: a node's sentry guest runs the first three drills through a test-only init of the template's tools
  drive, and the node's acceptance reads their results.

## References

- `docs/sentry/oci.md`, `docs/sentry/gates.md`
- `crates/sentry/sentry-oci`, `scripts/sentry-census/run.sh`
- Issue 0017
