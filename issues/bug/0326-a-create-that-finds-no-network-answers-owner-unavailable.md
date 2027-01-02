---
id: 326
title: "A node asked directly answers a create that it has no network for with owner_unavailable"
type: bug
labels: [type/bug, area/node, area/network, priority/p3]
status: closed
opened: 2027-01-02
closed: 2027-01-02
milestone: none
resolution: "a create that the node ends for want of a network answers capacity_unavailable, so the cell tries another node"
---

## Summary

A create that ends with `network_unavailable` on a node that is asked directly, such as one whose admission marks are spent, is answered `owner_unavailable`. The contract answers a create's host fault `capacity_unavailable`, as the API servers do.

## Steps to reproduce

`further.06-mark-epoch-retirement` on a KVM host: it creates networked guests until the epoch's marks are spent.

## Expected behavior

`503 capacity_unavailable`, retryable.

## Actual behavior

`503 owner_unavailable`, retryable: a create has no owner yet.

## Analysis

The node's table of answers treats a create apart for each other host fault, and not for this one.

## Acceptance criteria

- [x] The node's table answers a create `capacity_unavailable`, and another operation as before.
- [x] `further.06-mark-epoch-retirement` passes on both VMMs (2027-01-02).

## References

- `crates/runtime/node-api/src/answer.rs`, `docs/contracts/errors.md`.
