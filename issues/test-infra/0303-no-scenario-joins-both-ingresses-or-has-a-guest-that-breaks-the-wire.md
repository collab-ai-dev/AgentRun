---
id: 303
title: "No scenario joins both ingresses, and none has a guest agent that breaks the wire's rules"
type: test-infra
labels: [type/test-infra, area/harness, priority/p2]
status: closed
opened: 2027-01-01
closed: 2027-01-01
milestone: none
resolution: "further.29-network-process-in-trouble passes on both VMMs, the last that was missing"
---

## Summary

The public ingress is tested with a fake owner, and the owner ingress with a fake guest. The two real programs meet in one scenario with one list of exchanges (`r2.ways-to-a-port`). `further.29-network-process-in-trouble` brings the network process into the four states that only an operating system makes.

## Motivation

A fake that answers as no real peer does hides a defect of the pair.

## Current behavior

- `r2.ways-to-a-port` runs one list over all three ways to a guest port: the owner alone, both ingresses over HTTP/1.1, both over TLS and HTTP/2. The list has the heads, a long upload and download, a refusal before the body, a half-close and a paused sandbox.
- `further.25-greetings` has an agent that is late, writes in pieces, names another version, refuses, sends noise, says nothing or stops halfway, and holds the end of each start to the documents.
- `further.29-network-process-in-trouble` stops the network process with its sockets open, has a client that reads nothing, takes the process's last descriptor, and holds a stream across its hot upgrade. It prints how long each client waited. On both VMMs a stream that was open felt none of the four, a command waited 4 s for a process that stood still for 4 s or had no descriptor left, and the stream across the hot upgrade ended 1.1 s after the handover (one run each, 2027-01-01).

## Proposed solution

Run it on both VMMs.

## Alternatives considered

More cases in each fake: they would still not be the peer.

## Acceptance criteria

- [x] One list runs over the three ways.
- [x] The node's start ends as its documents say for each way in which an agent can break the greeting.
- [x] Each of the four states has a step that states how long clients saw it.

## References

- `docs/implementation/fault-injection.md`
- `docs/node/network/ingress.md`
