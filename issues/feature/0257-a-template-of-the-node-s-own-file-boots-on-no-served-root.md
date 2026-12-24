---
id: 257
title: "A template of the node's own file boots over decoded images only, never on a served root"
type: feature
labels: [type/feature, area/node, area/remote, priority/p2]
status: open
opened: 2026-12-24
milestone: none
---

## Summary

The node reads `remote_block.serve_held_images` nowhere. A template that its own file declares starts as a delta over a decoded image, so a standalone node never opens a root backing for a boot. The drills of the served root run on registered templates only.

## Proposed solution

The choice of the root backing for a declared template by the same rule as for a registered one, or the removal of the setting.

## Acceptance criteria

- [ ] The three root steps of `scripts/cloudhv-acceptance.sh --served-root` and the boot of `scripts/capture-trim-acceptance.sh --served` run.
- [ ] The rows of `scripts/unported-steps.tsv` that name this issue are removed in the same change.

## References

- `scripts/unported-steps.tsv` and the `acc_unported` calls of the steps, which say what each lacks.
