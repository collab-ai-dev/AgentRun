---
id: 254
title: "A cell cannot choose the version of the egress adapter profile that its creates ask for"
type: feature
labels: [type/feature, area/control-plane, priority/p3]
status: open
opened: 2026-12-24
milestone: none
---

## Summary

A create that names no network asks its node for version 1 of the egress adapter profile, whatever the nodes serve. An operator can neither pin another version for such creates nor move a cell from one to the next.

There is one version of the profile today (`ADAPTER_PROFILE_VERSION`, `crates/common/domain/src/network.rs`), and a request that names another is refused. A key could only hold 1, so this waits for a second version.

## Proposed solution

A key of the API server's file that names the version, checked against what each node's report says it serves.

## Acceptance criteria

- [ ] The drills' step "the API server asks adapter profile N" runs for a version other than 1.
- [ ] The rows of `scripts/unported-steps.tsv` that name this issue are removed in the same change.

## References

- `scripts/unported-steps.tsv` and the `acc_unported` calls of the steps, which say what each lacks.
