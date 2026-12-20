---
id: 227
title: "Three Cloud Hypervisor driver tests lend a jailed VMM a regular file as its file server's socket, and fail as root on Linux"
type: test-infra
labels: [type/test-infra, area/vmm, area/harness, priority/p3, needs/real-kernel]
status: closed
opened: 2026-12-11
milestone: none
closed: 2026-12-17
resolution: fixed in 3d02b73 (each of the three tests makes a real socket for every attachment it names) and e69344a (the tests bind each with `Node::socket`, which keeps its listener)
---

## Summary

`filesystems_attach_and_detach`, `a_guest_with_a_filesystem_is_restored_by_a_copy_and_its_device_added_after` and
`a_guest_with_no_baseline_takes_no_rounds` (`crates/vmm/cloud-hypervisor/tests/driver.rs`) failed on the lab host at `50f1417e`
as on the working tree: "create failed (not_applied): … work.sock is not a socket", or "No such file or directory". Their
virtiofs attachments named a socket the test either never made or wrote as an empty regular file. As root on Linux the jailed
VMM has an account of its own, so the driver lends it each file server's socket (`LentSockets::lend`), which refuses a path
that is not one; on macOS there is no account to lend to, so the tests passed there.

## What is not validated

Nothing now: the three tests make the sockets they lend. Before the fix, the driver's virtiofs attach, detach and restore paths
went untested where they matter, as root on Linux with a jailed VMM.

## Current environment and why it falls short

On macOS the driver lends no socket (no VMM account), so the fault did not show there; only a Linux run as root lends.

## Required environment

Linux as root, where the jailed VMM runs under an account of its own.

## Evidence

The lab host at `50f1417e`, `cargo test -p agentrun-vmm-cloud-hypervisor` as root:

```text
create failed (not_applied): … work.sock is not a socket
No such file or directory
```

The located cause: `LentSockets::lend` (`crates/vmm/driver/src/jail/sockets.rs`) lends each socket to the VMM account's group and
refuses a path that is not a socket, giving back what it lent before; the tests named a regular file, or nothing. Main's tests
bind each socket with `Node::socket` (`crates/vmm/cloud-hypervisor/tests/driver.rs`, since e69344a), which keeps its
`UnixListener` while the path must stay a socket, before the driver lends it.

## Proposed next steps

None.

## Acceptance criteria

- [x] The three tests make every socket they name.
- [x] The tests pass on macOS, where no socket is lent.

## References

- Code: `crates/vmm/cloud-hypervisor/tests/driver.rs`, `crates/vmm/cloud-hypervisor/tests/support/`,
  `crates/vmm/driver/src/jail/sockets.rs` (`LentSockets`).
- Found during the Cloud Hypervisor driver work on feat/align, where it was issue 0192; restored on 2026-12-17 under its new
  number.
