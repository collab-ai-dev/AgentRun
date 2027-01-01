---
id: 284
title: "A tenant holds one sandbox more than its limit and margin in two seeds of the simulated store workload"
type: bug
labels: [type/bug, area/control-plane, priority/p3]
status: closed
opened: 2026-12-30
closed: 2027-01-01
milestone: none
resolution: "fixed in b477328e"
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

The control plane does what the design says; the simulator's check left out three cases, seen in the traces of the 14 seeds known to break (the two above and 12 of the nightly runs of 2026-12-30 and 2026-12-31):

1. 12 of the seeds: a node accepted a create and fell silent, the create went on to another node, and the first node came back with its sandbox. The control plane recognises that sandbox and kills it, within 0.1 to 0.5 s in the traces. No charge covers it until then.
2. Seed 20818395: the excess that the check had excused while a node was silent was forgotten at a short silence of another.
3. Seed 20818130: a reconcile counts the roster of a node heard within three beats, which is 15 s. The check took a roster of more than 5 s for one that was not counted.

The check now excuses each of the three for as long as it lasts, and no longer: a sandbox of case 1 is excused only until its kill is due.

## Proposed next steps

None.

## Acceptance criteria

- [x] It is known which admission is not covered by the margin: none of the product's; the check's bound left out three cases.
- [x] Both seeds pass, and so do the other 12. Every change runs three seeds, one for each case (`a_node_that_speaks_again_takes_no_tenant_past_its_quota`), which the check broke before. A sweep of 3,000 new seeds of the workload found none that breaks.

## References

- `crates/control-plane/sim/src/workload.rs`
- `.github/workflows/night.yml`
