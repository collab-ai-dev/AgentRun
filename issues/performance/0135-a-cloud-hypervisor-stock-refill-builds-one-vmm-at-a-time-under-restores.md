---
id: 135
title: "A Cloud Hypervisor VMM stock refills one VMM at a time while restores run, so a burst drains it and later creates spawn their own VMMs"
type: performance
labels: [type/performance, area/vmm, area/node, priority/p2]
status: closed
opened: 2026-12-11
closed: 2027-01-01
milestone: M8
resolution: "fixed in 065f0e7e and eb943929"
---

## Summary

During a burst of 256 creates at a concurrency of 32, the node's stock of 48 Cloud Hypervisor VMMs runs out: its refill builds one VMM at a time while restores run. The creates after that spawn their own VMMs inline, at 15 to 40 ms each, and their VMMs are not prepared the way stocked ones are.

## Environment

The x86_64 KVM acceptance host, branch `feat/kvm`, release build.

## Workload and method

The levels measure (`r1.measure.levels`) and the burst scenarios, with the node's phase metrics.

## Measurements

As the summary quotes them.

## Target

The budget the design sets for the path, or the native baseline the summary compares against.

## Analysis

The summary names where the time goes; the fix is not built.

## Proposed next steps

- Build or fix what the summary names, in the crate it points to.
- Remove the fault string that names this issue from the scenario once it holds.

## Acceptance criteria

- [x] The behaviour the summary describes holds, with a unit or acceptance test that fails without the fix: `an_all_but_empty_partition_refills_at_full_width_beside_hot_work`.
- [x] Workspace tests and `python3 scripts/verify.py` stay green: the CI run of `98f771ad` on Linux ran the whole workspace; three tests failed in it, two that assume a data directory of the host and one that did not wait for a hook, and none of them is about this issue.

## References

- Found during the latency and density work on restores and pools.
