---
id: 79
title: "The remote process opens no sparse chunk cache: a hot fill keeps nothing, and every served device's miss fetches from the origin again"
type: bug
labels: [type/bug, area/remote, area/node, priority/p1, needs/x86-kvm]
status: closed
opened: 2026-12-09
closed: 2027-01-01
milestone: M8
resolution: "fixed in 83d68409"
---

## Summary

The design reads every miss through the sparse chunk cache (`docs/artifacts/remote-reads.md`, The
sparse cache). It also has a `hot` node warm a startup checkpoint's first reads into that cache
(`docs/node/remote-process.md`, Hot data). `agentrun-remote-reads` builds the cache (`SparseCache`),
and the node file names its directory (`remote_block.sparse_cache_dir`). But the remote process never
opened it: `compose` (`crates/runtime/remote/src/compose.rs`) built its `FillSources` with
`cache: None`, so the device driver's brokers and the fills had none. The result:

- Every `hot` fill fetched its ranges and kept nothing (`held_bytes=0` in every hot fill's log).
- A served device read each miss from the origin, and the same ranges were fetched again and again.
  One 5.29 MB image layer was read about 600 times (about 90 MB) in one burst of 8 restores.

Two pieces the cache needs were missing as well:

- Nothing ever closed an entry the process opened. An open entry holds a shared lock, so an eviction
  could never take it.
- The disk guard had no step for sparse chunks, though the design lists them among refetchable bytes
  (`docs/node/disks/roots.md`, The disk guard).

## Environment

- Commit: `b6f9ce9` (feat/linuxvm) plus the working tree of issues 0073 and 0078
- Host: Intel Xeon Platinum 8582C, bare metal, KVM, kernel 7.0, ublk with user copy
- Backend: Firecracker v1.18.0-dev with its patch series, a two-node cell over a filesystem origin
  delayed 30 ms a read (a scratch patch, not committed); the kit's alpine root image (10 MiB)

## Steps to reproduce

1. Build a startup checkpoint on one node; restore it on the other, which does not hold its
   template's image decoded, so each restore maps the image from the node's shared image device.
2. Create 8 sandboxes at once and exec in each; count the origin's reads by object.

## Expected behavior

A chunk crosses once: a range fetched for one guest, or warmed by a hot fill, is read from the
sparse cache by every later read on the node.

## Actual behavior

The image's layer (`sha256:1b77f2ab…`, 5,291,008 bytes) was read from the origin in ranges again and
again, for as long as the guests ran (a scratch probe in the filesystem origin, one line a read):

| Burst of 8 (no image records) | Reads of the layer | Bytes | From first to last |
|---|---|---|---|
| Without the cache | 615 | 95,497,216 | 18.6 s |

A hot fill of the image's record fetched the whole layer before the burst (`fetched_bytes=5291008
held_bytes=0`). The playback of that record still read it from the origin, for 4.7 to 11.1 s.

## Logs and evidence

Usable time of the last guest of a burst of 8 restores, Firecracker, origin 30 ms away:

| Cell | Records (p50 create / usable) | No records (p50 create / usable) |
|---|---|---|
| Without the cache, three rounds | 5.1–11.5 s / 5.2–11.6 s | 8.2–16.2 s / 16.2–18.0 s |
| With this fix, three rounds | 428–530 ms / 458–550 ms | 504–921 ms / 564–974 ms |
| Image decoded on the restorer (no image device), one earlier round | — | 869 ms / 890 ms |

With the fix:

- The image's hot fill keeps what it fetched. Before the burst it fetched 5,259,264 bytes, and the
  cache already held 31,744 of them.
- The record's playback reads the image from the cache in 44–80 ms. Before the fix it took 4.7–11.1
  s.

The rounds of each cell, the scenario and its limits are in issue 0073 ("Criterion 5").
## Analysis

Fixed in the working tree (not committed):

- `compose` opens the cache at `Composition::sparse_cache_dir` (`open_sparse_cache`). One that cannot
  be opened is logged and left out: every read still answers from its other classes. The daemon
  resolves the directory (`agentrun_daemon::remote::sparse_cache_dir`): `remote_block.sparse_cache_dir`,
  else `remote_memory.sparse_cache_dir`, which shares it, else `<system_dir>/sparse-chunks`.
- A broker holds the cache entry of each object it reads (`ChunkStore::hold`) and lets every one go
  when it is dropped. The last holder closes the entry (`SparseCache` counts holders), as in
  sandbox-lab, where the last broker to close an object releases its entry.
- The disk guard's step for sparse chunks (`Engine::guard_sparse`) runs after the flat memory images
  and before the hydration store's ordinary objects, the design's order. It calls
  `agentrun_remote_reads::evict_oldest`, which takes the least recently stamped entries no reader
  holds until the filesystem is back toward `capacity.disk.evict_to`.

Tests: `the_last_holder_to_let_an_entry_go_closes_it`,
`the_oldest_entries_no_reader_holds_are_evicted_until_enough_is_freed`,
`a_dropped_broker_lets_go_of_the_cache_entries_it_read`,
`the_disk_guard_evicts_the_sparse_chunks_no_reader_holds`,
`the_sparse_cache_directory_is_the_block_plane_s_then_the_memory_plane_s`.

**Reading taken.** sandbox-lab also sweeps the sparse cache to a standing budget (a tenth of its
filesystem, capped) outside disk pressure. AgentRun's design bounds the cache by the disk guard's
watermarks alone ("the disk guard's watermarks bound the cache"). The fix follows AgentRun's design.
A standing budget is a density choice left to the design.

**On the x86_64 host** (the working tree, not the scratch copy):

- **Unit tests.** `cargo test -p agentrun-remote-reads -p agentrun-remote -p agentrun-node
  -p agentrun-daemon` passes on Linux.
- **Acceptance.** `r2.startup.*`, `r2.hydration.running` and `r2.discovery.peer` run under the
  acceptance lock, one thread. They pass 6 of 6 on Firecracker and 6 of 6 on Cloud Hypervisor.
  - Logs: `/data/nvme1/ar/agents/sparse-cache/acc-{fc,ch}.log`, and the node logs under
    `/data/nvme1/ar/sc/{fc,ch}/acceptance-logs`.
  - A first attempt from `/data/nvme1/ar/agents/sparse-cache/{fc,ch}` failed every scenario at its
    node file's check, before any node ran: "a per-VM socket path under it takes up to 110 bytes;
    sun_path holds 107". The directory was too long; the passing run used a shorter one.

