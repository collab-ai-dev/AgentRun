---
id: 301
title: "A launch with a user, a terminal or an OOM score forks the whole agent"
type: performance
labels: [type/performance, area/guest, priority/p3]
status: closed
opened: 2027-01-01
closed: 2027-01-01
milestone: none
resolution: "fixed in 8ebeed1d"
---

## Summary

A command as root with pipes starts through `posix_spawn`. Every other one needs a hook between fork and exec, so the standard library forks the agent.

## Motivation

A fork copies the agent's page tables and write-protects its memory, on every CPU that runs one of its threads. Commands of a user are the usual case.

## Current behavior

- `crates/guest/linux-agent/src/launch.rs` starts every child: `clone` with `CLONE_VM`, `CLONE_VFORK` and `CLONE_PIDFD`, on a stack of its own. The child makes system calls only.
- Start and end of a command, at the median, on a host of 12 CPUs (test `as_another_user_what_a_start_costs`, two runs):

| Memory the agent holds | As | Before | After |
|---|---|---|---|
| 4 MiB, about an idle agent's | a user | 0.95 to 1.06 ms, by a fork | 0.61 to 0.69 ms |
| 4 MiB | root | 0.56 to 0.69 ms, by `posix_spawn` | 0.59 to 0.66 ms |
| 64 MiB | a user | 4.2 to 4.8 ms, by a fork | 0.60 to 0.76 ms |
| 64 MiB | root | 0.58 to 0.73 ms, by `posix_spawn` | 0.57 to 0.83 ms |

## Proposed solution

Launch with `clone` and `CLONE_VM | CLONE_VFORK`, the pidfd and the cgroup in the same call; the child makes system calls only. All of it in one module with one safe function.

## Alternatives considered

A helper process that forks in the agent's place: one more process in every guest, and a round trip for each command.

## Acceptance criteria

- [x] The time of a start as root and as a user is measured, before and after.
- [x] A start as a user allocates nothing and takes no lock in the child.

## References

- `docs/guest/linux-agent.md`, section "Identity and confinement"
- Related: issue 0099, issue 0300
