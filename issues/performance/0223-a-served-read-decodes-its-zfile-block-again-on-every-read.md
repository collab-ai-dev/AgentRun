---
id: 223
title: "A served read of a compressed layer decoded its ZFile block again on every read: the remote process kept no decoded block cache"
type: performance
labels: [type/performance, area/remote, priority/p1]
status: closed
opened: 2026-12-11
milestone: M6
closed: 2026-12-17
resolution: fixed in 3d02b73 (the remote process's shared decoded block cache) and in 194f2b8 (the cache's accounting, lock recovery and check repaired; decode buffers reused across threads)
---

## Summary

`docs/artifacts/remote-reads.md` (the request scheduler, last paragraph) and `docs/node/disks/roots.md` ("Served bases") give
the remote process one decoded block cache that every chain it serves shares (`remote.decoded_cache_mib`, 128 MiB): S3-FIFO
in at most 64 shards on cache lines of their own, aged every 60 s, a block no read touched for two ages let go. The setting
reached `BoundSettings` (`crates/runtime/remote/src/bound.rs`, the "decoded block cache" term of `MemoryBound`) and nothing
else. Every guest read of a ZFile layer fetched its frame and decoded the whole block again
(`ZFile::read_at` in `crates/runtime/layer-codec/src/zfile.rs`), so a guest reading a block sector by sector decoded it
once per sector, and every device over the same chain decoded it again.

## Environment

The x86_64 KVM acceptance host, feat/align on `50f1417e`; served disk bases and image devices over ZFile layers.

## Workload and method

Served reads of compressed layers under bursts of restores of templates whose roots the node does not hold, read off the
cache's families (`agentrun_remote_decoded_cache_*`) and the ublk read steps (issue 0228).

## Measurements

The design's evidence for the cache's size (sandbox-lab, M-97 in `docs/provenance.md`): 20,000 random 4 KiB reads past a
128 MiB scan, four in flight, of a 768 MiB ext4 template, the second sandbox's same reads:

| Decoded cache | Read p50 | Hits | CPU a thousand reads |
|---|---:|---:|---:|
| 1 MiB | 38 µs | 1 % | 9.9 ms |
| 16 MiB | 37 µs | 19 % | 9.5 ms |
| 128 MiB (the design's) | 16 µs | 94 % | 4.7 ms |

With no cache every read pays the first row's decode, and a 4 KiB read of a block decodes the whole block.

## Target

A block is decoded once while the cache holds it, whatever chain, device or thread reads it.

## Analysis

The located cause on feat/align was the missing cache: no code built one from `remote.decoded_cache_mib`. Main carries it:
`DecodedCache` (`crates/runtime/remote/src/decoded.rs`), composed in `crates/runtime/remote/src/compose.rs` unless the setting
is 0, behind the layer codec's `DecodedBlocks` trait.

Main's cache had faults of its own, each fixed in 194f2b8:

- Under a shard's write lock each insert at capacity summed the small queue's bytes and each returning key walked the ghost
  list (both O(n)). The small queue's bytes are kept up to date, and the ghosts are a map with an order queue.
- The minute's ageing built a set of every kept key in every shard; it now retains in place and resets an emptied shard.
- A poisoned lock left the cache answering nothing for the rest of the process; the locks now recover.
- `contains` fell back to `get`, which counts a hit or a miss and credits the block; the trait's default now counts nothing,
  and the cache checks its entries under a shared lock.
- `copy_block` copied nothing from a kept block shorter than asked; it now refuses, so a read answers no stale bytes.

On the same path, the decode buffer pool (`crates/runtime/layer-codec/src/buffers.rs`) took and gave back buffers only in the
calling thread's shard, so a buffer freed on another thread was not reused and each decode allocated and zeroed a fresh
64 KiB frame; take and give back now walk the thread's shard first and then try the others.

## Proposed next steps

None in the code. The cache's hit rate and held bytes are read off `agentrun_remote_decoded_cache_*` in the lab runs of issue
0236.

## Acceptance criteria

- [x] Repeated reads of one block decode it once while it is cached, across devices of one chain.
- [x] A check of what the cache holds counts no read.
- [x] `cargo test -p agentrun-remote -p agentrun-layer-codec` (`decoded.test.rs`, `buffers.test.rs`) and
      `python3 scripts/verify.py` pass on the repair's build.
      Verified on main at b73f6bd: the workspace's tests on macOS and in an aarch64 Linux VM (root-only tests included), and
      every `verify.py` gate but cargo-deny, e2b-conformance, doc-commands and store-postgres.

## References

- Design: `docs/artifacts/remote-reads.md` (the request scheduler), `docs/node/disks/roots.md` ("Served bases"),
  `docs/operations/metrics.md` (the decoded cache's families), `docs/provenance.md` (M-97).
- Code: `crates/runtime/remote/src/decoded.rs`, `crates/runtime/remote/src/compose.rs`,
  `crates/runtime/layer-codec/src/zfile.rs`, `crates/runtime/layer-codec/src/decoded.rs`,
  `crates/runtime/layer-codec/src/buffers.rs`.
- Related: issue 0221.
- Found during the ublk read-path work on feat/align, where it was issue 0188; restored on 2026-12-17 under its new number.
