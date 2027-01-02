---
id: 242
title: "A blocking socket write lost an error that came while it waited for room"
type: bug
labels: [type/bug, area/sentry, priority/p0, needs/x86-kvm]
status: in-progress
opened: 2026-12-19
milestone: S10
---

## Summary

A blocking `write(2)` to a socket that moved part of its bytes, waited for room, and met a reset during the wait
went on to its next request without looking at the socket. That request took the pending error, and the call
answered the part, so the error was lost: the application's next write got `EPIPE` and `SIGPIPE` instead of
`ECONNRESET`, and a process that does not ignore `SIGPIPE` died. Fixed in this tree; awaiting the KVM gates.

## Environment

- Branch `feat/sentryreview` on main `d64df7e6`.
- Unit tests on the development host (x86_64 Linux, no KVM); the guest gates have not run on this tree.

## Steps to reproduce

1. A stream socket whose peer takes 1,000 bytes, then has no room.
2. A blocking `write` of 8,192 bytes: the first request takes 1,000, the second answers `EAGAIN`, the sentry waits.
3. The peer resets the connection during the wait.

## Expected behavior

As Linux: the call answers 1,000 with no `SIGPIPE`; the error stays on the socket, so the next write answers
`ECONNRESET` with no `SIGPIPE`, and the one after `EPIPE` with `SIGPIPE`.

## Actual behavior

The call issued a third request after the wait, which consumed `ECONNRESET`; it answered 1,000 and the next write
answered `EPIPE` with `SIGPIPE`.

## Logs and evidence

`io::rw::tests::a_blocking_socket_write_that_meets_an_error_in_its_wait_answers_the_part_and_leaves_it` fails on
the old code (the next write answers `EPIPE`) and passes with the fix. The sendmsg path (`send_one` in
`net/calls.rs`) already looked after its wait; its twin test passes on both.

## Analysis

Located cause: `direct` in `crates/sentry/sentry-kernel/src/io/rw.rs` looked for `POLLERR` (`socket_failed`) after
a request that moved bytes, but not after the `EAGAIN` branch's `wait_fd`. Linux's rule: an error that arrives
after a partial send stays on the socket and the next call reports it; `SIGPIPE` comes only with `EPIPE`.

## Fix

`wait_fd_events` answers the revents of the poll that ended the wait (`wait_fd` wraps it unchanged). After the
wait, a socket write that has moved bytes ends with the bytes moved when those revents carry `POLLERR`, leaving
the error pending. The look costs a load and a branch on the slow path that already waited; a second zero-timeout
poll would have cost one host `poll(2)` per wait. The one-request fast path is untouched. Instruction counts of
both shapes were not measured (no KVM host here).

Test host: world stream sockets with a room, a pending error and a reset flag; `TestSpace::io` reaches world
sockets; a one-shot `TestHost::on_wait` hook; a per-number request log.

## Proposed next steps

Run the gates below on this tree.

## Acceptance criteria

- [x] Unit tests: the write and sendmsg scenarios and their controls.
- [ ] gVisor's TCP cases where a reset arrives during a write pass.
- [x] Census `net-probe` (restored) and `sockwrite-probe` pass against native. (2027-01-02, a guest of the switcher
  kernel on nested KVM.)
- [ ] `unix_latency` at or below 1.01 against the reference (the look sits on the wait path).

## References

- `crates/sentry/sentry-kernel/src/io/rw.rs` (`direct`, `wait_fd_events`, `socket_failed`)
- `crates/sentry/sentry-kernel/src/net/calls.rs` (`send_one`)
- `crates/sentry/sentry-kernel/src/testhost/net.rs`, `testhost/io.rs`, `testhost/mod.rs`
