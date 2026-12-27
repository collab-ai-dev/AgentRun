---
id: 274
title: "The workers of a host may lease more UDP ports than the host has"
type: feature
labels: [type/feature, area/node, priority/p3]
status: closed
opened: 2026-12-27
closed: 2026-12-27
milestone: none
resolution: "fixed: the workers of a host claim blocks of 32 ports of three quarters of its range, a quarter of them for workers that hold few"
---

## Summary

Each egress worker bounds the UDP source ports it leases, and nothing bounds the ports of all workers of a host together. Four workers at their bound take every port the kernel hands out by default.

## Motivation

With no port left, a new UDP session that needs a lease fails in every worker of the host, and so does any program of the host that asks the kernel for a UDP port. This is inferred from the code and from the kernel's defaults; no host was brought to it.

## Current behavior

`MAX_PORTS` of `crates/runtime/egress/src/ports.rs` is 8,192 ports of each address family for a worker. The kernel picks them from `net.ipv4.ip_local_port_range`, which holds 28,232 ports by default. A lease that finds no port fails its session alone, with a line in the worker's debug log and no metric of its own.

A lease serves up to 64 sessions to different destinations. So a worker comes near its bound only where its sandboxes open thousands of sessions to one address and port within the 120 s that a closed tuple cools; a sandbox past its own part gets at most the lower 4,096 ports to one destination.

## Proposed solution

Let the node divide the host's range: each worker's number of ports follows from the range, the number of workers the node may run, and a part that stays free for the host's own programs.

## Alternatives considered

- A wider `ip_local_port_range`, set by the host's setup: it may meet ports that services of the host listen on.
- A smaller fixed number for each worker: it lowers what one sandbox may open to one busy server on hosts with few workers too.

## Acceptance criteria

- [x] With every worker of a node at its bound, a program of the host still gets a UDP port.
- [x] A unit test covers the rule that divides the ports.
- [x] A lease that finds no port is counted in a metric.

## References

- `docs/node/network/egress-workers.md`, section "Resource limits".
- `docs/operations/units-and-manifests.md`, section "Host setup".
