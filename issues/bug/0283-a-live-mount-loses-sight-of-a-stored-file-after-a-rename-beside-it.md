---
id: 283
title: "A live mount loses sight of a stored file, or of a directory's mode, after a rename"
type: bug
labels: [type/bug, area/node, priority/p1]
status: open
opened: 2026-12-30
milestone: none
---

## Summary

A file of a live mount that the store already has answers "no such file" after another file was moved out of its directory and the mount server forgot what it had read of the store. In a second sequence a directory that was renamed over an empty one, and then given a mode, shows another mode. Both concern whoever renames in a live mount.

## Environment

- Commit: `30802c9d` (`main`)
- Host: GitHub's Linux runner, no virtual machine
- Backend: none; the mount server over the tests' own store
- Guest: none

## Steps to reproduce

1. Run the property tests of `agentrun-mount-server` with twenty times the usual number of cases, as the nightly job does (`PROPTEST_CASES`).
2. Or give one of these two sequences to the test's program:
   - `a_volume_that_knows_little_of_the_store_behaves_as_a_plain_directory`: `Write(5, 0, [0])`, `Flush(true)`, `Rename(4, 0)`, `Forget`, `ReadAt(5, 0, 0)`. The store begins with `a` and `d/a`. The program writes `d/b`, sends it to the store, moves `d/a` over `a`, lets the server forget, and reads `d/b`
   - `a_volume_that_has_parts_of_its_files_behaves_as_a_plain_directory`: `Rename(0, 4)`, `MakeDir(0)`, `Rename(0, 2)`, `Flush(false)`, `Rename(3, 2)`, `State(2, 0)`. The directory `d` is renamed over the empty directory `c`, which was renamed itself, and gets the mode 0

`programs_that_work_beside_each_other_have_a_plain_directory_each` fails too, with a longer sequence.

## Expected behavior

The mount shows what a plain directory shows after the same calls.

## Actual behavior

The first sequence ends with `NoEnt` for `d/b`. After the second one, with everything sent and read back from the store, the directory `c` has another mode than 0.

## Logs and evidence

```
volume.test.rs:1869:43: called `Result::unwrap()` on an `Err` value: NoEnt
volume.test.rs:2023:5: after the store has it all
  left: {"c": (Dir, 511), "c/a": (File, 438), "d": (File, 438), "e": (File, 24)}
 right: {"c": (Dir, 208), "c/a": (File, 438), "d": (File, 438), "e": (File, 24)}
```

The nightly run of 2026-12-29 found them; the run of the day before, over an older tree, was green. The usual number of cases does not reach them.

## Analysis

Not looked into. Whether any byte is lost is not known: the test ends at the first wrong answer. In the first sequence the file was sent before it went out of sight, so its object should be in the store.

## Proposed next steps

Keep both sequences as tests of their own, then repair the rename.

## Acceptance criteria

- [ ] Both sequences are tests that run with every change.
- [ ] The property tests pass with twenty times the usual number of cases.
- [ ] It is known whether a file's bytes could be lost.

## References

- `crates/runtime/mount-server/src/volume.rs`, `crates/runtime/mount-server/src/volume.test.rs`
- `.github/workflows/night.yml`
