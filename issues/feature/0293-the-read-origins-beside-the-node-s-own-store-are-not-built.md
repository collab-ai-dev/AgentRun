---
id: 293
title: "The read origins that the design lists beside the node's own store are not built"
type: feature
labels: [type/feature, area/node, priority/p2]
status: open
opened: 2026-12-31
milestone: none
---

## Summary

The design has two arrays of read origins, for disks and for memory, of four kinds: a directory of complete objects, a registry, an object store and a named peer. The node reads from its own durable origin and from the peers it is told of.

## Motivation

- A template whose layers are in a registry has to be copied to the store first.
- A second store cannot serve while the first is down.
- A node whose configured store changed serves its running guests from the new one after a restart. An object named by its content is the same there; one that its writer named may be another.

## Current behavior

- The node's file has no such arrays, and `SourceKind::Registry` has no source.
- `read_admission` is a field of a backing's record that every caller leaves empty.

## Proposed solution

First the admission: the sources of a backing are written into its record without their secrets, and a process that takes the backing back refuses where its configuration names none that matches. Then the arrays, with the directory and the object store; the registry after them. With several stores the first of the file leads and the next follows where it fails.

## Alternatives considered

Take the kinds that nobody asks for out of the design. The admission is worth having also with one store.

## Acceptance criteria

- [ ] It is decided which kinds the first release has, and the page names no other.
- [ ] A backing opened over one store and taken back with a file that names another is refused, and the text names both.

## References

- `docs/artifacts/remote-reads.md`, section "Origins"
- Related: issue 0241
