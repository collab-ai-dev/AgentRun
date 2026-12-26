---
id: 270
title: "The collector's configuration refuses to delete until a cell has observed under load"
type: feature
labels: [type/feature, area/control-plane, area/harness, priority/p1]
status: open
opened: 2026-12-26
milestone: none
---

## Summary

`collector.mode = "enforce"` is refused when the collector reads its file. Every origin therefore only grows: what no record reaches is found and counted, and stays.

## Motivation

An `enforce` round deletes what no node claims. A claim that a node fails to make is lost data there, and a counted read in `observe`. No cell has yet run `observe` for long under real load, so nothing says that no claim is missing.

## Current behavior

- `crates/control-plane/collector/src/config.rs` refuses the mode with the condition that lifts it.
- `dry_run` and `observe` run whole rounds. `GET /internal/v1/origins/{origin_id}/condemnations/{condemnation_id}` answers what a round took.
- The deletion itself is tested: `crates/control-plane/collector/tests/` and the acceptance scenario of a delayed collector's delete build the collector in `enforce` from its library.
- `scripts/managed-cell-acceptance.sh --collection` runs the shipped program, so its enforcing step does not run.

## Proposed solution

Run `observe` on the origin of a cell under real load, with starts from templates, archives, forks and handoffs, until every admitted node answered every round and `agentrun_condemned_object_touches_total` stayed 0 on each. Then lift the refusal.

## Alternatives considered

- To lift it now, since the scenarios pass: they read what they know of, and a missing claim is by its nature one that nobody thought of.
- A flag that overrides the refusal: it would be set by the reader who is in a hurry.

## Acceptance criteria

- [ ] An `observe` run under real load ended with no read of a condemned object, and its length and load are recorded.
- [ ] The configuration takes `enforce`.
- [ ] The row of `scripts/unported-steps.tsv` that names this issue is removed in the same change.

## References

- `docs/artifacts/collection.md`, Modes and rollout; `docs/operations/runbooks.md`, Enable collection on an origin.
