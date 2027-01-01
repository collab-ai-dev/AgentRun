---
id: 303
title: "No scenario joins both ingresses, and none has a guest agent that breaks the wire's rules"
type: test-infra
labels: [type/test-infra, area/harness, priority/p2]
status: open
opened: 2027-01-01
milestone: none
---

## Summary

The public ingress is tested with a fake owner, and the owner ingress with a fake guest. The two real programs meet only in the drill of a whole cell, which looks at the status of an upgrade.

## Motivation

A fake that answers as no real peer does hides a defect of the pair.

## Current behavior

- No list of cases runs over all three ways to a guest port: the owner alone, both ingresses over HTTP/1.1, both over TLS and HTTP/2.
- The agent of the simulated VMM (`crates/vmm/simulated`) answers, or never says hello. It cannot say hello late, name another version, break a line in two, refuse a start or go silent behind one.
- No drill stops the network process with its sockets open, holds a stream across its hot upgrade, has a reader that takes nothing, or takes its last descriptor.

## Proposed solution

One list of cases (half-close, a body larger than every window, a refusal before the body, headers that are taken away, a paused sandbox) with an adapter for each way. A script of answers for the simulated agent. One step for each of the four states in the cell's fault drill.

## Alternatives considered

More cases in each fake: they would still not be the peer.

## Acceptance criteria

- [ ] One list runs over the three ways.
- [ ] The node's start ends as its documents say for each way in which an agent can break the greeting.
- [ ] Each of the four states has a step that states how long clients saw it.

## References

- `docs/implementation/fault-injection.md`
- `docs/node/network/ingress.md`
