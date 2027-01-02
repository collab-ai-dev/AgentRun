---
id: 243
title: "accept left the new descriptor installed when the peer's address could not be written"
type: bug
labels: [type/bug, area/sentry, priority/p0, needs/x86-kvm]
status: in-progress
opened: 2026-12-19
milestone: S10
---

## Summary

`accept`/`accept4` installed the new connection's descriptor and landed the peer's address at the thread's return.
When that write faulted, the call answered `EFAULT` but the descriptor stayed in the table: the application never
learned its number, could not close it, later numbers shifted, and the peer never saw an end. This hit untraced
threads on an address space that defers writes. A descriptor leak and a security defect. Fixed in this tree;
awaiting the KVM gates.

## Environment

- Branch `feat/sentryreview` on main `d64df7e6`; unit tests on the development host (no KVM).

## Steps to reproduce

1. A listening Unix stream socket with one pending connection.
2. `accept4(fd, addr, &len, SOCK_CLOEXEC)` with `addr` in a read-only or unmapped page, on an untraced thread whose
   space defers writes (and their faults) to the thread's return.

## Expected behavior

As Linux, which copies the address to user space before `fd_install`: `EFAULT`, the table unchanged, the lowest
free number still free, the accepted connection closed.

## Actual behavior

`EFAULT` at the flush, after a number had been installed.

## Logs and evidence

`net::tests::an_accept_whose_name_faults_answers_efault_installs_nothing_and_closes_the_connection` (traced and
deferring threads, accept and accept4, read-only and unmapped buffers) fails on the old code and passes with the fix.

## Analysis

Located cause: `accept_with` in `crates/sentry/sentry-kernel/src/net/calls.rs` used the landing write
(`land_name`) before `fds::install`. A landing write may only serve calls with nothing to undo.

## Fix

`accept_with` writes the name at once (`put_name`) before the install; on a fault the accepted host descriptor
drops (closes) and nothing is installed. The rule is stated at `land_name`. Audited: `recvmsg` lands its header
fields after `SCM_RIGHTS` descriptors are installed, as Linux's `____sys_recvmsg` writes `msg_namelen`, `msg_flags`
and `msg_controllen` after `sock_recvmsg` installed them; kept.

## Proposed next steps

Run the gates below on this tree.

## Acceptance criteria

- [x] Unit tests: the fault matrix and the valid-buffer control.
- [ ] gVisor's accept cases with a bad address pass.
- [x] Census `net-args-probe` passes against native. (2027-01-02, a guest of the switcher kernel on nested KVM.)

## References

- `crates/sentry/sentry-kernel/src/net/calls.rs` (`accept_with`, `put_name`, `land_name`)
