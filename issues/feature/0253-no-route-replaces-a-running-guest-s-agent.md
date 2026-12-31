---
id: 253
title: "No route replaces a running guest's agent: a new agent reaches a guest only with a tools release that a later boot pins"
type: feature
labels: [type/feature, area/guest, area/node, priority/p3]
status: open
opened: 2026-12-24
milestone: none
---

## Summary

A node cannot put a newer agent into a guest that runs. A fix of the agent therefore reaches a long-lived sandbox only when it boots again.

## Proposed solution

A control route that hands the new agent binary to the running one, an exec that keeps the sessions and the supervised commands, and a refusal when the wire major differs.

## Acceptance criteria

- [ ] A drill replaces the agent of a running guest: its sessions and supervised commands go on, and the new agent answers.
- [ ] An agent of another wire major is refused, and the running one goes on.

## References

- `scripts/managed-cell-acceptance.sh`, the section on a second tools release: a sandbox of before the release keeps the agent it was made with, over a restart of its node and a pause.
