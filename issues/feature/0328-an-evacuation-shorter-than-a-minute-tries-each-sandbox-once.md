---
id: 328
title: "An evacuation shorter than a minute tries each sandbox once"
type: feature
labels: [type/feature, area/control-plane, priority/p3]
status: closed
opened: 2027-01-02
closed: 2027-01-02
milestone: none
resolution: "A retry waits at most half of the time that was left, 5 s at least, and has a key of its own. Three unit tests, which fail with the old pause or the old key; r3.evacuation passes on the simulated backend."
---

## Summary

A sandbox whose migration finds no target waits 60 s before an evacuation tries it again. An evacuation with a deadline within those 60 s ends without a second try, whatever room became free meanwhile. So does the last minute of a longer one.

## Motivation

An operator who has a minute to empty a host gets one look at the cell for each sandbox. A start that ends a second later, or a node that joins, does not help.

## Current behavior

- `RETRY_MS` (`crates/control-plane/admin/src/master/evacuation.rs`) is 60 s for the first wait and doubles up to 600 s. The deadline is not in it.
- The key of each start holds the minute of the admin worker's clock (`OperationId::evacuation_key`). A second try in the same minute has the key of the first and is answered with the migration that failed.
- Seen on 2027-01-02 in `r3.evacuation`, whose nodes sold disk for one sandbox each: one try, then 30 s of rounds that start nothing, then `incomplete`.

## Proposed solution

- A sandbox waits for half of the time that is left where that is less than its pause, and for no less than some seconds. An evacuation of hours has a few tries more in its last minutes, and a short one has several.
- The key names the try and not the minute, so that one asked for again without an answer stays the same and a later one is another. A holder that takes the tenure over reads the tries from the failed migrations of the sandbox, or begins with a key of its own fence.

## Alternatives considered

- A shorter pause for all: a full cell would be asked for every sandbox of a node many times a minute, and each try writes an operation.

## Acceptance criteria

- [x] An evacuation of 30 s whose first try finds no room moves the sandbox once room is there.
- [x] An evacuation of an hour makes no more tries than now before its last twenty minutes, in which a pause of 600 s is more than half of what is left.
- [x] A start without an answer is asked for again under its own key, also by the next holder of the tenure.

## References

- `docs/control-plane/workers.md`, `docs/decisions/open-questions-control-plane.md`
