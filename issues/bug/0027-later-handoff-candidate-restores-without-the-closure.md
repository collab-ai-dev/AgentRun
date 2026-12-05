---
id: 27
title: "A later candidate of a peers-only handoff restores without importing the closure"
type: bug
labels: [type/bug, area/control-plane, area/node, priority/p1]
status: closed
opened: 2026-12-05
milestone: M8
closed: 2026-12-05
resolution: fixed in the commit after ab1e13b (the cell holds the closure on a later candidate before its restore)
---

## Summary

A handoff whose source states its peer endpoint publishes to no origin: its closure is held only
by its peers (the source, and the first target once its hold imported it). When the first target
fails its restore after the commit, the cell reverts the attempt and sends the next candidate the
restore. That restore names the closure as held only by peers, but nothing had the next candidate
import it, so it refuses `artifact_unavailable` and the handoff runs out of candidates.

## Environment

- Branch `feat/flat` after `ab1e13b`; macOS, simulated backend (logic bug, no VM needed).

## Steps to reproduce

1. Run acceptance scenario `v18.unknown-transfer-commit` (`crates/tools/bench/tests/acceptance/rest.rs`)
   with every node's view of the range members naming its peers before the migration (the
   scenario now waits for that with `Cell::until_peers_known`).
2. The first target fails its restore after the commit (`Fault::SpawnFails`); the cell reverts it.

## Expected behavior

`docs/lifecycle/migration.md`, "7. Advance and confirm", step 2: "A node of a later attempt imports
the closure from a holder." The next candidate imports the closure and restores at the next
tenancy.

## Actual behavior

The next candidate refuses the restore; the scenario fails with "the next candidate does not run
the sandbox".

## Logs and evidence

```text
cell agentrun_cp_api::migration: a handoff's target refused its restore ... error=node node-c answered
artifact_unavailable: cannot resolve an archived checkpoint: checkpoint unavailable: the root sha256:3a4f…
of art1-…, which only peers hold, was not imported
```

## Analysis

`ApiService::handoff_commit` (`crates/control-plane/api/src/migration.rs`) holds the closure on the
plan's target (`artifacts/{id}:hold`) before the store is asked. `ApiService::restore_handoff`, which
sends every attempt its restore, sent no hold. The node's resolver of a held descriptor
(`PublishedResolver::held`, `crates/runtime/node-api/src/resolve.rs`) reads the root the hold
imported and refuses where none was imported.

The scenario passed before only because the source's registration did not yet state its peer
endpoint when it migrated, so the handoff published to the origin and any candidate could read it.
Waiting for the members to be known (needed once rounds run in the acceptance cell, issue 0007)
made the handoff peers-only and exposed the gap.

## Proposed next steps

None.

## Acceptance criteria

- [x] A later candidate of a peers-only handoff imports the closure from a holder and restores.

## Resolution

`ApiService::restore_handoff` now sends the target `artifacts/{id}:hold` with the held descriptor,
the attempt's tenancy and its lease as the deadline, before the restore, wherever the checkpoint is
held only by peers. The plan's own target already holds the closure (its hold answers at once, with
nothing imported). A later candidate imports it from the holders in turn, and the source, the last
candidate, holds its own. A refusal of the hold reverts the attempt as a refused restore does.

`v18.unknown-transfer-commit` passes with the members known and rounds taken: the first target
imports at the commit, fails, and the next candidate imports the closure and runs the sandbox at
tenancy 2.

## References

- `crates/control-plane/api/src/migration.rs` (`restore_handoff`, `handoff_commit`, `ready_source`)
- `crates/runtime/node-api/src/mobility.rs` (`artifact_hold`), `crates/runtime/node-api/src/resolve.rs`
- `crates/tools/bench/tests/acceptance/cell.rs` (`until_peers_known`)
- `docs/lifecycle/migration.md` ("7. Advance and confirm"); issue 0007
