---
id: 56
title: "The start's holes probe fails on every fresh node: the snapshots directory does not exist before the first capture"
type: bug
labels: [type/bug, area/node, area/publication, priority/p3]
status: closed
opened: 2026-12-08
closed: 2027-01-01
milestone: M8
resolution: "fixed in b78337f0"
---

## Summary

At its start, the control process says whether the rounds' filesystem shows holes page by page
(`RoundEncoder::report_holes`). It probes `<data_dir>/snapshots`, which the node's first capture
makes. On a node that has captured nothing yet, the probe cannot create its file and every start
warns. The operator never learns the filesystem's answer, which decides whether rounds beyond
the first extend the chain where a backend names no pages (issue 0007). Encoding is not affected:
it probes the directory of a file that exists. The fix is in the working tree (not committed).

## Environment

- Commit: `b6f9ce9` (feat/linuxvm)
- Host: x86_64 bare metal, Ubuntu 26.04, data directory on ext4 (`rw,relatime`)

## Steps to reproduce

1. Start a node on a new data directory.
2. Read its log.

## Expected behavior

`the rounds' filesystem shows holes page by page` (debug), or the info line that it does not.

## Actual behavior

```text
WARN agentrun_node::subsystems::rounds: the rounds' filesystem could not be probed for holes: a round extends its chain only where its backend names the pages it copied dir=<data>/system/snapshots error=cannot probe the holes of <data>/system/snapshots
```

The same ext4 filesystem shows holes page by page: a 16-page file with page 1 written reports
the single data run `[4096, 8192)` through `SEEK_DATA` and `SEEK_HOLE`.

## Logs and evidence

See above.

## Analysis

`report_holes` is called on `settings.snapshots_dir()` after the engine is built
(`crates/runtime/daemon/src/control.rs`). Captures make the directory with `create_dir_all`
(`crates/runtime/node/src/entry/capture.rs`). `shows_holes`
(`crates/runtime/publication/src/memory.rs`) creates its probe file in the directory, which fails
when the directory is missing.

Fix (working tree): the start probes the nearest existing ancestor of the directory
(`holes_probe_dir` in `crates/runtime/node/src/subsystems/rounds.rs`). That is the filesystem the
first capture will make the directory on, and the probe makes no directory. A unit test covers
both cases.

## Proposed next steps

1. Commit the fix.

## Acceptance criteria

- [x] A fresh node's start reports the filesystem's answer, not a warning.
      (2026-12-08, run 5: no node log of either backend's full run holds the warning)

## Review against sandbox-lab (2026-12-08)

Sandbox-lab has no start-up probe of holes; it reads `SEEK_DATA`/`SEEK_HOLE` of the file it uses
(`crates/vmm/firecracker/src/driver/rounds.rs:231-248`). Verdict: no counterpart; the fix (probe the nearest
existing ancestor, make no directory) is correct. Recommendation: commit.

## References

- `crates/runtime/node/src/subsystems/rounds.rs` (`RoundEncoder::report_holes`)
- `crates/runtime/publication/src/memory.rs` (`shows_holes`)
- Issue 0007
