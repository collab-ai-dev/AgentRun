---
id: 224
title: "A Firecracker burst misses its jailed stock two times in three, and its spawns that give a TAP run one or two at a time"
type: performance
labels: [type/performance, area/vmm, area/node, priority/p2, needs/x86-kvm]
status: in-progress
opened: 2026-12-17
milestone: M8
---

## Summary

In the aligned levels (4,096 creates 32 at a time, the node's pool defaults, native network),
Firecracker's jailed partition started full (1,024) and still missed 2,774 of 4,099 claims (B-24);
Cloud Hypervisor missed 1,405 of 4,099. The burst rate is set by the mean create (the delete and
the client are about 3 ms of a 35 to 38 ms cycle), and a miss costs four to five times a hit.
The record named three causes, found by reading the code against the burst's phases; its list did not survive the
rebuild. The title keeps two of them: the stock is missed two times in three, and the spawns that give their VMM a TAP
run one or two at a time.

## Restored from feat/align

This record was issue 0189 on feat/align (`d520c429`). The rebuild of feat/align onto main (`3d02b73`) dropped
the file, and another branch has since taken its number, so it is restored here as 0224. Only the record's opening
summary survived, up to its list of causes; the rest is rebuilt from main's code.

What main carries (`a8188cb6`, branch `feat/vmtest`): the process pool of `crates/vmm/driver/src/pool.rs` keeps one
partition per jail shape, raises a partition's target by one on each miss up to its ceiling, and refills with
`pool.refill_concurrency` builds at once (one at a time while hot work that shares a host-wide lock runs). Its
partitions and takes are counted in `crates/vmm/driver/src/pool_metrics.rs`. Whether main's pool still misses as
feat/align's did has not been measured on the lab host since the rebuild.

## Environment

The x86_64 KVM acceptance host, feat/align, run B-24.

## Workload and method

The aligned levels: 4,096 creates 32 at a time with the node's pool defaults and a native network on every create.

## Measurements

| Backend | Partition at start | Claims missed |
|---|---:|---:|
| Firecracker | 1,024 (full) | 2,774 of 4,099 |
| Cloud Hypervisor | | 1,405 of 4,099 |

A create's cycle is 35 to 38 ms, of which the delete and the client are about 3 ms; a miss costs four to five times a
hit.

## Target

A burst from a full stock claims a stocked process for nearly every create, as sandbox-lab's does.

## Analysis

The miss rate, not the hit's cost, sets the burst's rate. The causes the record listed are not recovered here; the
title's second cause (spawns that give a TAP run one or two at a time) points at the refill's pace where a spawn takes
a network slot's queue.

## Proposed next steps

- Run the aligned levels on main on the lab host with the pool's families, and record the misses per partition.
- If the misses hold, find where the refill serializes the spawns that take a TAP, and lift it.

## Acceptance criteria

- [ ] The aligned levels on Firecracker miss the jailed partition no more often than on Cloud Hypervisor.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Code: `crates/vmm/driver/src/pool.rs`, `crates/vmm/driver/src/pool_metrics.rs`, `crates/vmm/driver/src/jail/spawn`.
- Related: issues 0180, 0225, 0230.
