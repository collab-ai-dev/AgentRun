---
id: 284
title: "A tenant holds one sandbox more than its limit and margin in two seeds of the simulated store workload"
type: bug
labels: [type/bug, area/control-plane, priority/p3]
status: open
opened: 2026-12-30
milestone: none
---

## Summary

In two of a thousand new seeds of the simulator's store workload a tenant holds 49 sandboxes on live nodes, where its limit of 40 and the margin of 8 allow 48.

## Environment

- Commit: `30802c9d` (`main`)
- Host: GitHub's Linux runner
- Backend: simulated
- Guest: none

## Steps to reproduce

```sh
agentrun-sim --workload store-workload --seed 20816744 --sparse-checks
agentrun-sim --workload store-workload --seed 20816822 --sparse-checks
```

## Expected behavior

No tenant holds more than its limit and the margin.

## Actual behavior

One sandbox more, at 50 s and at 36 s of the simulated time. Two more runs of each seed answered the same.

## Logs and evidence

```
"kind": "quota", "detail": "tenant j4df2vlq holds 49 sandboxes on live nodes (0 no reconcile could count, 0 more than its bound since the last one counted them) over its limit 40 plus margin 8"
```

The nightly job's artifact `seeds` has a page with the trace of each seed.

## Analysis

Not looked into. Either the margin does not cover every way in which replicas admit beside each other, or the simulator's bound leaves one of them out.

## Proposed next steps

Follow the tenant's charges in the trace of one seed up to the 49th sandbox.

## Acceptance criteria

- [ ] It is known which admission is not covered by the margin.
- [ ] Both seeds pass, and they are in the list of seeds that every change runs.

## References

- `crates/control-plane/sim/src/workload.rs`
- `.github/workflows/night.yml`
