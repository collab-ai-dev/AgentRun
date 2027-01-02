---
id: 290
title: "A publication of a sandbox as a template version starts over when its node restarts"
type: feature
labels: [type/feature, area/node, area/control-plane, priority/p3]
status: closed
opened: 2026-12-31
closed: 2027-01-01
milestone: none
resolution: "fixed in 08293e55"
---

## Summary

The cut of the guest is journaled. The encode, the images and the uploads that follow live in one thread: a restart of the node ends them, and the caller asks again.

## Motivation

The second call stops the guest a second time, encodes again and sends every object again under other names. What the first sent stays in the store until the collection takes it.

## Current behavior

- `crates/runtime/node/src/entry/publish_template.rs` says so at its head: only the outcome is journaled.
- The copies of a checkpoint's publication are kept in a plan on disk, so that one goes on where it stopped; this one has no such plan.
- The encode needs each layer of the source version decoded on this node, and is refused where one is not.

## Proposed solution

A job with a row for each step (cut, layer, images, send, register), each step the same when it is run again under the operation's identity: the images' identifiers and times come from it. The send uses the plan of copies that a checkpoint's has. The layers are read through the reader that the served images use.

## Alternatives considered

Keep it: a restart during a publication is rare, and the caller learns of it. The cost is one more stop of the guest and orphans in the store.

## Acceptance criteria

- [x] A node killed at each step completes the publication after its start, with one stop of the guest and one copy of each object.
- [x] A sandbox whose root is served from devices is published.

## References

- `docs/artifacts/publication.md`
- Related: issue 0291
