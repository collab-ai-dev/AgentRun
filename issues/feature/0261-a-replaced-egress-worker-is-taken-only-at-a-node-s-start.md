---
id: 261
title: "A replaced egress worker executable is offered to the supervisor only when the node starts"
type: feature
labels: [type/feature, area/node, priority/p3]
status: closed
opened: 2026-12-24
milestone: none
closed: 2026-12-27
resolution: "fixed: the node looks at the installed executable each second and offers a replaced one; one that does not run is refused and logged"
---

## Summary

`agentrund` hands the installed worker executable to its egress supervisor once, at its start. A release that replaces the file reaches no new worker group before the control process restarts, and no log line says that a candidate was refused.

## What was built

The node looks at the installed executable each second. One that was replaced and stood still from one look to the
next is kept and offered as a candidate, with the settings and the address lists that the node started with. The
candidate takes over once as many of its workers are heard as there are spare groups. One that does not start, or is
not heard, is stopped and not tried again, and the log says so; the active version loses no place.

## Acceptance criteria

- [x] The step "failed egress candidate is rejected without replacing the active version" of the native egress drill is a check.
- [x] The row of `scripts/unported-steps.tsv` that names this issue is removed in the same change.

## References

- `r1.isolation.worker-versions` of the acceptance suite replaces the executable of a node with guests, by a broken one and
  by a good one.
- `scripts/egress-worker-lifecycle.sh`, `worker_refused_candidate`.
