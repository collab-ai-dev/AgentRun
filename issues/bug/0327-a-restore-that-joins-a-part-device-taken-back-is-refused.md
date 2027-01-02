---
id: 327
title: "After a restart of the remote process a restore that joins a part's memory device is refused"
type: bug
labels: [type/bug, area/remote, area/node, priority/p1]
status: closed
opened: 2027-01-02
closed: 2027-01-02
milestone: none
resolution: "a device taken back keeps the map of its chain's part and the copies that its founder read under"
---

## Summary

A restore whose memory is the remote part of a chain over a local base maps the part's device by a descriptor that the remote process writes beside the backing's records. The process writes it from the map it made as it opened the chain. A process that takes the device back from a gone one opens the chain again and drops the map, so every backing that joins the device later has no descriptor, and the node refuses it.

## Steps to reproduce

`further.05-hydration` on Cloud Hypervisor (seen once, 2027-01-02): a guest restored over served memory, the remote process killed and started again, the control process restarted, then a pause and a resume while the part's device still stands. Whether the resume joins that device is a matter of time.

## Expected behavior

The resume joins the device and maps it.

## Actual behavior

`503 artifact_unavailable`. The node's log: "the remote process refused a memory backing's open: a part's device presents no descriptor". So do all other restores and forks of the chain's part on that node, until the device goes with its last user and its idle time.

## Analysis

- `SharedDevices::take_back` (`crates/runtime/remote/src/driver/instances.rs`) presents the device with no map, and the opening of its chain in `driver/mod.rs` leaves the map out of what it hands on.
- Backings that used the device before the restart keep the descriptor they were given, so their guests go on.
- The same step forgot the copies that the device's founder read under. A device that nobody uses is not to be joined by an open that names other copies, because the founder's may be deleted; one that was taken back was joined all the same.

## Acceptance criteria

- [x] A backing that joins a part's device after it was taken back is given the map its founder was given.
- [x] An open that names other copies founds a device of its own where the one taken back is used by nobody.
- [x] `further.05-hydration` passes on both VMMs, several times each: three times each on 2027-01-02.

## References

- `docs/node/ublk-devices.md`, `docs/node/remote-process.md`.
