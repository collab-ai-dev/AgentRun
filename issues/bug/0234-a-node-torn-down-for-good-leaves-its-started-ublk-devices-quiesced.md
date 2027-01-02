---
id: 234
title: "A node torn down for good leaves its started ublk devices quiesced on the host: the acceptance teardown never closes the remote process's backings"
type: bug
labels: [type/bug, area/remote, area/harness, priority/p2, needs/real-kernel]
status: closed
opened: 2026-12-11
closed: 2027-01-01
milestone: M6
resolution: "the acceptance teardown closes the remote process's backings before the node's directory goes"
---

## Summary

The remote process stops with "end fetches, leave every device for the next process". The next process of the same node takes
its devices back. Every remote process's start sweeps the host, but the sweep deletes only the unstarted devices of gone
processes. A started device whose node never starts again, because its data directory went (an acceptance cell's teardown, or a
node retired for good), stays quiesced on the host with no server, for as long as the host runs.

In progress: the main repair on feat/vmtest. 3d02b73 adds `agentrund remote-ask --socket PATH close-backings`, which closes every
backing and releases the stock, and the acceptance's node teardown calls it before the node's directory goes. Its test covers a
process with nothing to close and a stopped process; that a torn-down node leaves no started device on the host is shown only by
a full acceptance run on the lab host, which has not run since.

## Environment

The x86_64 KVM acceptance host (Linux 6.8 ublk driver), feat/align at `50f1417e`; acceptance cells on a real backend, each node
with its own remote process and data directory, torn down at the scenario's end.

## Steps to reproduce

1. Run an acceptance scenario with a remote process on a real backend that restores a guest over a served device.
2. Let the cell be torn down: the control process stops, the remote process stops, the node's directories are removed.
3. List the host's ublk devices (`ls /sys/class/ublk-char/`) and read each one's state.

## Expected behavior

A node torn down for good leaves no ublk device on the host (`docs/contracts/node-channels.md`: `close-backings` closes every
backing and releases the stock, "a teardown").

## Actual behavior

Its started devices stay quiesced on the host, with no server, and nothing deletes them.

## Logs and evidence

The same state on the lab host, from issue 0097: nine ublk devices stayed in `UBLK_S_DEV_QUIESCED` with no server for more than
a day, and a whole-host `sync` hung in `sync_bdevs` for nearly seven hours until the devices were deleted by hand.

| Device state after a teardown | Who deletes it |
|---|---|
| Unstarted, of a gone process (`UBLK_S_DEV_DEAD`, no server), mark file present and its lock free | The next remote process's sweep, of any node on the host |
| Started, quiesced with no server (`UBLK_F_USER_RECOVERY`) | Only the same node's next remote process, which takes it back; a sweep never touches a started device |

## Analysis

The located cause: the stop leaves devices for a successor by design (`docs/node/ublk-devices.md`, "Recovery by a new remote
process"), and the device sweep deletes only unstarted devices whose mark proves their holder gone ("Device marks", item 3). A
teardown for good must say so to the remote process, since no successor comes to take its devices back.

Main carries the command and its use:

- `agentrund remote-ask --socket PATH close-backings` (`close_backings` in `crates/runtime/daemon/src/remote.rs`, the command in
  `crates/runtime/daemon/src/command.rs`) lists the remote process's backings, closes each by the backing it listed (so one that
  has since replaced it is left alone), then asks `ReleaseStock`, which deletes every stocked device with its record. The first
  refusal ends it.
- The acceptance's node teardown (`crates/tools/bench/tests/acceptance/node.rs`) stops the control process, then calls
  `close_backings` before the remote process stops and the node's directory goes.

A node retired for good outside the harness takes the same command before its data directory is removed
(`docs/node/README.md`, `docs/operations/README.md`). A host whose node was removed without it is issue 0097's subject.

## Proposed next steps

None. On 2027-01-01 the lab host's list of ublk devices was the same before and after the runs of `further.37`, `further.35`,
`further.33`, `further.30`, `further.31`, `v13.recorder-network` and `named.shared-device-failure` on both VMMs.

## Acceptance criteria

- [x] `close-backings` closes every backing and releases the stock.
- [x] The acceptance's teardown calls it before the node's directory goes.
- [x] After runs of the scenarios the host holds no ublk device of a torn-down node.

## References

- Design: `docs/node/ublk-devices.md` ("Device marks", "Recovery by a new remote process"), `docs/contracts/node-channels.md`
  (`ReleaseStock`, `remote-ask`), `docs/node/README.md`.
- Code: `crates/runtime/daemon/src/remote.rs` (`close_backings`), `crates/runtime/daemon/src/command.rs`,
  `crates/tools/bench/tests/acceptance/node.rs`.
- Related: issues 0097, 0222.
- Found during the acceptance harness work on feat/align, where it was issue 0199; restored on 2026-12-17 under its new number.
