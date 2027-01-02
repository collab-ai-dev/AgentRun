---
id: 314
title: "Each restore over a memory part derives the same run table again"
type: performance
labels: [type/performance, area/node, priority/p3]
status: closed
opened: 2027-01-01
closed: 2027-01-01
milestone: none
resolution: "measured in d4346b28"
---

## Summary

A guest that is restored over a filled part or a part's device gets a table of the runs to map. The table depends on sealed files alone, yet every restore of a checkpoint derived it anew, block by block. Since then the control process keeps the tables that it derived, and a burst derives one.

## Motivation

A burst of restores of one checkpoint computes one answer once for each guest, on the threads that start the guests. Evidence (sandbox-lab): the same step cost 20 to 28 ms at the mean in a burst of 1,000 restores while each worked out its base's data anew, and 1.4 to 3.4 ms once that was kept for the file.

## Current behavior

- `write_run_table` (`crates/runtime/node/src/subsystems/local.rs`) has the table of `RunTables` (`crates/runtime/node/src/subsystems/run_tables.rs`), by the place of each layer's pages, and writes it into each VM's directory. The first restore derives it, and those beside it wait for that one.
- `spans_of` (`crates/runtime/node/src/subsystems/runs.rs`) asks the layers for the owner of each block of the memory, one block after another.
- The step alone, for a guest of 1 GiB with a run of four pages in every 128 of each layer, in a release build on the KVM test host (`the_run_table_of_a_guest_of_one_gib`, an ignored test of `run_tables.test.rs`), the mean of 32:

  | Layers | Table | Derived | Found | Written into the VM's directory |
  |---|---|---|---|---|
  | 1 | 64 KiB | 0.65 ms | 1.5 µs | 0.49 ms |
  | 2 | 128 KiB | 1.25 ms | 1.6 µs | 0.71 ms |
  | 3 | 192 KiB | 1.84 ms | 1.6 µs | 0.69 ms |
  | 4 | 256 KiB | 2.24 ms | 1.5 µs | 1.09 ms |

  A restore that finds its table spends the write alone: a third to a half of the step as it was. The guests of a burst write beside one another, each on its own start's thread, so one sealed file linked into each directory would save no more than that.

## Proposed solution

Keep the tables that the control process derived, by the place of each layer's pages. Where the write of the table into each VM's directory counts, link one sealed file instead: by the figures above it does not.

## Alternatives considered

- Deriving faster, by whole words of the owner maps: it helps a single restore too, and is worth doing where no table can be kept.

## Acceptance criteria

- [x] A burst of restores of one checkpoint derives its table once.
- [x] A table is never used over another form of the part than the one it was made for, shown by a test.
- [x] The step's time before and after, for a guest of 1 GiB or more.

## References

- `crates/runtime/node/src/subsystems/runs.rs`.
