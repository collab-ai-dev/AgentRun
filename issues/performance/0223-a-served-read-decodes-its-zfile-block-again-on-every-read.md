---
id: 223
title: "A served read of a compressed layer decoded its ZFile block again on every read: the remote process kept no decoded block cache"
type: performance
labels: [type/performance, area/remote, priority/p2]
status: in-progress
opened: 2026-12-17
milestone: M8
---

## Summary

`docs/artifacts/remote-reads.md` (the request scheduler, last paragraph) and `docs/node/disks/roots.md` ("Served bases") give
the remote process one decoded block cache that every chain it serves shares (`remote.decoded_cache_mib`, 128 MiB): S3-FIFO
in at most 64 shards on cache lines of their own, aged every 60 s, a block no read touched for two ages let go. The setting
reached `BoundSettings` (`crates/runtime/remote/src/bound.rs`, the "decoded block cache" term of `MemoryBound`) and nothing
else. Every guest read of a ZFile layer fetched its frame and decoded the whole block again
(`ZFile::read_at` in `crates/runtime/layer-codec/src/zfile.rs`), so a guest reading a block sector by sector decoded it
once per sector.

## Restored from feat/align

This record was issue 0188 on feat/align (`d520c429`). The rebuild of feat/align onto main (`3d02b73`) dropped
the file, and another branch has since taken its number, so it is restored here as 0223. Only the record's opening
summary survived (it was cut in its last sentence, completed here from the title); the rest is rebuilt from the main
repair's findings and main's code.

What main carries (`a8188cb6`, branch `feat/vmtest`): the cache is built. `DecodedCache`
(`crates/runtime/remote/src/decoded.rs`) is composed in `crates/runtime/remote/src/compose.rs` unless
`remote.decoded_cache_mib` is 0. The main repair is fixing smaller faults on this branch: O(1) queue accounting under
the cache's write lock, a poisoned lock survived, a check of a block that counts no read, and frames already kept not
decoded again.

## Environment

Not recorded in the surviving text.

## Workload and method

Served reads of compressed layers (disk bases and images) under bursts of restores.

## Measurements

The record's own numbers did not survive the rebuild.

## Target

A block is decoded once while it is in the cache, whatever chain or device reads it.

## Analysis

As the summary says.

## Proposed next steps

- Finish the cache repairs listed above, with unit tests in `crates/runtime/remote/src/decoded.test.rs`.

## Acceptance criteria

- [ ] Repeated reads of one block decode it once while it is cached.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Design: `docs/artifacts/remote-reads.md` (the request scheduler), `docs/node/disks/roots.md` ("Served bases").
- Code: `crates/runtime/remote/src/decoded.rs`, `crates/runtime/remote/src/compose.rs`,
  `crates/runtime/layer-codec/src/zfile.rs`.
- Related: issue 0221.
