---
id: 217
title: "A sentry the agent stopped is reported live until its reader notices"
type: bug
labels: [type/bug, area/sentry, area/guest, priority/p2, needs/x86-kvm]
status: closed
opened: 2026-12-16
milestone: S10
closed: 2026-12-17
resolution: "fixed in the commit that adds this file (the agent's own end marks the link dead before it shuts the connection)"
---

## Summary

When the Linux guest agent ends its own sentry (`AgentSentry::finish`), the link to it stays "alive" until the
link's reader thread notices the connection ended. In that window `live()` still answers the old sentry, so a
`sync_view` or a `release` right after the end plans a bind and sends a request down a connection the agent has
just shut, and fails with a transport error instead of doing nothing. A structural race: the agent's unit test
that exercises it failed 5 of 5 on the Linux host and passed on the Mac.

## Environment

- Branch `feat/sentry` on base `50f1417e`; `crates/guest/linux-agent`, module `src/sentry/`.
- Found on the Linux/KVM lab host (x86_64, as root, `/tmp` on tmpfs), the first time its `verify.py` reached the
  `tests` gate (2026-12-16). The Mac passes the old test; the wake order of the threads decides the side.

## Steps to reproduce

1. On the Linux host: `cargo test -p agentrun-linux-agent --lib --locked`.
2. The test `sentry::tests::a_start_whose_view_does_not_follow_the_tree_ends_and_the_next_enters_everything_again`
   fails, in 0.00 s, every run.

## Expected behavior

The agent's own end follows the order of `docs/sentry/integration.md`, "When the sentry ends", step 1: "Marks it
dead and fails every pending request". After `finish` returns, `live()` is `None`; `sync_view()` and `release()`
answer `Ok(())` and touch nothing (no bind, no request); any request on the old link (`post`, `call`,
`call_waiting`, `call_blocking`, `spawn`) answers `SENTRY_ENDED` ("the sentry ended"), not a transport error. The
failing test's own comment states it: "No sentry lives: the release and the synchronization have nothing to
change."

## Actual behavior

Right after the test has seen the start undone (`stop 101`, `clear 1`), `fixture.sentry.sync_view().unwrap()`
panics: the synchronization planned the bind of `/a` again (the view was reset to empty by `finish`), ran
`host.bind`, and sent `AddBind` on the shut socket.

## Logs and evidence

```text
panicked at crates/guest/linux-agent/src/sentry/mod.test.rs:
called `Result::unwrap()` on an `Err` value:
  "the request did not reach the sentry: the control connection failed"
```

Host: 5 of 5 failed. Mac: 3 of 3 passed. 0.00 s either way, so not a load flake.

## Analysis

Located in the base tree:

- `AgentSentry::finish` (`crates/guest/linux-agent/src/sentry/mod.rs`) shuts the link (`running.link.shutdown()`),
  stops the process and clears the directory, but sets no dead flag.
- `Link::shutdown` (`link.rs`) only shuts the socket both ways. The `dead` flag is set by `Link::end`, which was
  private and called only at the bottom of `Link::read`, on the reader thread, after it notices the connection
  ended.
- `Running::alive` delegates to `Link::alive` (`!dead`), and `AgentSentry::live()` filters on it. Between `finish`
  and the reader's wake, `live()` answers `Some`, and `sync_view` goes on to plan, bind and send.
- The guards `Err(_) if !running.alive() => Ok(())` in `sync` and `Err(Released::Failed(_)) if !running.alive()` in
  `release` read the same late flag and lose the same race.

Beyond tests, a node that calls `release` or synchronizes the view just after a sentry was torn down would get a
spurious failure.

## Fix

Rule: whoever decides the end marks the link dead first. That order now holds for the agent's own end as well as
the reader's.

1. `crates/guest/linux-agent/src/sentry/link.rs`, `Link::end`: private → `pub(super)`, body unchanged. Its doc says
   it runs once in effect: the agent's end and the reader's both call it, and the second changes nothing (`dead` is
   already true and the pending table already empty). The module doc's "The end" bullet now says the agent's own
   end of the sentry also marks the link dead, before it shuts the connection.
2. `crates/guest/linux-agent/src/sentry/mod.rs`, `AgentSentry::finish`: calls `running.link.end()` right after the
   `ended.swap` guard and before `running.link.shutdown()`; its doc lists "the link marked dead" as the first step.
3. Nothing else changes. The `!running.alive()` guards in `sync` and `release` stay; they now cover only a sentry
   that died by itself during the call.

Why no new lock is needed: `end` stores `dead` before it takes the table lock, and `expect` checks `alive()` under
that lock before it registers a request, so no request is left registered with nobody to answer it. `end` answers
its waiters with a oneshot `send` or a `try_send` on a channel of one; neither blocks, so it is safe under the start
lock `finish` holds. The requests it fails are ones the agent's own shutdown would have made unanswerable anyway.

Rejected: `shutdown` setting `dead` (truthful, but six tests in `link.test.rs` encode the present semantics of
`shutdown`); `Running::alive` also reading `Running::ended` (one line and the test turns green, but the `Link` would
still call itself alive, so `ensure`'s `link.post(&Request::MemoryGuard …)` and any other holder of the link would
meet "the control connection failed" instead of "the sentry ended": the flag is fixed where it is set, not where it
is read).

Tests:

- `crates/guest/linux-agent/src/sentry/mod.test.rs`,
  `a_sentry_the_agent_ends_is_dead_when_the_end_returns_and_not_when_a_reader_notices`: fails without the fix on
  every platform (5 of 5 on the Mac). It builds the connection by hand and keeps the reader half unread, so no
  reader thread exists and only the agent's own end can mark the link dead; after `finish` it asserts
  `!running.link.alive()`, the events exactly `["stop 101", "clear 1"]`, then that `sync_view()` and
  `release("/a", true)` answer `Ok` with no further events, and that `running.link.post(&Request::Health)` answers
  `Err(SENTRY_ENDED)`.
- `crates/guest/linux-agent/src/sentry/link.test.rs`,
  `an_end_the_agent_makes_is_seen_at_once_and_the_readers_end_after_it_changes_nothing`: a pending
  `call(&Request::Threads)` resolves `Err(SENTRY_ENDED)` at `end()`, `post` and `call` then answer `SENTRY_ENDED`
  without sending, and the reader's own later end changes nothing.
- The test that found the race is unchanged and now passes on the host.

Pitfalls:

- The reference agent keeps no agent-made end at all: its single setter runs only from the reader, sets `dead`
  first, then fails pending requests, ends leaders with 137, kills the group and clears mounts. Its cost: a start
  whose view sync fails returns the error without storing or killing the sentry, so the process, reader, bind point
  and directories leak. AgentRun keeps its own `finish` on that path and adopts only "the decider marks dead first".
- A macOS kernel lost wakeup was found on the way (a thread blocked in `recvmsg` on one end of a `socketpair`
  while the other end is written and at once `shutdown(SHUT_RDWR)`, eight pairs at a time: 3 to 6 sleepers never
  woken in 90 to 120 s of rounds; one worker alone over 1,500 rounds, or eight whose peer was not yet asleep over
  48,000 rounds, never missed). The first form of the link test hung about 1 run in 40 on the Mac because of it.
  The product does not depend on it. Rule for the new tests: never wait on a `shutdown` to wake a read already
  asleep; join the fake before the end and drop its socket after the shutdown. The older link tests still wait on a
  shutdown with nothing in flight (0 hangs in 400 runs, not shown immune): a hang of one on a Mac is this kernel
  behaviour, not a link defect. On Linux the agent's `finish` kills the sentry right after the shutdown, which
  closes the far end anyway.

## Proposed next steps

None.

## Acceptance criteria

- [x] The new mod test fails 5 of 5 on the Mac with the fix removed (`!running.link.alive()`).
- [x] Mac: `cargo test -p agentrun-linux-agent` 209 passed; the link tests and the new mod test, 400 runs, 0 hangs.
- [x] Linux host: `cargo test -p agentrun-linux-agent --locked` 215 passed, 6 ignored; the link tests, both new
  tests and the test that found the race, 200 runs, 200 passed.
- [x] Linux host, root, `/tmp` on tmpfs: `verify.py --skip cargo-deny,e2b-conformance,doc-commands,store-postgres`
  passes every gate it runs; `tests` 7,988 passed; `formats-differential`, `persistence-boundaries` and
  `deployment-configurations` ran and passed on Linux for the first time.
- [x] The regression's agent drills with the fix: 5 of 5 (issue 0190).

## References

- Design: `docs/sentry/integration.md`, "The agent" ("Start", "When the sentry ends", "Requests", "Mounts",
  "Tests").
- Code: `crates/guest/linux-agent/src/sentry/mod.rs` (`AgentSentry::finish`, `live`, `sync_view`, `Release::release`),
  `crates/guest/linux-agent/src/sentry/link.rs` (`Link::end`, `Link::shutdown`, `Link::read`, `expect`).
- Tests: `crates/guest/linux-agent/src/sentry/mod.test.rs`, `crates/guest/linux-agent/src/sentry/link.test.rs`.
- Issue 0060 (the same first `tests` gate on the host found its items 5 to 7), issue 0190 (the agent's drills).
