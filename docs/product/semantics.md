# Public semantics

| Field | Value |
|---|---|
| Status | Normative. Proposed target design; no implementation exists. |
| Scope | The public meaning of an outcome, a retry, a synchronous answer and an operation, a TTL and a deadline, completion and release, restart, reboot and loss, and recovery-point freshness |
| Owner area | product |
| Depends on | [contracts/errors.md](../contracts/errors.md), [contracts/api/README.md](../contracts/api/README.md), [lifecycle/README.md](../lifecycle/README.md), [lifecycle/protection-and-host-loss.md](../lifecycle/protection-and-host-loss.md) |

## Outcomes

| Outcome | Public form | What the caller may conclude | What it must not conclude |
|---|---|---|---|
| **Success** | `2xx` with the record | The effect happened and is final | That background release has finished ([below](#logical-completion-and-physical-release)) |
| **Accepted** | `202` with an operation | The operation is recorded and will settle; observe it | That it succeeded |
| **Rejection** | `4xx` with `retryable: false` | Nothing happened; the same request fails again | — |
| **Retryable refusal** | `429` or `503` with `retryable: true` | Nothing happened, or the operation will settle under its key; retry with the same key | That the resource is gone |
| **Not found** | `404 not_found` | No such resource exists **for this tenant** now | That it never existed, or that it will never exist (an ID younger than the node table may answer `503` first) |
| **Terminal** | `410 gone` | The sandbox ended, by a tombstone or by its node's own end; final | — |
| **Unknown outcome** | `500 create_outcome_ambiguous` or `operation_outcome_ambiguous` | An effect may have happened and cannot be proven; for a create, delete the listed `sandbox_ids` or wait | That nothing happened |

Silence, a timeout or a missing hint is never answered `410`.

## Idempotent retry and conflicting reuse

- Every mutation but create and ticket issue carries an `Idempotency-Key`. The operation is derived
from the tenant, the target resource and the key ([contracts/identity.md](../contracts/identity.md#operations)).

- An **exact replay** (same key, same semantic digest) answers the first outcome, with
`Idempotency-Replayed: true`. It never repeats the effect.

- A **conflicting reuse** (same key and resource, another digest) answers `409 idempotency_conflict`
and changes nothing.

- A key is retained as long as its operation's record: `lifecycle.terminal_retention_secs` (86,400) after it ends on a node,
`operations.retention_secs` (604,800) after it ends in the control store. A replay after that runs as a new request.

- A create takes no key. A retry of a create is a new create; the error of a failed create lists
every sandbox it may have left, and a delete of each is safe.

## Synchronous answer versus operation

| Answer | Used for | Rule |
|---|---|---|
| Synchronous (`200`, `201`) | Create, take, local pause, local resume, archived resume, rollback, resize, kill, reads | The request waits for the commitment point; its answer is final |
| Operation (`202`) | Archived pause, fork, template preparation and publication, toolkit build, migration | The answer names `operation_id`; `GET /v1/operations/{id}` reads it; `/events` streams its revisions |

An operation's outcome is one of `succeeded`, `failed`, `cancelled` or `ambiguous`, with its error.

## Business TTL versus request deadline

| Concept | Field | Meaning |
|---|---|---|
| Business TTL | `lifecycle.ttl_secs` (1 to 604800) | How long the sandbox may **run**. Counted from ready; restarted at every resume and restore that runs it; stopped while paused. At expiry, `on_expiry` kills or pauses. |
| Request deadline | `timeout_secs` on a create; the client's own wait | How long the **request** may take. A create attempt not ready within its budget is ended at its node. |
| Admission bound | `not_after` (internal) | The last instant a node may admit an attempt |

A sandbox's TTL is never spent waiting for an image pull or a hydration: those spend the request's
budget.

## Logical completion and physical release

A kill answers when the run has ended **logically**: the row is `ended`, the VMM has the kill
signal, the data plane is closed. **Physical release** follows: the VMM's exit, then the release of
its CPU and memory charge, its devices, its network slot and its files. A capture answers when its
checkpoint is sealed; the memory encode and the VMM's exit follow. Physical release never changes an
answer. Until it ends, the node keeps the charge, so capacity is never sold twice
([lifecycle/README.md](../lifecycle/README.md#logical-completion-and-physical-release)).

## Restart, reboot and permanent loss

| Event | Sandboxes | What the client sees |
|---|---|---|
| A node process restarts | All survive | Brief `503 owner_unavailable` or stalled I/O; connections carried by the network process end and reconnect |
| The host reboots | All on the host end | Protected sandboxes come back elsewhere from their replicas; archived sandboxes resume elsewhere; others answer `404` once the new incarnation registers, or `410` after the lost-node reap |
| The host is lost for good | All on the host end | As a reboot, after an operator retires the node |

## Recovery-point freshness

| State | Survives a host loss | Freshness |
|---|---|---|
| Running, protected | Yes | The last committed replica round ([lifecycle/protection-and-host-loss.md](../lifecycle/protection-and-host-loss.md#recovery-point-and-recovery-time)) |
| Running, unprotected | No | — |
| Paused locally, replicated while it ran | Yes; it comes back **running** | Its last replica before the pause: what it did between that round and the pause is lost ([lifecycle/protection-and-host-loss.md](../lifecycle/protection-and-host-loss.md#recovery-point-and-recovery-time)) |
| Paused locally, not replicated | No | — |
| Archived | Yes | The archive is the exact paused state |

Intent and expiry across a recovery: the sandbox's ID, policy, labels and tickets survive; its TTL
starts again at the restore; operations in flight on the lost node do not survive, and a retry with
the same key settles on the restored run.
