---
id: 229
title: "Two daemon unit tests fail now and then on Linux: a fake binary another test's fork holds open for writing, and a freed port a test beside it takes"
type: test-infra
labels: [type/test-infra, area/node, area/harness, priority/p3]
status: closed
opened: 2026-12-11
milestone: none
closed: 2026-12-17
resolution: fixed in 3d02b73 (a fake binary is run until one exec succeeds, 10 s at most on ETXTBSY; the listener test tries another freed port, eight times at most); the lab check, ten whole-crate runs in a row on the lab host, is carried by issue 0235
---

## Summary

On the lab host, `cargo test -p agentrun-daemon --lib` failed once in about six runs, on a test that passes alone, as it does at
`50f1417e`. Two races:

- A test writes a fake binary and executes it. Another test's fork, made while the file was still open for writing, holds that
  descriptor until its own exec, so an exec meanwhile fails with `ETXTBSY`.
- A test frees a port and binds it again; a test running beside it can take the freed port first.

## What is not validated

Nothing now. While the races stood, a whole-crate run of the daemon's unit tests failed at random, so a red run did not show a
fault of the change under test and a fault could hide among the expected flakes.

## Current environment and why it falls short

The races show only where tests run on several threads of one process and fork: on the lab host's Linux under a whole-crate run.
A test run alone passes: nothing forks beside it and nothing takes its freed port.

## Required environment

Linux, `cargo test -p agentrun-daemon --lib` with the default test threads.

## Evidence

One failure in about six whole-crate runs on the lab host, each time on a test that passes alone:

| Race | Test | Failure |
|---|---|---|
| A fork holds the fake binary open for writing | the backend tests that run a fake VMM binary (`fake_binary`, 11 call sites in `backend.test.rs`) | the exec fails with `ETXTBSY` (26) |
| A freed port taken by a test beside it | `a_fresh_control_listener_goes_to_the_descriptor_store_and_a_kept_one_is_served` (`control.test.rs`) | the bind of the freed port fails with the address in use |

The located causes: a fork copies every open descriptor, and the fake binary's writer is open until the test closes it, so a
fork another thread made in between keeps a write descriptor until its own exec; and a port freed by closing its listener is free
for any bind on the host, including another test's `bind("127.0.0.1:0")`. Main's `fake_binary` runs the script until one exec
succeeds (10 s at most, retrying only `ETXTBSY`, every 5 ms), after which nothing holds it for writing and no later fork inherits
it. The listener test tries another freed port when one was taken, eight times at most.

## Proposed next steps

None here: the ten whole-crate runs on the lab host are carried by issue 0235's lab run.

## Acceptance criteria

- [x] A fake binary's exec retries `ETXTBSY` alone, within a bound.
- [x] The listener test survives a freed port taken by another test.
- [ ] `cargo test -p agentrun-daemon --lib` passes ten runs in a row on the lab host.

## References

- Code: `crates/runtime/daemon/src/backend.test.rs` (`fake_binary`), `crates/runtime/daemon/src/control.test.rs`.
- Found during the node daemon work on feat/align, where it was issue 0194; restored on 2026-12-17 under its new number.
