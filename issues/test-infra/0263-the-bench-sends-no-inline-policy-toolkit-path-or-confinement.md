---
id: 263
title: "The bench cannot send an inline network policy, a toolkit mount with its path, or an export path"
type: test-infra
labels: [type/test-infra, area/harness, priority/p3]
status: closed
opened: 2026-12-24
milestone: none
closed: 2026-12-28
resolution: "fixed: --inline-policy, --toolkit-mounts ID:PATH:MODE, --export-path and --mounts build the public request"
---

## Summary

`agentrun-bench --paired-network` names the node's native network without a restriction, so no population pairs a policy of one allowed host with none. Its toolkit mounts are sent as `{name}`, which the API refuses: it takes `toolkit`, `path` and `mode`. It reads no `--export-path`.

## Proposed next steps

The three request shapes, built by the types of the public API.

## Acceptance criteria

- [x] The inline policy population of the e2b drill and the toolkit population of the cell drill run.
- [x] The rows of `scripts/unported-steps.tsv` that name this issue are removed in the same change.

## References

- `scripts/unported-steps.tsv` and the `acc_unported` calls of the steps, which say what each lacks.
