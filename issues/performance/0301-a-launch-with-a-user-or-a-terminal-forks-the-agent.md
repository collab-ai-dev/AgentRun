---
id: 301
title: "A launch with a user, a terminal or an OOM score forks the whole agent"
type: performance
labels: [type/performance, area/guest, priority/p3]
status: open
opened: 2027-01-01
milestone: none
---

## Summary

A command as root with pipes starts through `posix_spawn`. Every other one needs a hook between fork and exec, so the standard library forks the agent.

## Motivation

A fork copies the agent's page tables and write-protects its memory, on every CPU that runs one of its threads. Commands of a user are the usual case.

## Current behavior

- `crates/guest/linux-agent/src/spawn.rs` sets `pre_exec` for a user, a terminal, a filter and an OOM score.
- The cost against `posix_spawn` is not measured here.

## Proposed solution

Launch with `clone3` and `CLONE_VM | CLONE_VFORK`, the pidfd and the cgroup in the same call; the child makes system calls only. All of it in one module with one safe function.

## Alternatives considered

A helper process that forks in the agent's place: one more process in every guest, and a round trip for each command.

## Acceptance criteria

- [ ] The time of a start as root and as a user is measured, before and after.
- [ ] A start as a user allocates nothing and takes no lock in the child.

## References

- `docs/guest/linux-agent.md`, section "Identity and confinement"
- Related: issue 0099, issue 0300
