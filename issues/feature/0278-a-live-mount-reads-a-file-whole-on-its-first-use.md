---
id: 278
title: "A live mount fetches a whole file at its first read or write"
type: feature
labels: [type/feature, area/node, priority/p2]
status: open
opened: 2026-12-28
closed: null
milestone: none
resolution: null
---

## Summary

The mount server downloads a file whole into its cache before it answers the first `READ` of it, and before a `WRITE` into it.

## Motivation

The first 4 KiB of a 10 GiB file cost 10 GiB. The guest waits as long as the download takes.

## Current behavior

- Four ranges of 16 MiB are read at once. A range that breaks goes on from the byte that arrived last, and a store that is away has the guest wait, not fail.
- Other calls of the mount go past one that waits for its file.

## Proposed solution

A sparse cache file with a map of the parts it holds. A read fetches the parts it needs and reads ahead where reads follow each other; a write that covers a whole part fetches nothing; an upload fetches what is missing first.

## Alternatives considered

- To answer a read from the ranges that arrived while the rest of the file is still fetched: it helps the first byte, and still costs the whole file.

## Acceptance criteria

- [ ] The first 4 KiB of a 10 GiB object arrive after one request of at most 1 MiB.
- [ ] A file whose object changes between two parts never shows parts of two versions.
- [ ] A sequential read of 1 GiB is no slower than today.

## References

- `docs/node/mounts.md`, section "The mount server".
- `crates/runtime/mount-server/src/volume.rs`, `Volume::fetch`.
