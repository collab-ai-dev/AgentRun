---
id: 283
title: "A live mount loses sight of a stored file, or of a directory's mode, after a rename"
type: bug
labels: [type/bug, area/node, priority/p1]
status: closed
opened: 2026-12-30
closed: 2026-12-30
milestone: none
resolution: "fixed: what waits to be deleted hides nothing that stays, and no call takes a name that was only forgotten"
---

## Summary

A file of a live mount that the store already has answers "no such file" after another file was moved out of its directory and the mount server forgot what it had read of the store. In a second sequence a directory that was renamed over an empty one, and then given a mode, shows another mode. Both concern whoever renames in a live mount.

## Environment

- Commit: `30802c9d` (`main`)
- Host: GitHub's Linux runner, no virtual machine
- Backend: none; the mount server over the tests' own store
- Guest: none

## Steps to reproduce

1. Run the property tests of `agentrun-mount-server` with 5,120 cases each, as the nightly job does (`PROPTEST_CASES`). The usual number is 48.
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

Seven defects of their own, all in what the server knows of a directory while the store still has the keys that a rename or a removal gave up:

1. **A directory was taken for absent.** A look for a name read one page of what is below it. Where that page held only keys that wait to be deleted, the look answered that nothing is there, although files came after them.
2. **A new marker was deleted.** A directory that took the name of another kept that one's marker among what is to be deleted. The write-back stores markers first and deletes after that, so the mode of the new directory went, and an empty one was gone with it.
3. **An emptied directory went.** A directory of more pages than a look for a name waits for is not known to be empty when its last known entry goes, and it got no marker.
4. **A rename took the place of what was there.** A rename asks for both names first and then for all that is below the directory that moves. Where that took longer than five seconds and the volume was over its number of nodes, the new name could be forgotten meanwhile, and the rename went on as if it were free: a directory over a file, or over a directory with entries.
5. **A listing answered before it knew.** Where a listing names a directory only for keys that wait to be deleted, the server asks again whether something else is in it. It took the listing in first. Until the second answer the directory was absent for every other call, and the handles that an earlier server of the session had given for what is below it were dropped: a file that a program holds open went stale after a restart of the server.
6. **A marker was stored over one that was still to be read.** A directory that gets a new name before the server read its marker has its mode only under the old key. Another directory that took the old name stored its own marker there, and the first one then read the mode of the second.
7. **A new entry was made over one that was there.** `mkdir`, `symlink` and `create` ask whether the name is known and then make the entry, as a rename does in 4. Where the name was forgotten between the two, they took it as free: a second entry hid the stored one.

Bytes could be lost. In 1, 2, 3, 5 and 6 no object of a file is deleted, but in 1 and 5 a program that is told that its file is not there may write a new one over it. In 6 it is the mode and the owner that are lost, for good. In 4 and 7 the call itself succeeds where it has to fail, and what was there is hidden, written over or mixed with what moved. That needs a volume above 400,000 nodes and a wait of more than five seconds inside the call.

## Resolution

A look reads on until a key that stays, or the end. A directory that gets a marker takes the key back from what is to be deleted. A directory without a known entry gets a marker also where the server cannot tell whether that was the last one; the marker that the store has is read first, so no mode is lost. A call whose name was there before it waited, and is not there after it, has the client ask again. A listing is taken in after the second answer, and fails where that one fails. Before a marker is stored, what the object under its key still says of other directories is read and written to the journal.

## Acceptance criteria

- [x] Both sequences are tests that run with every change, and so are the other defects.
- [x] The property tests pass with 5,120 cases each, beginning with the sequences that failed.
- [x] It is known whether a file's bytes could be lost.

## References

- `crates/runtime/mount-server/src/volume.rs`, `crates/runtime/mount-server/src/volume.test.rs`
- `.github/workflows/night.yml`
