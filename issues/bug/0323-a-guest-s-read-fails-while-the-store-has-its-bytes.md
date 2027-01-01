---
id: 323
title: "A guest's read fails with an I/O error while the store still has its bytes"
type: bug
labels: [type/bug, area/remote, priority/p1]
status: closed
opened: 2027-01-01
closed: 2027-01-01
milestone: none
resolution: "What three warms do not serve goes to the read that may block, and the only source is asked again until the read's deadline, or until it brought the same damaged bytes twice. The new tests fail on the old code, and further.30-origin-in-trouble passed on both VMMs on 2027-01-01 with no failed read."
---

## Summary

Two rules of the remote process end a guest's read long before its deadline. A store that brings damaged bytes is asked once more and then held to have none, also where it is the only source. And a read of a layer that finds its warmed bytes unusable three times in a row fails, instead of going to the read that may block.

## Motivation

A guest that gets an I/O error remounts its file system read-only or loses a program, and nothing mends that afterwards. The store had the right bytes all the time.

## Current behavior

The scenario `further.30-origin-in-trouble` of 2027-01-01 on Firecracker damages one answer of the store every 100 ms for 5 s and slows others down. Guests read errors: 4 failed reads in one, 1 in another. The remote process's log has both reasons: "every source's bytes failed their format's check" and, at least 8 times, "the bytes a device read warmed went before it read them, each time", one of these while the store was only slow.

The second comes from `read_waiting`. It warms what the chain lacks and reads what is held. A frame that fails its check, or a page that left the page cache, declines the read; where the run beside it is not in the cache yet, the chain still lacks something, so the read warms again at once, and gives up after the third time within microseconds.

## Proposed solution

1. What three warms do not serve goes to the read that may block, as a read that lacks nothing already does. It withdraws damaged bytes and asks the sources again.
2. A broker's own source, for which nobody stands in, is asked again with the doubled wait that a source that cannot answer now gets. The same damaged bytes twice mean that its copy is damaged, and the read fails with the format's error. Other damaged bytes were damaged on their way, and it is asked on until the read's deadline.

## Alternatives considered

Asking a fixed number of times: a line that damages many answers fails the read all the same, and a damaged copy costs more requests than the two that prove it.

## Acceptance criteria

- [x] A test reads through a line that damages several answers in a row, as a guest's device does, and gets the right bytes; it fails without the change.
- [x] A copy that is damaged in the store itself still fails with its format's error after two requests.
- [x] `further.30-origin-in-trouble` passes on both VMMs.

## References

- `docs/artifacts/remote-reads.md`, "Bytes that fail their check"
- `docs/node/remote-process.md`, the threads of a device's read
- `crates/runtime/remote/src/chains.rs`, `read_waiting`
- `crates/runtime/remote-reads/src/recover.rs`, `Recovery`
