---
id: 305
title: "Drill steps are missing for guests that fail to start, for hooks at an expiry and for a disk that stands still"
type: test-infra
labels: [type/test-infra, area/harness, needs/x86-kvm, priority/p2]
status: closed
opened: 2027-01-01
closed: 2027-01-01
milestone: none
resolution: "all six steps passed on both VMMs"
---

## Summary

Unit tests with a fake guest or a simulated VMM covered these cases. No step had a real guest for them.

## Motivation

The parts that a fake replaces, a kernel that boots, a process that dies and a filesystem that is frozen, are where such cases went wrong before.

## Current behavior

Each case is a step now. All of them passed with real guests on Firecracker and on Cloud Hypervisor, on 2027-01-01:

- `further.23-hooks-that-abort` has the abort of a pause and of an expiry's pause, the time limit of a program, and a hook that runs when the node's process dies;
- `further.26-hooks-over-http` has a hook over HTTP and an asynchronous one;
- `further.27-starts-that-fail` has a guest that never answers, a VMM that ends before its application is ready, an application that ends, and one that is never ready;
- `further.28-held-stream-and-idle-time` has a stream that is held longer than the sandbox's idle time, and the pause that follows its close;
- `further.03-guest-health` has an upload to a frozen filesystem beside a command, and the thaw;
- `r1.restart.network-process` holds a session and a port stream over the restart, and prints the time until the first command works again.

## Proposed solution

Run them on both VMMs.

## Alternatives considered

None.

## Acceptance criteria

- [x] Each case is a step of a scenario that passed on both VMMs.

## References

- `docs/implementation/acceptance.md`
- Related: issue 0082, issue 0235
