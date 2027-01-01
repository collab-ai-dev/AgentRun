---
id: 271
title: "A node starts on a filesystem without FS_IOC_FIEMAP and loses a sandbox at its pause"
type: bug
labels: [type/bug, area/node, platform/x86_64, priority/p2]
status: closed
opened: 2026-12-27
closed: 2027-01-01
milestone: none
resolution: "fixed in d59a4c61"
---

## Summary

The design has a node probe the filesystem of each data directory and refuse to start on one that cannot hold its delta roots. No such probe is in the code. A node whose data directory is on a tmpfs starts and serves creates; a node-local pause then fails at its seal, and the sandbox's run ends.

## Environment

- Commit: `047519c2`
- Host: Linux in a virtual machine on an AMD processor, nested KVM
- Backend: Firecracker 1.18.0
- Data directory: tmpfs; `local_cow.allocate_ahead_kib` at its default of 32

## Steps to reproduce

1. Start a node whose data directory is on a tmpfs.
2. Create a sandbox from a startup checkpoint.
3. Pause it with `{"retention": "node_local"}`.

## Expected behavior

The node refuses to start and names the directory and what its filesystem lacks.

## Actual behavior

The pause answers `503 artifact_unavailable`, marked retryable, and the sandbox is gone: a retry cannot succeed.

## Logs and evidence

```text
ERROR agentrun_node::entry::pause: a pause's seal failed; the run ends error=the start assembly failed to retain a capture's disks
1: 0: the disk import failed to open a memory writer
1: 0: a kernel call of the block bindings failed
1: FS_IOC_FIEMAP failed
2: Os { code: 95, kind: Unsupported, message: "Operation not supported" }
```

The same scenario passes with the same data directory on ext4.

## Analysis

`written_blocks` of `crates/runtime/cow/src/file.rs` reads the allocation of a writer that allocates ahead with `FS_IOC_FIEMAP`, which tmpfs refuses. `direct::open` of `crates/runtime/cow/src/engine.rs` speaks of "the node's probe" of the direct I/O alignment; nothing in the workspace probes it.

Production names ext4 for each data directory, so this concerns a wrongly prepared host. The conformance suites of the E2B SDKs paused and resumed sandboxes on the same tmpfs without a failure; why those pauses did not meet the call was not looked into.

## Proposed next steps

- Probe each data directory before the first writer is made: the fragment size, direct I/O and its alignment, `SEEK_DATA` and `SEEK_HOLE`, a punched hole, a hard link, and with allocate-ahead the rebuild of an extent that was allocated and never written.
- Give a pause whose seal failed for good an answer that is not marked retryable.

## Acceptance criteria

- [x] A node whose data directory is on a tmpfs refuses to start with allocate-ahead on, and says why: `a_node_opens_no_delta_root_that_its_file_system_s_probe_refuses`.
- [x] A test runs each of the probes against a filesystem that passes and one that does not: `crates/runtime/cow/src/probe.test.rs`.

## References

- `docs/node/disks/roots.md`, section "Filesystems".
- `docs/node/disks/format.md`, section "Ownership map".
- Issue 0060: the workspace's tests meet the same refusal on a tmpfs `/tmp`.
