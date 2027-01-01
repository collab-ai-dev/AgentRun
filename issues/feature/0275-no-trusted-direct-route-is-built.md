---
id: 275
title: "No trusted direct route is built"
type: feature
labels: [type/feature, area/node, priority/p3]
status: closed
opened: 2026-12-27
closed: 2027-01-01
milestone: none
resolution: "fixed in 87247f40"
---

## Summary

`network.native.trusted_direct` is meant to take TCP to chosen destinations past the egress workers, by kernel forwarding. No such route is built. A node whose list names anything does not start.

## Motivation

A sandbox that reads much from one trusted service, an object store of the same site for example, pays for each byte in its worker: two sockets and a copy in the kernel. What a direct route would save has not been measured.

## Current behavior

- The configuration check refuses a list that is not empty: "direct routes are not available in this version".
- The hub's and the host's forward chains drop everything, so every packet of a guest ends in the hub or in its worker's sockets.
- The uplink between the hub and the host carries no traffic of a guest. Its addresses and routes are still made, and the transit pools may still overlap no route of the host.

## Proposed solution

One of two, and it is the owner's to say which:

1. Build the routes as the design states them: selectors with ports, a permission computed at the bind for each selector, one set of generation marks for each selector, and a test of every packet a guest sends on such a flow.
2. Give them up, and remove the key and the uplink with it: the veth pair, the hub's default route, the host's routes to the transit pools, the forwarding settings of the host and the check for overlapping routes.

## Alternatives considered

- The rules the hub had: one set of destinations for every sandbox of the `packet` profile, tested on the first packet alone. A sandbox whose policy denies the destination would have reached it, and an update that takes the permission away would not have stopped an open connection.

## Acceptance criteria

The owner took the first choice on 2027-01-01.

- [x] A policy that allows a whole selector sends its flows past the worker; one that allows a part of it, or denies one address of it, does not.
- [x] After a live update to a policy without the destination, no further packet of the guest passes on an open flow.
- [x] Of two selectors that overlap, each address and port is reached only by the sandboxes permitted it.
- [x] A restart with another list leaves no permission of the earlier one.

`crates/runtime/net/tests/direct.rs` shows each over a hub of the kernel. Its test of the bound on direct flows runs only where `nft_connlimit` is loaded. What a route saves against a worker is not measured: that is a load run.

## References

- `docs/node/network/enforcement.md`, section "Trusted direct routes".
- `docs/decisions/open-questions-m0.md`, section "Trusted direct routes without ports".
- `crates/runtime/node-config/src/network.rs`, `NativeSettings::check`.
