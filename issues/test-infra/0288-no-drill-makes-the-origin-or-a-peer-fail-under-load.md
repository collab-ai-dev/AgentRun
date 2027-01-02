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

Two scenarios have the object store or the peer in trouble while guests read from it. The S3 client never met a store that is not of this repository.

## Motivation

What keeps a guest alive when the store is slow, silent or wrong, or when the node that serves it dies, was found by reading and is held by unit tests with fakes. A store of another maker may ignore a condition, list parts without sizes or answer another interval.

## Current behavior

- `further.30-origin-in-trouble` has guests that write and read while the store is slow, refuses, is silent, cuts its answers short and sends other bytes, each for 5 s. `further.31-peer-in-trouble` has them read while the other node's remote process stands still, dies and starts again. Both count the requests or the bytes of each trouble and hold the longest request of a guest to a bound.
- The cell drill with `--migration` loses the source right after a handoff's commit, its control and its remote process killed, and has the move complete from the target's own copy (`section_source_lost` in `scripts/managed-cell-acceptance.sh`).
- The rules of the remote reads were turned off one by one on 2027-01-02, over Firecracker on a host with KVM, and the scenario of each failed. As the code stands both pass on both VMMs.

  | Rule turned off | What the scenario told |
  |---|---|
  | A request that failed is made again | The guest ended |
  | An attempt has a bound of its own, and a second one starts beside a slow one | Reads and writes of a guest took 30 s |
  | What a source sends is checked, and read again elsewhere | The guest's agent was not reached |
  | The store is asked again after a second damaged answer | Reads of the guest ended with an I/O error |
  | A peer that does not answer is left for the store | Reads of the guest took 60 s, one ended with an I/O error |

  The fourth needed a store that damages several answers in a row, each in another way.
- `crates/common/origin/tests/s3.rs` gives the client single bad answers.
- `the_store_that_the_environment_names_keeps_the_contract` in the same file asks a store from outside for each thing that the client relies on, and prints a table of what the store does. `AGENTRUN_ORIGIN_CONTRACT` names a file with the store as a node's configuration has it. A cell cannot do without some of the lines, and a store that lacks one of them fails the test. The fake store of these tests is asked the same, with conditions and without. No other store was asked yet.
- `a_peer_in_trouble_costs_the_guests_no_time` (`crates/runtime/remote-reads/src/broker.test.rs`) has five troubles of a peer over a fake source: killed, stopped, slow, stopped amid an answer, full.
- `scripts/hydration-acceptance.sh` slows and freezes the store, ends the remote process inside a fill and asserts what the next fill resumed. No other drill touches the store.

## Proposed solution

Run the contract test against a store that is not of this repository, and file its table.

## Alternatives considered

A packet filter between the programs: it needs privileges, and it can neither answer wrong bytes nor count requests.

## Acceptance criteria

- [x] Each case has a drill, and turning off its rule in the code makes the drill fail.
- [ ] The contract test ran against one store that is not of this repository, and its table is filed.

## References

- `docs/artifacts/remote-reads.md`, sections on failures and on provider choice
- Related: issue 0164, issue 0241
