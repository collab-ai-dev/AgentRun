---
id: 300
title: "What a command started outside its process group outlives its kill, and nobody counts what a command used"
type: feature
labels: [type/feature, area/guest, priority/p2]
status: closed
opened: 2027-01-01
closed: 2027-01-01
milestone: none
resolution: "fixed in 0147a416"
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

Built for a supervised execution and for each run of the application. What a plain command could ask for, and the CPU time of a command, are issue 0319.

## Alternatives considered

A cgroup for every command: it costs a start two writes and a directory, and most commands leave nothing.

## Acceptance criteria

- [x] A supervised command whose child called `setsid` leaves no process at its replacement: `in_a_cgroup_of_its_own_a_command_ends_with_what_began_a_session`, as root on a Linux host.
- [x] The start of a command that asks for no tree costs what it cost before: it makes no directory and opens no file (`tree_of`, `crates/guest/linux-agent/src/spawn.rs`). Told from the code, not measured.

## References

- `docs/guest/linux-agent.md`, sections "Processes" and "Identity and confinement"
- Related: issue 0301
