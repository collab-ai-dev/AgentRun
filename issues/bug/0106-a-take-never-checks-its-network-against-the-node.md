---
id: 106
title: "A take never checks its network against the node: required capabilities, adapter profile and guest families are bound unchecked"
type: bug
labels: [type/bug, area/guest, area/node, priority/p3]
status: closed
opened: 2026-12-11
closed: 2027-01-01
milestone: M8
resolution: "fixed in e31fe735"
---

## Summary

A take of warm stock binds the request's network without the validation that step 3 of the take requires. The step compares the effective network against the node's current probe and checks its DNS servers against the node's boundary. Without it, a take the node cannot serve is answered `running` instead of `no_warm`, and the caller does not move on to another node or a create.

## Environment

Branch `feat/kvm`. Found by code reading; the platform does not matter.

## Steps to reproduce

None recorded: the gap was found by reading the code against the design; no run reproduces it alone.

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

A take never checks its network against the node: required capabilities, adapter profile and guest families are bound unchecked.

## Logs and evidence

None: the evidence is the code path the summary names.

## Analysis

Confirmed by reading and by a test on each side. Of the three parts of the title, two were closed on the way: the API server refuses an adapter profile version that it does not know before it looks for stock, and the key of stock names the shape of the network, so a take finds no stock of another shape. What was left is what the network needs of the node, its DNS servers over IPv4 or IPv6: neither side looked at it.

- The API server now passes over a node whose capabilities lack what the create's network needs.
- The node compares it with what its probe found last and answers `no_warm`. A take that was already answered with a sandbox answers it again, whatever the node reaches since.

## Proposed next steps

None.

## Acceptance criteria

- [x] The behaviour the summary describes holds, with unit tests that fail without the fix: `a_take_passes_the_nodes_that_do_not_reach_the_create_s_dns_servers` (API server) and `a_take_whose_network_the_node_does_not_reach_now_finds_no_stock` (node).
- [x] Workspace tests and `python3 scripts/verify.py` stay green: the tests of the changed crates, the lints of the workspace and the gates that build nothing, on 2027-01-01.

## References

- Found during the native network work.
