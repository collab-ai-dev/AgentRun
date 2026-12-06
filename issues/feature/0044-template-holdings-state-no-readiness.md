---
id: 44
title: "Template holdings state no readiness: every flag a node reports is false"
type: feature
labels: [type/feature, area/node, area/control-plane, priority/p3]
status: open
opened: 2026-12-06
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

- [ ] A node reports `head`, `encoded` and `realized` for a template as the design defines them.
- [ ] A node reports `hot` for a template distributed `hot` once every wanted hot entry of its startup checkpoints is held
      within the budget.
- [ ] A node reports `flat_disk` and `flat_memory` only for templates the push names, over that target's startup
      checkpoints of the node's class.
- [ ] `GET .../distribution` counts a node that holds a level.

## References

- `docs/control-plane/facts.md` ("Template holdings")
- `docs/control-plane/templates.md` ("Distribution")
- Issue 0040, issue 0043
