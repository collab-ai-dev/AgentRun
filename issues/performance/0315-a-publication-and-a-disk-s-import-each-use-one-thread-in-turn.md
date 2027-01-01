---
id: 315
title: "A publication encodes and uploads in turn, and a served disk's import runs on one thread"
type: performance
labels: [type/performance, area/publication, area/node, priority/p3]
status: open
opened: 2027-01-01
milestone: none
---

## Summary

Two background jobs do one thing at a time. A template's publication encodes an image, uploads it, and only then encodes the next. The import that lays a served disk out decodes and writes run after run on one thread, one disk after another.

## Motivation

A version is usable by the cell only after its last upload, so the time is the sum of the CPU's and the link's. Until a disk is laid out, each restore of its checkpoint opens a device.

## Current behavior

- `crates/runtime/node/src/entry/publish_template.rs` calls `uploads.put` after each `encode`, on one thread.
- `write_disk` (`crates/runtime/node/src/subsystems/disk_import.rs`) copies the runs of a chain in steps of 1 MiB through one engine.
- `settle_disks` (`crates/runtime/node/src/entry/disk_settle.rs`) takes one closure after another.
- The decode of a template's image has worked with several threads since the start-up work, with helpers shared by the whole node (`crates/runtime/node/src/entry/decoded.rs`).

## Proposed solution

Upload each encoded image on a second thread, with at most two encoded images on the disk, and write the root only after every other upload succeeded. Give the import the helpers that the decode has: one engine for each thread over the same file, pieces that share no block, and the seal after all of them ended.

## Alternatives considered

- More threads for each job without a bound for the node: a burst of starts needs the CPUs.

## Acceptance criteria

- [ ] A publication of several changed images takes about the longer of its encode and its upload.
- [ ] An upload that fails leaves no root and no files of the publication.
- [ ] An import with helpers writes the same bytes as one without, for chains with holes, zero runs and unaligned layers.

## References

- `crates/runtime/cow/src/engine.rs`: engines attached to one file.
