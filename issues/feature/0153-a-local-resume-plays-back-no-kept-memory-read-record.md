---
id: 153
title: "A local resume of a device-served guest's checkpoint plays back the served chain's old prefetch, not the read record its capture kept; a shared device's member keeps no record of its own"
type: feature
labels: [type/feature, area/guest, area/publication, area/node, priority/p3]
status: closed
opened: 2026-12-11
closed: 2027-01-01
milestone: M8
resolution: "fixed in 2474809a"
---

## Summary

Since issue 0096, a capture over a memory device keeps the device's read record in its hold, and a publication writes it as the chain's prefetch list. Two parts of 0096's proposal are still open: - A local resume or fork of the checkpoint, on the node that captured it, does not play the kept record back. It opens the served chain with that chain's own prefetch, which is the template's first start. - A shared memory device keeps one record, the founder's. A member's capture keeps the founder's record, not its own guest's.

## Motivation

The design describes the capability and a scenario or a release depends on it; without it the node or cell behaves as the title says.

## Current behavior

- A resume or a fork on the node that captured the checkpoint names the record of its hold to the remote process, which plays it back in place of the chain's order.
- A member of a shared memory device keeps the recorded order that the device plays back, where it plays one. Its own reads cannot be recorded: what the device read for the founder is in the page cache, and no read of a later member reaches the device for it.

## Proposed solution

Build the missing parts the summary lists, each with unit tests, and run the scenario that names this issue on a real backend.

## Alternatives considered

None.

## Acceptance criteria

- [x] A local resume plays back what its own run read first: `a_local_resume_over_a_memory_device_plays_back_what_its_own_run_read_first`, `the_first_reads_that_the_spec_names_stand_in_for_the_chain_s`.
- [x] The tests of the crates that changed and their lints stay green.

## References

- Found during the node disk, capture and memory work.
- Related: issue 0096.
