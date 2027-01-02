---
id: 276
title: "Three of the named Linux suites have no test"
type: test-infra
labels: [type/test-infra, area/node, priority/p3]
status: closed
opened: 2026-12-27
closed: 2027-01-02
milestone: none
resolution: "the two pager rows run the tests of a paged guest, built with issue 0320"
---

## Summary

`scripts/linux-suites.sh` names the suites of the reference it is compared with, a row each. For three of them this repository has no test: "node pager", "pager takeover" and "cross-node create".

## Motivation

A row without a test says nothing of the product. While these rows counted as failures the whole report was red on every host, and a real failure beside them was easy to miss.

## Current behavior

- "node pager" and "pager takeover" are about a guest's memory served over `userfaultfd` by the remote process, and about a new remote process that takes a guest's fault descriptor over. Since issue 0320 a plan takes the pager, and both rows run `crates/runtime/remote/tests/paged.rs`, the second one its takeover.
- "cross-node create" is a sandbox started over a remote root on a real kernel: a device started for it, handed to the guest and given back at its end. The acceptance scenarios of a cold restore do this with real guests. Without a guest, `a_start_stands_on_a_served_root_and_gives_it_back` does it: the node lays a start out over a device of the remote process, and the device goes with the run.

## Proposed solution

- The two pager suites: tests once a plan takes the pager. If it is given up instead, remove the rows with it.

## Alternatives considered

- Leaving the rows out: the comparison with the reference would then hide that they are missing.

## Acceptance criteria

- [x] `scripts/linux-suites.sh` runs a test for "cross-node create".
- [x] The two pager rows run a test, or are gone together with the pager.
- [x] `scripts/unported-steps.tsv` lists none of the three.

## References

- `scripts/linux-suites.sh`, `named_suites`.
- `crates/runtime/daemon/tests/remote_reads.rs`.
- `crates/runtime/pager/tests/paging.rs`.
