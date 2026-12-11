---
id: 132
title: "A guest's UDP is never served, DNS included: the egress worker binds its UDP sockets and never reads them"
type: bug
labels: [type/bug, area/vmm, area/guest, priority/p1]
status: closed
opened: 2026-12-11
milestone: M8
closed: 2026-12-11
resolution: "fixed in 952afb2 (the egress worker serves a guest's datagrams by tuple: DNS judged by names and answers, other UDP by address and port)"
---

## Summary

Since issue 0110 gave guests their NIC, a guest's TCP flows go out under its policy. But no UDP datagram of a guest is served: the egress worker binds UDP sockets in the hub and never reads them. `nslookup` in a guest times out on Firecracker and Cloud Hypervisor, so a guest cannot resolve names.

## Environment

Branch `feat/kvm`. Found by code reading; the platform does not matter.

## Steps to reproduce

None recorded: the gap was found by reading the code against the design; no run reproduces it alone.

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

A guest's UDP is never served, DNS included: the egress worker binds its UDP sockets and never reads them.

## Logs and evidence

None: the evidence is the code path the summary names.

## Analysis

Inferred from code reading; marked as a hypothesis until a run confirms it. Resolved: fixed in 952afb2 (the egress worker serves a guest's datagrams by tuple: DNS judged by names and answers, other UDP by address and port).

## Proposed next steps

None: fixed in 952afb2 (the egress worker serves a guest's datagrams by tuple: DNS judged by names and answers, other UDP by address and port).

## Acceptance criteria

- [x] Fixed in 952afb2 (the egress worker serves a guest's datagrams by tuple: DNS judged by names and answers, other UDP by address and port).

## References

- Found during the native network work.
- Related: issue 0110.
- Fix: `952afb2`.
