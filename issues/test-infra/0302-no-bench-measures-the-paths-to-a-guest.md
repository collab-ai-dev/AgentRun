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
- what a probe and a hook cost a node with many idle guests;
- an hour of creates and deletes, for what it leaves behind;
- what an egress worker costs with 10 and 50 guests. The network drill has the step (`--worker-resources`, 32 GiB of free memory), and it has not run;
- slot churn, conntrack, the TAP datapath, the hub's hop, the TCP relay and the egress load, which the bench book names too. `scripts/egress-worker-load.sh` takes the load's program as an argument.

`agentrun-bench-guest-paths` measures a command on a kept connection beside one on a new connection, what a user, a confinement, a terminal and a hold on its whole tree add, and MiB/s and CPU for each GiB through the agent's files, a port stream and the guest's network card. `scripts/linux-kvm-acceptance.sh` runs it, with the bytes of `--transfer-bytes`. `agentrun-bench-hop --cases held` opens sessions through both ingresses, lets them stand and tells the rate, the processor time and the memory of one. `agentrun-bench-vsock-device` has the bytes of one and four streams over a bare vsock connection, with no node. No result of the three is stored, and none ran with thousands.

The confinements were measured once, with five commands each, in the KVM drill of 2027-01-02 (Firecracker, on a shared host that is itself a VM, so these are no record): the median of a command on a kept connection is 1.3 ms as root and as a user, 1.5 ms hardened and 5.7 ms sandboxed.

The bench book also names tracing companions that no file of the tree holds: `scripts/trace-latency.sh` is the only one.

## Proposed solution

A program for each under `crates/tools/bench`, with the arms that the bench book names. Those that need no VM (many flows) first. Then judge by them what was left as it is for want of a number: the 8 KiB buffers of the guest's forwarder and larger pieces in the relay, the async runtime under the readiness wait, and the session that watches each SDK daemon.

## Alternatives considered

Judge by the drills: they pass at any speed.

## Acceptance criteria

- [ ] Each row above has a program, and its result is in `docs/provenance.md` with its host.
- [x] `--transfer-bytes` does what it says.
- [ ] Each of the four judgements named above is made, with its number.

## References

- `docs/implementation/benchmarks.md`
- Related: issue 0294 (the remote process)
