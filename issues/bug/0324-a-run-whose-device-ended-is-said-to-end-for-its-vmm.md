---
id: 324
title: A run whose device ended is recorded as the exit of its VMM
type: bug
labels: [type/bug, area/node, priority/p2]
status: closed
opened: 2027-01-02
closed: 2027-01-02
milestone: none
resolution: "a backing's own record says that it ended, and the run's end names it; three rounds of named.shared-device-failure passed on both VMMs"
---

## Summary

A guest's memory or disk device ends, and its run ends with `vmm_exited` in place of `backing_lost`, where the VMM exits before the next pass of the keepers.

## Steps to reproduce

1. Start two guests on Cloud Hypervisor that read one memory device (the scenario `named.shared-device-failure`).
2. Stop the device from outside the node.
3. Read why each run ended.

## Expected behavior

Each run ends with `backing_lost`, which tells its owner that the host lost the device and that the guest did nothing wrong.

## Actual behavior

In one of six runs on 2027-01-02 the two VMMs exited 0.75 s after the device's end ("VCPU error Error(14)", a bad address), before the keepers' next pass. Both runs ended with `vmm_exited`. The remote process had named the end of the device with its two members.

## Analysis

The keepers pass once a second, and a VMM whose guest reads memory that fails may exit sooner. The judge of the exit looked at the count of OOM kills alone. The node could ask whether a run's backing had ended, and nothing asked it; its answer also came from the backing's connection, which ends with a remote process whose devices the next one takes back.

## Proposed solution

The judge of an exit reads the records of the run's backings before the release takes them away. Where one says that the backing ended, the run ends with `backing_lost`.

## Acceptance criteria

- [x] A VMM that exits after its backing ended ends its run with `backing_lost`, and one whose backings serve on ends it with `vmm_exited`.
- [x] The same holds for a run that the control process adopted at a restart.
- [x] `named.shared-device-failure` passes three rounds on both VMMs.

## References

- `crates/runtime/node/src/entry/death.rs`, `Engine::handle_exit`
- `crates/runtime/node/src/subsystems/served.rs`, `ServedRuns::ended`
