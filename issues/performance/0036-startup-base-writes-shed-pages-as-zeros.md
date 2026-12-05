---
id: 36
title: "A startup build's base writes the pages its shed gave back as zeros: the shed shrinks its data, not its file"
type: performance
labels: [type/performance, area/node, area/vmm, priority/p2, needs/real-kernel]
status: closed
opened: 2026-12-06
closed: 2026-12-06
milestone: M7
---

## Summary

A startup build that names reclaim steps sheds the guest's free pages before its capture, and the
checkpoint's memory holds half the data. The base file on the build node still allocates the same
blocks: the VMM writes every page the shed gave back as zeros.

## Environment

- `feat/flat` at `d026820`.
- Lima VM `agentrun` (`vz`, aarch64, nested KVM on an Apple M3; Linux 7.0.0-44-generic), Firecracker
  v1.18.0-dev with the series, the kit's guest kernel 6.18.48; `snapshot.mode` the default
  (`soft-dirty`), so a booted guest tracks its dirty pages from boot.

## Steps to reproduce

Run `r1.startup.shed` on real Firecracker. It builds the template's startup checkpoint (512 MiB) on
two nodes after the guest wrote 64 MiB to its disk; one names the steps `drop_caches` and
`compact_memory`, the other none. Compare each base (`snapshots/<id>/memory.diff`) by its pages of
data and by its allocated blocks.

## Expected behavior

The base of the build that shed holds fewer blocks, since a page the guest gave back holds nothing.

## Actual behavior

| Build | Pages of data | Allocated |
|---|---|---|
| No steps | 27,946 (109 MiB) | 120,086,528 bytes |
| `drop_caches`, `compact_memory`, then the shed (`took_ms=208`) | 13,099 (51 MiB) | 119,967,744 bytes |

## Analysis

The build's capture is an image: a Diff of every page written since boot into a new file of the
image's length. A booted guest tracks its dirty pages from boot (`track_dirty_pages` follows
`snapshot.mode = soft-dirty`), so the set the VMM writes is KVM's dirty log plus the VMM's device
record. The shed's hinting discards each hinted range (`MADV_DONTNEED` on anonymous memory), but
neither record forgets a page, and a discarded page reads as zero. So the VMM writes about 66 MB of
zeros into a file whose holes would read the same.

Cloud Hypervisor is not affected: its capture of a booted guest takes only the pages present or
swapped (`PAGEMAP_SCAN`), and a page the guest gave back is neither. The published chain is not
affected either: its encode stores a zero page as given back, with no data.
The build node's own base is affected. It is the file every restore of the template on that node
maps, so the zeros cost disk there, and a restore maps them from the file (page cache) where a hole
of 2 MiB or more would be anonymous memory.

## Proposed solution

Firecracker patch `0034-vmm-a-diff-snapshot-into-a-new-memory-file-leaves-ze.patch`:
`PUT /snapshot/create` takes `mem_file_skip_zero`. The VMM then reads each page it would write, up
to its first byte that is not zero, and leaves a page that reads as zero a hole. The driver asks for
it only for an image (a new file of holes), never for a diff or a layer, whose hole means the page
beneath.

## Alternatives considered

- Intersect the dirty set with `mincore`: no read of each page, but a page swapped out reads as not
  resident and would be lost.
- Punch the zero pages after the capture, in the node: reads the base back from disk (it was
  written `O_DIRECT`), and works only after the whole file is written.
- Leave it to the publication's encode: it already stores no zero page, but the build node keeps
  its own base.

## Measured with the patch (2026-12-06)

The series' tests pass on the Lima VM (`upstream.py test firecracker`: 32 selections, among them
`vmm vstate::zero_pages::`, 5 tests). The kit's Firecracker rebuilt from the series, then
`r1.startup.shed`, which now also checks that each base allocates no more than its data and 1 MiB:

```text
a startup build with steps [] holds 27938 pages of data (109 MiB) in 109 MiB allocated
a startup build with steps ["drop_caches", "compact_memory"] holds 13683 pages of data (53 MiB) in 53 MiB allocated
r1.startup.shed pass 28.14
```

The shed build's base fell from about 120 MB allocated to 53 MiB; the build without steps lost its
6 MB of zeros too.

## Acceptance criteria

- [x] A Firecracker image capture leaves each page that reads as zero a hole; a diff and a layer
      still write every page they name (the series' tests and the driver's).
- [x] On real Firecracker, the shed build's base allocates about its data (51 MiB), not 120 MB, and
      R1 passes over such bases.

## Resolution

Firecracker patch 0034 and the driver's `mem_file_skip_zero` for an image. On the Lima VM, with the
kit's Firecracker rebuilt from the series, the whole R1 and R2 suites (run `d62`) pass: every
scenario that runs there passes, `r1.startup.shed` among them (29.97 s), and the shed build's base
allocates its 53 MiB of data. The others stay `needs-linux`, `needs-host` or `sim-only` as before.

## References

- `upstream/firecracker/src/vmm/src/vstate/zero_pages.rs`, `crates/vmm/firecracker/src/capture.rs`
- `docs/node/memory/README.md` ("Memory forms of a checkpoint"), `docs/vmm/firecracker.md` ("Diff
  snapshot into a layer"), `docs/decisions/open-questions-node.md` ("The backend's shed")
- Issue 0011
