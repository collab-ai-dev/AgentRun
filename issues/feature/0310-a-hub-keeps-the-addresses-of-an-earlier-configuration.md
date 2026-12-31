---
id: 310
title: "A node's hub keeps the addresses and inner routes of an earlier configuration"
type: feature
labels: [type/feature, area/node, priority/p3]
status: open
opened: 2027-01-01
milestone: none
---

## Summary

`ensure_hub` adds what the plan names to the hub's links and tables and removes nothing. Where an operator changes the uplink's addresses or the guests' pool, the old addresses and the old routes inside the hub stay until the hub is deleted.

## Motivation

The pool or the uplink's subnet is often changed because the site needs the old one. The host's own namespace is clean after a start, so the leftovers show nowhere, and they matter as soon as a guest or a site address falls into the old range.

## Current behavior

- `ensure_hub` (`crates/runtime/net/src/sys.rs`) calls `add_addresses` for both ends of the uplink and for the listener addresses, and `add_routes` for the hub's routes. Neither compares with what is there.
- In the host's namespace the start does look: `judge_routes` (`crates/runtime/net/src/routes.rs`) names the node's own old routes on the uplink, and they are deleted. The addresses of the uplink's root end and everything inside the hub are not looked at.
- The rule for local delivery has a constant mark and table, so a second one never appears.

## Proposed solution

After the hub stands, list the addresses of the links that the node made (both ends of the uplink, the steering device) and the routes of the hub, compare them with the plan as sets in a pure function, and delete the surplus, each with a log line. The loopback and every link the node did not make stay as they are.

## Alternatives considered

- Deleting the hub at each change of the configuration: it takes the network of every running guest.

## Acceptance criteria

- [ ] A start with another uplink subnet and another pool leaves no address and no route of the old ones, on either side.
- [ ] An address on a link that the node did not make is left alone.

## References

- `crates/runtime/net/tests/hub_start.rs`: the tests of a start over a standing hub.
