---
id: 112
title: "A standalone node's sandbox record answers a placeholder effective network, not the binding's"
type: bug
labels: [type/bug, area/node, priority/p3]
status: open
opened: 2026-12-11
milestone: M8
---

## Summary

On a standalone node, the public record's `effective_network` is always a fixed placeholder (`record.rs` `no_network()`). A create that names `inspection: http_tls_sni` and an inline policy answers a record that reads `inspection: "packet"` and the empty policy's digest, while its binding's active digest differs. A client cannot read the network its sandbox actually has.

## Environment

Branch `feat/kvm`. Found by code reading; the platform does not matter.

## Steps to reproduce

None recorded: the gap was found by reading the code against the design; no run reproduces it alone.

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

A standalone node's sandbox record answers a placeholder effective network, not the binding's.

## Logs and evidence

None: the evidence is the code path the summary names.

## Analysis

Inferred from code reading; marked as a hypothesis until a run confirms it. Not yet fixed.

## Proposed next steps

- Build or fix what the summary names, in the crate it points to.
- Remove the fault string that names this issue from the scenario once it holds.

## Acceptance criteria

- [ ] The behaviour the summary describes holds, with a unit or acceptance test that fails without the fix.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the native network work.
