---
id: 241
title: "Configured peer origins are never probed, and the design leaves open what a probe asks and what a read does with its outcome"
type: feature
labels: [type/feature, area/remote, priority/p3]
status: open
opened: 2026-12-18
milestone: M6
---

## Summary

The design probes each configured `peer` read origin every 10 s and names three gauges for the outcomes. No code probes a
peer, and none can yet: the node file has no read-origin arrays, so no `peer` origin is ever configured. The design also
leaves open what a probe reads and what a read does with its outcome, which a probe needs before it can be built soundly.

## Motivation

A standalone node has no dynamic discovery. It reads from peers only through configured `peer` origins, and a read that
asks a peer that has gone or no longer holds the object pays up to one exchange of 5 s before it fails over. A probe is
meant to find such a peer between reads. Without it, `agentrun_remote_peer_probe_held`, `agentrun_remote_peer_probe_refused`
and `agentrun_remote_peer_probe_timeouts` are exported nowhere, and `scripts/fetch-counters.py` prints `-` for them.

## Current behavior

Observed:

- `crates/runtime/node-config` has no `[[remote_block.origin]]` or `[[remote_memory.origin]]` array. The only origin is the
  durable origin (`agentrun_node_config::Origin` in `crates/runtime/node-config/src/storage.rs`: `S3`, `Filesystem`).
- `compose` in `crates/runtime/remote/src/compose.rs` builds a broker's sources from the durable origin alone and opens
  every backing with `read_admission: None`. Peers are read only as discovery's holders (`PeerSources`) and a restore's seeds.
- Nothing in `crates/runtime/remote` sends a probe, and `crates/runtime/remote/src/metrics.rs` has no `peer_probe_*`
  family.

What the design says:

- `docs/artifacts/remote-reads.md`, "Origins": a `peer` origin is "one exchange of at most the lesser of the deadline left
  and 5 s; needs this node's range identity; probed every 10 s; never in the discovery pool".
- `docs/artifacts/remote-reads.md`, "Peer discovery": configured `peer` sources "receive bounded background probes (250 ms
  each)".
- `docs/contracts/peer-transport.md`, "Admission and grants": "The one-byte probe of a configured peer" is read at
  foreground priority.
- `docs/operations/metrics.md`, "Peers": `peer_probe_held`, `peer_probe_refused`, `peer_probe_timeouts`.

What the design leaves open:

1. **What a probe reads.** A `RangeRead` names an object (`object_digest`, `object_size`), a manifest, a chunk span and a
   tenant. A configured `peer` origin names only an endpoint and a node instance, so "one byte" of which object is not
   said: one the node reads through that origin now, the last one it read, or any object the peer states it holds.
2. **What each outcome means.** "Held" reads as "served", but a peer can answer `busy` (asked later, held against nothing),
   `refused` with `retryable` (it holds the object and could not read it), `refused` without (not held, not authorized),
   or a non-`200` status. Which of these count as held, as refused, or as neither is not said.
3. **What a read does with the outcome.** Whether a peer whose last probe was refused or timed out is left out of a read's
   plan until a probe answers, moved last, or kept as it is; and whether a probe that is served brings it back at once.
4. **Its priority and bound.** The contract reads a probe as foreground, the reads page calls the probes background; the
   reads page bounds each at 250 ms, while a read's exchange with the same origin is bounded at 5 s.
5. **The gauges.** The three names carry no `_total`, so they read as gauges (configured peers in each state after their
   last probe) rather than counters of probes; the metrics page does not say which.

## Proposed solution

1. Build the read-origin arrays first: `[[remote_block.origin]]` and `[[remote_memory.origin]]` in `agentrun-node-config`,
   each tagged by `kind`, and the read admission each backing freezes (`docs/artifacts/remote-reads.md`, "Origins", "Read
   admission"). A `peer` origin becomes a source of the broker through the peer client.
2. Answer the open points in `docs/decisions/open-questions.md`, then in the reads page. A reading that serves
   availability: one exchange per configured peer every 10 s on the serving runtime, at foreground priority and bounded at
   250 ms, asking one byte of the first chunk of an object the node read through that origin most recently (no probe while
   it has read none); `served` counts as held, `busy` and a retryable refusal leave the peer's state as it was, any other
   refusal or status counts as refused, and no answer within 250 ms as a timeout; a peer whose last probe was refused or
   timed out is moved last in a read's plan, never left out of it, so a read never loses its only source, and a served
   probe moves it back. The three families are gauges of the configured peers in each state.
3. Export the three gauges from the remote process; `scripts/fetch-counters.py` already has their columns.

## Alternatives considered

- Probing a fixed object (the manifest of the node's first backing): a peer that holds the manifest may lack the object a
  read asks, so the probe would say held where the read is refused.
- Leaving a refused or silent peer out of the plan until a probe answers: it saves a read 5 s where the peer is gone, but a
  read whose only source is that peer would then fail at once rather than try it.

## Acceptance criteria

- [ ] The node file configures `peer` read origins, and a backing reads through them under its read admission.
- [ ] The design states what a probe asks, how each outcome counts, and what a read does with it.
- [ ] Each configured peer is probed every 10 s with one bounded exchange; a probe served, refused and timed out each set
      `agentrun_remote_peer_probe_held`, `_refused` and `_timeouts` as the design defines, in unit tests over a fake peer.
- [ ] A read's plan places a peer by its last probe as the design defines, in a unit test.

## References

- `docs/artifacts/remote-reads.md`, "Origins", "Peer discovery"
- `docs/contracts/peer-transport.md`, "Admission and grants"
- `docs/operations/metrics.md`, "Peers"
- `crates/runtime/remote/src/compose.rs` (`compose`), `crates/runtime/remote/src/peer/client.rs`,
  `crates/runtime/remote/src/metrics.rs`
