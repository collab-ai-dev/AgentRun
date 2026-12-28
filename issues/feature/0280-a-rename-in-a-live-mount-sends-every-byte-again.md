---
id: 280
title: "A rename in a live mount sends every byte of the file to the store again"
type: feature
labels: [type/feature, area/node, priority/p2]
status: closed
opened: 2026-12-28
closed: 2026-12-28
milestone: none
resolution: "fixed: the store copies what is renamed, and the names change before a byte moves"
---

## Summary

An object store has no rename. The mount server uploads a renamed file under its new key and then deletes the old object. A file that is not in the node's cache is fetched from the store first.

## Motivation

A build that moves a directory of results into its place pays twice for every byte of it: once down, once up. A directory that is larger than the cache cannot be moved at all.

## Current behavior

- The order is safe: the old object is deleted once the new one is stored, whatever fails in between.
- `RENAME` of a file that is not cached waits for its download.
- A file whose upload the store took without an answer is looked for before its name may change. If the store answers nothing at that moment either, and the guest renames the file before the next try, the object under the old key stays: the old name shows again beside the new one. No bytes are lost.

## Proposed solution

Copy in the store (`CopyObject`, `UploadPartCopy` above 5 GiB) under the condition of the source's tag, for a file that the store has as the guest sees it. Fall back to the upload where the store has no copy. Keep the key of an upload in doubt in the journal, and compare what it holds with the file before a delete.

## Alternatives considered

- A key that does not follow the name, with a table of names beside it: no other program could read the bucket.

## Acceptance criteria

- [x] A rename of an uncached file of 1 GiB moves no byte of it through the node.
- [x] A directory larger than the cache is moved.
- [x] A rename right after an upload in doubt leaves one name.

## References

- `docs/node/mounts.md`, section "The mount server".
- `crates/runtime/mount-server/src/volume.rs`, `Volume::rename`.
