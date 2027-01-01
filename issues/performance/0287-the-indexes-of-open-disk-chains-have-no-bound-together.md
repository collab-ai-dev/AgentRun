---
id: 287
title: "The indexes of the disk chains that a remote process holds open have no bound together, and no start is refused for them"
type: performance
labels: [type/performance, area/node, priority/p3]
status: closed
opened: 2026-12-31
closed: 2027-01-01
milestone: none
resolution: "fixed in c0686465"
---

## Summary

The remote process keeps the merged index and the jump tables of every disk chain that it serves. One object of an index is refused above 256 MiB; a chain of 128 layers and a process of many chains have no limit.

## Motivation

A layer of many short runs is valid. Some hundred disks written that way take more memory than the process was given, and the process that ends serves every guest of the node.

## Current behavior

- `MAX_INDEX_BYTES` (`crates/runtime/remote/src/chains.rs`) bounds one object.
- `agentrun_remote_disk_chain_index_bytes` states what the open chains hold. Nothing acts on it.
- The start plan has a figure for the largest merged index (`largest_merged_index_bytes`, `crates/runtime/launch/src/plan.rs`), which only tests set.

## Proposed solution

Compute the peak of an open from the chain document alone, in checked arithmetic: the entries of all layers, twice for the merge, the largest layer beside them, and the jump tables. Refuse a chain above a setting before anything of it is fetched. Reserve the peak where a start is admitted and give back what the merge did not take.

## Alternatives considered

A fixed guess for each chain: a real chain can be above it, and it would be refused with memory free.

## Acceptance criteria

- [x] A chain above the bound is refused before a request goes out, and the text names both figures.
- [x] The figure is not below what a counting allocator sees for 128 layers of 4 KiB runs.

## References

- `docs/node/remote-process.md`, the table of what the process holds
- `crates/runtime/layer-codec/src/chain.rs`, `ChainReader`
