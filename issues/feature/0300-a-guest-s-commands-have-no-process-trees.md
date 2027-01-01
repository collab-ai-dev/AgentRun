---
id: 300
title: "What a command started outside its process group outlives its kill, and nobody counts what a command used"
type: feature
labels: [type/feature, area/guest, priority/p2]
status: open
opened: 2027-01-01
milestone: none
---

## Summary

The agent knows the process group or the session of a command and no more. A program that began a session of its own leaves both.

## Motivation

What is left holds a port, a lock file or memory. An application that is replaced then fails to bind its port. No CPU time or memory of a command can be told either.

## Current behavior

- A kill, a liveness end and a replacement reach the group, or every process of a terminal's session.
- `docs/guest/linux-agent.md` says so: "No process gets a cgroup of its own".

## Proposed solution

A cgroup for each supervised command and for each command that asks for one, under the workload's cgroup, with no controller of its own: it is ended with `cgroup.kill` and read with `cpu.stat`. A command that does not ask for it pays nothing.

## Alternatives considered

A cgroup for every command: it costs a start two writes and a directory, and most commands leave nothing.

## Acceptance criteria

- [ ] A supervised command whose child called `setsid` leaves no process at its replacement.
- [ ] The start of a command that asks for no tree costs what it cost before.

## References

- `docs/guest/linux-agent.md`, sections "Processes" and "Identity and confinement"
- Related: issue 0301
