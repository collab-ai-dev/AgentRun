---
id: 322
title: "With its ruleset on, the remote process may not read the objects of the templates that the node file declares"
type: bug
labels: [type/bug, area/remote, area/security, priority/p2]
status: closed
opened: 2027-01-01
closed: 2027-01-01
milestone: none
resolution: "The ruleset of the remote process grants the directories of the manifests that the node file declares, for reading. In the live runs of 2027-01-01 after the change each node read these objects from there, and no log has a refusal."
---

## Summary

With `node.landlock` on, the remote process reads only beneath the directories that its ruleset grants. The objects of a template that the node file declares (`template.artifacts`) lie beside the template's manifest, in a directory that is often none of these. The process knows them as complete local objects, is refused each time it opens one, and reads the same bytes from the origin.

## Motivation

A node whose templates are on its own disk reads them over the network, and a node without an origin, or whose origin is away, fails the reads that it could have served from its disk.

## Current behavior

The remote process's log in the acceptance runs of 2027-01-01 has 18 lines "a read of a complete local object failed", each with `permission denied`. The reads went on from the origin, so no guest noticed.

## Proposed solution

The ruleset grants the directories of these manifests for reading.

## Alternatives considered

Linking the objects into the node's own store at its start: a template may be larger than the room that is left there, and the directory may be on another filesystem.

## Acceptance criteria

- [x] The ruleset of the remote process lets it read beside each manifest that the node file declares, and write nothing there.
- [x] A live run reads the objects from there, with no refusal in the log.

## References

- `docs/security/isolation.md`, "The rulesets of the node processes"
- `crates/runtime/daemon/src/restrict.rs`
