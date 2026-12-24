---
id: 264
title: "The origin bench refuses eleven options of its populations: a node's answers name no VMM, image or data directory"
type: test-infra
labels: [type/test-infra, area/harness, area/remote, priority/p3]
status: open
opened: 2026-12-24
milestone: none
---

## Summary

`scripts/origin-populations.sh` keeps the options of cold captures, of three outage inspections and of registered templates; the bench refuses them, because a sandbox's record names neither its VMM, its cgroup leaf, its memory image nor its data directory, and a population runs no control store. The two prefault bounds, the user copy, the command batch, the node's memory size and the memory backend of the cycler are no settings of the remote process or the node.

## Proposed next steps

For each option: the field or the setting it reads, or its removal from the script.

## Acceptance criteria

- [ ] No row of `scripts/unported-steps.tsv` for the script names this issue.
- [ ] The rows of `scripts/unported-steps.tsv` that name this issue are removed in the same change.

## References

- `scripts/unported-steps.tsv` and the `acc_unported` calls of the steps, which say what each lacks.
