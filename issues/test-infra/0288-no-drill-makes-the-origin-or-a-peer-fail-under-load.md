---
id: 288
title: "No drill makes the origin or a peer fail while guests read from it, and the S3 client never met a real store"
type: test-infra
labels: [type/test-infra, area/harness, area/node, priority/p2]
status: open
opened: 2026-12-31
milestone: none
---

## Summary

The outage scenarios stop the processes of the node. The object store is a directory or a server of the test, and the peer of the one discovery drill stays well.

## Motivation

What keeps a guest alive when the store is slow, silent or wrong, or when the node that serves it dies, was found by reading and is held by unit tests with fakes. A store of another maker may ignore a condition, list parts without sizes or answer another interval.

## Current behavior

- `crates/common/origin/tests/s3.rs` gives the client single bad answers. No test of it runs against a store named from outside.
- `a_peer_in_trouble_costs_the_guests_no_time` (`crates/runtime/remote-reads/src/broker.test.rs`) has five troubles of a peer over a fake source: killed, stopped, slow, stopped amid an answer, full. No drill has one.
- `scripts/hydration-acceptance.sh` slows and freezes the store, ends the remote process inside a fill and asserts what the next fill resumed. No other drill touches the store.

## Proposed solution

1. A small server of the bench that serves a directory as an S3 store and takes orders on a second port: delay, status, silence, a cut body, a wrong interval. It answers what it was asked: requests by kind, bytes, the most at once.
2. Drills over it that count the guests' errors, the time to recover and the requests: slow, silent, absent, wrong.
3. Two nodes with peers: the holder killed, stopped, restarted under the same key, and killed after a move's commit.
4. A contract test of the client for a store named by the environment, ignored by default, that prints a table of what the store does.

## Alternatives considered

A packet filter between the programs: it needs privileges, and it can neither answer wrong bytes nor count requests.

## Acceptance criteria

- [ ] Each case has a drill, and turning off its rule in the code makes the drill fail.
- [ ] The contract test ran against one store that is not of this repository, and its table is filed.

## References

- `docs/artifacts/remote-reads.md`, sections on failures and on provider choice
- Related: issue 0164, issue 0241
