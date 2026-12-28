# Open questions: disks and their versions

| Field | Value |
|---|---|
| Status | Register. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The gaps that scratch disks, cuts of running disks and disk versions met, with the reading each took |
| Owner area | decisions |
| Depends on | [decisions/open-questions.md](open-questions.md), [decisions/storage.md](storage.md), [node/mounts.md](../node/mounts.md) |

A part of [open-questions.md](open-questions.md). Each entry is a gap or a conflict that an implementation step met in this design; **Meanwhile** or **Reading taken** names what the implementation does until the owning page decides it.

## Found while charging the disks beside the root

### What a paused row is charged for its scratch disks

The design charged a paused row its scratch disks only where its checkpoint keeps them. A pause that drops them stays on its node all the
same, and its resume lays the disks again: a node that sold their room meanwhile could not resume it. **Reading taken**: a paused row keeps
the room of its scratch disks, whatever its checkpoint keeps. A row that leaves the node gives it back with everything else.

### Which scratch disks the API server knows

The API server asks placement for the root and for the scratch disks that the request declares. A template that a node resolves by a bare
name may declare scratch disks that the API server never sees. **Reading taken**: the node charges its row by the disks the start has,
and where they are more than the room it accepted for the create, it admits the difference against its free room or refuses the start.
