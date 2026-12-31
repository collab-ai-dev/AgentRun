---
id: 302
title: "No bench measures the paths to a guest: the connect, a command, the bytes, many flows"
type: test-infra
labels: [type/test-infra, area/harness, needs/x86-kvm, priority/p2]
status: open
opened: 2027-01-01
milestone: none
---

## Summary

The bench book lists benches of the data plane that have no program. What exists measures creates, restores, density, codecs, the ticket check, the owner lookup and the hop between both ingresses.

## Motivation

A change of the relay, of a vsock device, of a window or of the agent's launcher has no number to be judged by.

## Current behavior

Nothing measures:

- the time from a connect to the first byte, split into the dial, the guest's accept and the hello (the agent says when it accepted a connection, and not when it began to listen);
- a command on a kept connection beside a command on a new one (`--level exec` connects before its clock starts), and what a user, a terminal or a confinement adds;
- MiB/s and CPU for each GiB through the agent's transfer, a port stream, the guest's network card and a bare vsock connection (`scripts/regression.sh --transfer-bytes` takes a number and uses it for nothing);
- the network process with thousands of idle sessions, or thousands of new ones a second, and the memory of one;
- what a probe and a hook cost a node with many idle guests;
- an hour of creates and deletes, for what it leaves behind.

The bench book also names tracing companions that no file of the tree holds: `scripts/trace-latency.sh` is the only one.

## Proposed solution

A program for each under `crates/tools/bench`, with the arms that the bench book names. Those that need no VM (many flows) first. Then judge by them what was left as it is for want of a number: the 8 KiB buffers of the guest's forwarder and larger pieces in the relay, the async runtime under the readiness wait, and the session that watches each SDK daemon.

## Alternatives considered

Judge by the drills: they pass at any speed.

## Acceptance criteria

- [ ] Each row above has a program, and its result is in `docs/provenance.md` with its host.
- [ ] `--transfer-bytes` does what it says.
- [ ] Each of the four judgements named above is made, with its number.

## References

- `docs/implementation/benchmarks.md`
- Related: issue 0294 (the remote process)
