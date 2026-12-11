---
id: 135
title: "A Cloud Hypervisor VMM stock refills one VMM at a time while restores run, so a burst drains it and later creates spawn their own VMMs"
type: performance
labels: [type/performance, area/vmm, area/node, priority/p2]
status: open
opened: 2026-12-11
milestone: M8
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

- [ ] The behaviour the summary describes holds, with a unit or acceptance test that fails without the fix.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the latency and density work on restores and pools.
