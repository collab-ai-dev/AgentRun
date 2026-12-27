---
id: 276
title: "Three of the named Linux suites have no test"
type: test-infra
labels: [type/test-infra, area/node, priority/p3]
status: open
opened: 2026-12-27
closed: null
milestone: none
resolution: null
---

## Summary

`scripts/linux-suites.sh` names the suites of the reference it is compared with, a row each. For three of them this repository has no test: "node pager", "pager takeover" and "cross-node create".

## Motivation

A row without a test says nothing of the product. While these rows counted as failures the whole report was red on every host, and a real failure beside them was easy to miss.

## Current behavior

- "node pager" and "pager takeover" are about a guest's memory served over `userfaultfd` by the remote process, and about a new remote process that takes a guest's fault descriptor over. The pager is built and tested by itself (`agentrun-pager`), and no plan takes it: memory is served by devices. No memory backing is armed for a VMM, so there is nothing for either suite to run.
- "cross-node create" is a sandbox started over a remote root on a real kernel: a device started for it, handed to the guest and given back at its end. The acceptance scenarios of a cold restore do this with real guests. No suite does it without a cell.
- The three rows count as unported, and `scripts/unported-steps.tsv` lists them with this issue.

## Proposed solution

- "cross-node create": a test in `crates/runtime/daemon/tests` that starts a sandbox over a served root with the real device plane, beside the one that stands a cold restore on the remote process's devices.
- The two pager suites: tests once a plan takes the pager. If it is given up instead, remove the rows with it.

## Alternatives considered

- Leaving the rows out: the comparison with the reference would then hide that they are missing.

## Acceptance criteria

- [ ] `scripts/linux-suites.sh` runs a test for "cross-node create".
- [ ] The two pager rows run a test, or are gone together with the pager.
- [ ] `scripts/unported-steps.tsv` lists none of the three.

## References

- `scripts/linux-suites.sh`, `named_suites`.
- `crates/runtime/daemon/tests/remote_reads.rs`.
- `crates/runtime/pager/tests/paging.rs`.
