---
id: 227
title: "Three Cloud Hypervisor driver tests lend a jailed VMM a regular file as its file server's socket, and fail as root on Linux"
type: test-infra
labels: [type/test-infra, area/vmm, area/harness, priority/p3, needs/real-kernel]
status: closed
opened: 2026-12-17
milestone: none
closed: 2026-12-17
resolution: fixed on feat/align; on main since 3d02b73 (the tests make each socket with support::socket_file)
---

## Summary

`filesystems_attach_and_detach`, `a_guest_with_a_filesystem_is_restored_by_a_copy_and_its_device_added_after`
and `a_guest_with_no_baseline_takes_no_rounds` (`crates/vmm/cloud-hypervisor/tests/driver.rs`)
fail on the lab host at `50f1417e` as on the working tree: "create failed (not_applied): …
work.sock is not a socket", or "No such file or directory". Their virtiofs attachments name a
socket the test either never made or wrote as an empty regular file. As root on Linux the jailed
VMM has an account of its own, so the driver lends it each file server's socket
(`LentSockets::lend`), which refuses a path that is not one; on macOS there is no account to lend
to, so the tests passed there.

## Restored from feat/align

This record was issue 0192 on feat/align (`d520c429`), done there. The rebuild of feat/align onto main (`3d02b73`)
dropped the file, and another branch has since taken its number, so it is restored here as 0227.

What main carries (`a8188cb6`, branch `feat/vmtest`): the fix. Each of the three tests makes a real socket for every
attachment it names (`support::socket_file`) before the driver lends it.

## What is not validated

Nothing now: the three tests make the sockets they lend.

## Current environment and why it falls short

On macOS the driver lends no socket (no VMM account), so the fault did not show there.

## Required environment

Linux as root, where the jailed VMM runs under an account of its own.

## Evidence

```text
create failed (not_applied): … work.sock is not a socket
No such file or directory
```

## Proposed next steps

None.

## Acceptance criteria

- [x] The three tests pass as root on Linux and on macOS.
- [x] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Code: `crates/vmm/cloud-hypervisor/tests/driver.rs`, `crates/vmm/driver/src/jail/sockets.rs` (`LentSockets`).
