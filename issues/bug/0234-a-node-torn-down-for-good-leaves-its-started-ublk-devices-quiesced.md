---
id: 234
title: "A node torn down for good leaves its started ublk devices quiesced on the host: the acceptance teardown never closes the remote process's backings"
type: bug
labels: [type/bug, area/remote, area/harness, priority/p2, needs/real-kernel]
status: in-progress
opened: 2026-12-17
milestone: M8
---

## Summary

The remote process stops with "end fetches, leave every device for the next process". The next
process of the same node takes its devices back. Every remote process's start sweeps the host, but
the sweep deletes only the unstarted devices of gone processes. A started device whose node never
starts again, because its data directory went (an acceptance cell's teardown, or a node retired for
good), stays quiesced on the host with no server, for as long as the host runs.

## Restored from feat/align

This record was issue 0199 on feat/align (`d520c429`). The rebuild of feat/align onto main (`3d02b73`) dropped
the file, and another branch has since taken its number, so it is restored here as 0234.

What main carries (`a8188cb6`, branch `feat/vmtest`): the teardown's fix. `agentrund remote-ask --socket PATH
close-backings` (`close_backings` in `crates/runtime/daemon/src/remote.rs`) closes every backing of a remote process and
then releases its stock, and the acceptance's node teardown calls it before its directory goes (`close_backings` in
`crates/tools/bench/tests/acceptance/node.rs`). A node retired for good outside the harness needs the same command
before its data directory is removed.

## Environment

The x86_64 KVM acceptance host, feat/align.

## Steps to reproduce

Run an acceptance scenario with a remote process on a real backend, let its cell be torn down, then list the host's
ublk devices.

## Expected behavior

A node torn down for good leaves no ublk device on the host.

## Actual behavior

Its started devices stay quiesced on the host, with no server.

## Logs and evidence

Not kept in the restored text.

## Analysis

The stop leaves devices for a successor by design; a teardown for good must say so to the remote process, since no
successor comes to take them back.

## Proposed next steps

- Check on the lab host that a cell's teardown leaves no device behind.

## Acceptance criteria

- [ ] After a full acceptance run, the host holds no ublk device of a torn-down node.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Design: `docs/node/ublk-devices.md`.
- Code: `crates/runtime/daemon/src/remote.rs` (`close_backings`), `crates/runtime/daemon/src/command.rs`,
  `crates/tools/bench/tests/acceptance/node.rs`.
- Related: issue 0097.
