---
id: 84
title: "A network's DNS servers are bound unchecked: a node never refuses a server inside the deny set or at a node address"
type: bug
labels: [type/bug, area/guest, area/node, priority/p2]
status: closed
opened: 2026-12-11
milestone: M8
closed: 2026-12-11
resolution: "fixed in d93951c (the node's policy catalog judges a binding's DNS servers against the deny set and the node's addresses)"
---

## Summary

A create may name one to three DNS servers for its network. The node must refuse a server inside the deny set or at one of its own addresses, as `unsupported_combination`. The check exists as a function, but nothing calls it: a binding checks its servers only for count, duplicates and syntax. Inferred, not run: a guest can then have the egress worker send its DNS queries to a node-local service or into a denied range.

## Environment

Branch `feat/kvm`. Found by code reading; the platform does not matter.

## Steps to reproduce

None recorded: the gap was found by reading the code against the design; no run reproduces it alone.

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

A network's DNS servers are bound unchecked: a node never refuses a server inside the deny set or at a node address.

## Logs and evidence

None: the evidence is the code path the summary names.

## Analysis

Inferred from code reading; marked as a hypothesis until a run confirms it. Resolved: fixed in d93951c (the node's policy catalog judges a binding's DNS servers against the deny set and the node's addresses).

## Proposed next steps

None: fixed in d93951c (the node's policy catalog judges a binding's DNS servers against the deny set and the node's addresses).

## Acceptance criteria

- [x] Fixed in d93951c (the node's policy catalog judges a binding's DNS servers against the deny set and the node's addresses).

## References

- Found during the native network work.
- Fix: `d93951c`.
