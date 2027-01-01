---
id: 305
title: "Drill steps are missing for guests that fail to start, for hooks at an expiry and for a disk that stands still"
type: test-infra
labels: [type/test-infra, area/harness, needs/x86-kvm, priority/p2]
status: open
opened: 2027-01-01
milestone: none
---

## Summary

Unit tests with a fake guest or a simulated VMM cover these cases. No step has a real guest for them.

## Motivation

The parts that a fake replaces, a kernel that boots, a process that dies and a filesystem that is frozen, are where such cases went wrong before.

## Current behavior

No step has:

- a guest that never answers, or whose VMM ends in the boot; an application that ends before it is ready, or never is;
- a hook over HTTP, an asynchronous one, one that is running when the node's process dies, or one that aborts the pause at an expiry (`further.23-hooks-that-abort` has the abort and the time limit of a program);
- a stream that is held longer than the sandbox's idle time, and the pause that follows its close;
- an upload to a frozen filesystem beside a command and the thaw;
- a restart of the network process with a session and a port stream open, and the time until the first command works again (`r1.restart.network-process` opens neither).

## Proposed solution

Add them to `further.03-guest-health`, `further.23-hooks-that-abort` and `r1.restart.network-process`, which have the guests they need.

## Alternatives considered

None.

## Acceptance criteria

- [ ] Each case is a step of a scenario that passed on both VMMs.

## References

- `docs/implementation/acceptance.md`
- Related: issue 0082, issue 0235
