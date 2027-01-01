---
id: 311
title: "An operator cannot ask a running node for its network's state, nor see who else holds the kernel's link lock"
type: feature
labels: [type/feature, area/node, priority/p3]
status: open
opened: 2027-01-01
milestone: none
---

## Summary

The node's slot stock, its address pool and its sweeps are counted in metrics and shown nowhere else, and nothing tells which program on the host makes the kernel's link lock (`rtnl`) slow.

## Motivation

In an incident the operator wants the present state and the slot of one sandbox. A scrape is up to 15 s old and names no slot, and `ip` and `nft` in the hub take the very locks that the slow node waits for. `rtnl` is one lock for the whole host: a container runtime or another node can hold it, and then a slow start looks like a fault of this node.

## Current behavior

- The admin routes of `crates/runtime/node-api/src/admin.rs` are `/livez`, `/readyz`, `/v1/drain`, `/v1/info` and those of the templates. None has anything of the network.
- `--doctor` proves that links and tables can be made, and names no other user of `rtnl`.
- `scripts/trace-latency.sh` traces page faults and served reads, and no lock.

- `GET /v1/network` answers the stock, the addresses, the last sweep and pages of the held slots, from the slot book in memory.
- `scripts/trace-rtnl.sh` traces the lock. The table it prints is tested on recorded events; the probes ran on no host yet.

## Proposed solution

`GET /v1/network` with the admin token, answered from the slot book in memory with no kernel call: the hub's and the uplink's names, the stock (ready, target, building), the takes by outcome, the addresses in use and cooling, and the last sweep; with `?slots=true` a page of slots with their sandboxes. A script beside `trace-latency.sh` that measures the waits for and the holds of `rtnl` by program name for some seconds, and a sentence of the runbook that names it.

## Alternatives considered

- More metrics with a label for each slot: their number has no bound.
- Counting every link of the host at each start: a large host would pay for it with the lock in question.

## Acceptance criteria

- [x] The route needs the admin token, answers 404 on a node without native networking, and its counts are the slot book's.
- [x] The page of slots holds the book's lock for a bounded number of slots at a time.
- [ ] On a host where another program holds `rtnl`, the script names that program.

## References

- `crates/runtime/daemon/src/native/slots.rs`: the slot book.
- `docs/operations/runbooks.md`: the runbook of the node's network.
