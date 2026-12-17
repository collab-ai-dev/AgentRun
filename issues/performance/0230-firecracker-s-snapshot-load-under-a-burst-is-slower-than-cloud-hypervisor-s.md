---
id: 230
title: "Firecracker's snapshot load under a burst from a full stock is slower than Cloud Hypervisor's: 1,522 creates a second against sandbox-lab's 1,909"
type: performance
labels: [type/performance, area/vmm, priority/p2, needs/x86-kvm]
status: in-progress
opened: 2026-12-17
milestone: M8
---

## Summary

Queue `1211j` on the lab host (tree C: `50f1417e` with issues 0221 to 0226), levels at sandbox-lab
M-92's shape (a stock of 256, 256 creates 32 at a time, after 3 warm-up creates): Firecracker's snapshot level made
1,522 creates a second, against sandbox-lab's 1,909 on the same shape, and its snapshot load under the burst was
slower than Cloud Hypervisor's.

## Restored from feat/align

This record was issue 0195 on feat/align (`d520c429`). The rebuild of feat/align onto main (`3d02b73`) dropped
the file, and another branch has since taken its number, so it is restored here as 0230. Only the record's opening
line survived; its table and analysis did not, and the numbers above are the title's.

What main carries (`a8188cb6`, branch `feat/vmtest`): two later fixes on the same path are in main. A Firecracker API
call runs on its calling thread and a restore's calls before its guest runs share one connection (issue 0232), and the
memory read advice is `random` only in a crowded burst (issue 0231). Main's burst has not been measured at this shape
on the lab host since the rebuild.

## Environment

The x86_64 KVM acceptance host, queue `1211j`, tree C (`50f1417e` with issues 0221 to 0226).

## Workload and method

The levels at sandbox-lab M-92's shape: a stock of 256, then 256 snapshot creates 32 at a time after 3 warm-up creates.

## Measurements

| | Creates a second |
|---|---:|
| AgentRun, Firecracker | 1,522 |
| sandbox-lab, Firecracker (same shape) | 1,909 |

## Target

At least sandbox-lab's 1,909 creates a second on the same shape.

## Analysis

The record's analysis did not survive the rebuild. Issues 0231 and 0232 were found on the same path after it.

## Proposed next steps

- Measure main at the same shape on the lab host and split the snapshot load by its API calls.

## Acceptance criteria

- [ ] Firecracker's snapshot burst at M-92's shape reaches sandbox-lab's rate.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Related: issues 0180, 0224, 0231, 0232, 0235.
