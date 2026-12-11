---
id: 123
title: "A Firecracker restore's agent handshake runs about 3 to 4.5 ms slow for a whole run of one startup checkpoint"
type: performance
labels: [type/performance, area/vmm, area/guest, area/publication, priority/p2]
status: closed
opened: 2026-12-11
milestone: M8
closed: 2026-12-11
resolution: "fixed in 2bdacc3 (the agent accepts only once a poll of its listener shows a connection waiting)"
---

## Summary

After the pool fixes of issue 0115, a Firecracker snapshot restore is still about 4.5 ms slower than sandbox-lab's in the same session (p50 13.8 against 9.31 ms). The difference is the agent's handshake. Within one run it sits in one mode for nearly every restore of the run's startup checkpoint: about 2.8 ms, which is sandbox-lab's level, or 2.9 to 4.5 ms slower.

## Environment

The x86_64 KVM acceptance host, branch `feat/kvm`, release build.

## Workload and method

The levels measure (`r1.measure.levels`) and the burst scenarios, with the node's phase metrics.

## Measurements

As the summary quotes them.

## Target

The budget the design sets for the path, or the native baseline the summary compares against.

## Analysis

Resolved: fixed in 2bdacc3 (the agent accepts only once a poll of its listener shows a connection waiting).

## Proposed next steps

None: fixed in 2bdacc3 (the agent accepts only once a poll of its listener shows a connection waiting).

## Acceptance criteria

- [x] Fixed in 2bdacc3 (the agent accepts only once a poll of its listener shows a connection waiting).

## References

- Found during the burst work on VMM lifecycle off the restore path.
- Related: issue 0115.
- Fix: `2bdacc3`.
