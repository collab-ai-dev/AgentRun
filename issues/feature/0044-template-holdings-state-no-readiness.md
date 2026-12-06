---
id: 44
title: "Template holdings state no readiness: every flag a node reports is false"
type: feature
labels: [type/feature, area/node, area/control-plane, priority/p3]
status: closed
opened: 2026-12-06
closed: 2026-12-06
resolution: fixed in 7a7b5df
milestone: M7
---

## Summary

`docs/control-plane/facts.md` ("Template holdings") has a node report, for each registered template whose identity resolves,
a readiness byte: `head` 1, `encoded` 2, `realized` 4, `hot` 8, `flat_disk` 16, `flat_memory` 32, each flag computed on its
own. `GET .../distribution` counts the nodes holding each level and form from these holdings
(`docs/control-plane/templates.md`, "Distribution").

## Current behavior

- The node's template holdings read each template record and state its identity digest with a readiness byte of 0
  (`crates/runtime/node-api/src/facts/holdings.rs`). No flag is computed, so a cell counts no node holding any level or form.
- The facts each flag needs mostly exist now. The remote plane's objects and the realization index are in place. Since issue
  0040 a pushed checkpoint's head job fills and a held target is pulled. Since issue 0043 a hot entry is held in the ledger.
  The flat catalog knows the flat disks and memory images it holds.

## Proposed solution

Compute each flag from the facts that define it at each holdings read, and raise the holdings revision when a flag
changes. Keep the read cheap: the holdings are read on every fact stream tick.

## Acceptance criteria

- [x] A node reports `head`, `encoded` and `realized` for a template as the design defines them.
- [x] A node reports `hot` for a template distributed `hot` once every wanted hot entry of its startup checkpoints is held
      within the budget.
- [x] A node reports `flat_disk` and `flat_memory` only for templates the push names, over that target's startup
      checkpoints of the node's class.
- [x] `GET .../distribution` counts a node that holds a level.

## Resolution

- `7a7b5df`:
  - **The node:**
    - the engine reads a template's root as its images, their assembly, their told chains and whether each carries its
      bootstrap inline (`crates/runtime/node/src/entry/holding.rs`), and states `realized`, `encoded` and `head`;
    - hydration states, for each startup checkpoint laid out here, whether it is warmed at its level and whether its flat
      disk and flat memory are settled;
    - the holdings combine both with the push's startup checkpoints of the node's class, and compute the flags at most
      every 5 s; a root's shape is kept once every image's chain is told.
  - **The API server:** the distribution's answers name the nodes holding each level and settled form, from the
    holdings in the scheduler's view.
  - Tests: `holding.test.rs` (three roots: local, realized and encoded, inline bootstrap), `holdings.test.rs` (five:
    the revision, the root's flags, `hot`, the flat forms, the kept shape), `hydration.test.rs` (the startup holdings
    at full, below full and hot), `startups.test.rs`, and `resources.test.rs` (the distribution counts each node once
    per level and form).
- On the Lima VM with real Firecracker (`r2.startup.hot`, two nodes): the distribution named both nodes as `hot`
  holders, and the node that built the checkpoint as holding both flat forms. `r2.startup.distributed` passed.
- Readings, in `docs/decisions/open-questions-node.md` ("A template's holdings flags") and
  `docs/decisions/open-questions-control-plane.md` ("The holders a distribution answers"): a realized root holds its head,
  and a template with no warmed checkpoint of the node's class is not hot.

## References

- `docs/control-plane/facts.md` ("Template holdings")
- `docs/control-plane/templates.md` ("Distribution")
- Issue 0040, issue 0043
