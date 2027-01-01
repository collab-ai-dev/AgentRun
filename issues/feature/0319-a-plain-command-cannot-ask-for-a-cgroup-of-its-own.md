---
id: 319
title: "A plain command cannot ask for a cgroup of its own, and no CPU time of a command is told"
type: feature
labels: [type/feature, area/guest, priority/p3]
status: open
opened: 2027-01-01
milestone: none
---

## Summary

A supervised execution and the application run in a cgroup of their own. Every other command has none, and nobody reads what the cgroups that exist counted.

## Motivation

A caller who starts a build tool or a test server by a plain execution and kills it may leave a program that began a session of its own. A caller who pays for CPU time cannot see which command used it.

## Current behavior

- `whole_tree` of a launch (`crates/guest/agent-core/src/platform.rs`) is set for a supervised execution and for the application alone; the wire has no field that asks for it.
- The cgroups have no controller, and `cpu.stat`, which the kernel keeps without one, is not read.

## Proposed solution

An optional field of the execution request in `specs/`, which sets `whole_tree`, and the CPU time of such a command in its exit's answer.

## Alternatives considered

A cgroup for every command: it costs a start two writes and a directory, and most commands leave nothing.

## Acceptance criteria

- [ ] A plain command that asks for it leaves no process at its kill, also none that called `setsid`.
- [ ] Its exit states the CPU time it used.
- [ ] A command that does not ask makes no directory.

## References

- `docs/guest/linux-agent.md`, "A cgroup of its own"
- Related: issue 0300
