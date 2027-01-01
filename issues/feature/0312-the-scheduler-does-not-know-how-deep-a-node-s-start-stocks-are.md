---
id: 312
title: "The scheduler does not know how deep a node's stocks of slots and VMM processes are"
type: feature
labels: [type/feature, area/control-plane, area/node, priority/p3]
status: open
opened: 2027-01-01
milestone: none
---

## Summary

A node serves as soon as it can start a guest, while its stocks of network slots and VMM processes still fill. Its facts do not say so, and the scheduler sends it a burst as it does to a node whose stocks are full.

## Motivation

Each start that finds no VMM process in stock spawns one on its own path. After a node joins, or after a burst drained it, the next starts would be faster on a node that has processes ready.

## Current behavior

- A node states at its beat how much of its stocks of VMM processes and network slots stands ready (`StartStocks`, `specs/proto/facts.proto`), in quarters and rounded up. A stock that it does not keep is absent.
- The scheduler compares it last, before the stable tie (`stocks_lacking`, `crates/common/scheduling/src/candidate.rs`). A node that does not tell counts as lacking nothing.

## Proposed solution

What is left is the measurement: whether the first starts on a cell of two nodes, one of which joined a moment ago, are faster with the preference.

## Alternatives considered

- Holding `READY` back until the stocks are full: a node that serves slowly is better than one that does not serve.

## Acceptance criteria

- [x] After a start the facts show rising depths, and a steady node's facts do not change with each start.
- [x] Of two equal nodes the scheduler picks the one with processes ready.
- [ ] A measurement of the first starts after a node joins, with and without the preference; without a gain the field goes again.

## References

- `crates/common/scheduling`: the score.
- `crates/vmm/driver/src/pool.rs`: the process pool.
