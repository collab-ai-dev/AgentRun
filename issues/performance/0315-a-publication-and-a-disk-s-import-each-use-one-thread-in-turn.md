---
id: 315
title: "A publication encodes and uploads in turn, and a served disk's import runs on one thread"
type: performance
labels: [type/performance, area/publication, area/node, priority/p3]
status: closed
opened: 2027-01-01
closed: 2027-01-01
milestone: none
resolution: "fixed in 13dbc2fe"
---

## Summary

Two background jobs do one thing at a time. A template's publication encodes an image, uploads it, and only then encodes the next. The import that lays a served disk out decodes and writes run after run on one thread, one disk after another.

## Motivation

A version is usable by the cell only after its last upload, so the time is the sum of the CPU's and the link's. Until a disk is laid out, each restore of its checkpoint opens a device.

## Current behavior

- A publication encodes the next image while a thread of its own uploads the one before (`beside`, `crates/runtime/node/src/entry/publish_template.rs`). Each object leaves the disk once it is stored, so no more than two encoded images lie there. The root is uploaded after all the others.
- The copies that lay a disk out or import one share their work among several threads (`copy_stretches`, `crates/runtime/node/src/subsystems/disk_import.rs`), each with an engine of its own over the file. The helpers are the ones that the decode of a template's image has (`crates/runtime/node/src/subsystems/shared_work.rs`).
- `settle_disks` (`crates/runtime/node/src/entry/disk_settle.rs`) takes one closure after another.

## Proposed solution

Upload each encoded image on a second thread, with at most two encoded images on the disk, and write the root only after every other upload succeeded. Give the import the helpers that the decode has: one engine for each thread over the same file, pieces that share no block, and the seal after all of them ended.

## Alternatives considered

- More threads for each job without a bound for the node: a burst of starts needs the CPUs.

## Acceptance criteria

- [x] While one image of a publication uploads, the next is encoded.
- [x] An upload that fails leaves no root and no files of the publication.
- [x] An import with helpers writes the same bytes as one without, for chains with holes, zero runs and unaligned layers.

## References

- `crates/runtime/cow/src/engine.rs`: engines attached to one file.
