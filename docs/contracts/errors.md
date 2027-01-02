# Errors and refusal categories

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The public error body and code table, the internal codes and their public mapping, the node's side-effect dispositions, the data-plane errors, and the rules that keep them consistent |
| Owner area | contracts |
| Depends on | [contracts/README.md](README.md), [contracts/api/README.md](api/README.md), [contracts/e2b-facade.md](e2b-facade.md) |

## Error body

Every public error answers this body, on the cell's API servers and on a standalone node alike:

| Field | Type | Meaning |
|---|---|---|
| `code` | string: one of [Public codes](#public-codes), or on a data-plane route one of [Data-plane errors](#data-plane-errors) | The closed code |
| `message` | string | Human text: the server's own words, a peer's [public detail](#what-a-peer-says-to-a-tenant), or the fixed text of the code. Never a peer's message, which is logged instead |
| `retryable` | bool | Whether the same request may succeed later |
| `request_id` | UUID text | The request's ID ([contracts/api/README.md](api/README.md#headers)) |
| `sandbox_ids` | array of sandbox IDs, optional | Only on a failed create: every attempt it dispatched. A delete of each is safe. |
| `retry_after_ms` | integer, optional | Present where `Retry-After` is sent |
| `replicated_at_ms` | integer, optional | Only on `owner_unavailable` of a protected sandbox whose node is silent: when its last replica was committed |
| `reason` | string, optional | Only on `owner_unavailable` of a guest port whose sandbox runs: what the guest's agent said of the port, `guest_port_refused` (nothing listens there, as while a server starts), `guest_port_timeout`, `guest_port_unreachable`, `guest_port_unavailable` or `forward_exhausted`. A client reads a reason it does not know as none |

`Retry-After` (whole seconds, at least 1) is sent on every retryable `429` and `503`.

## Public codes

| Code | HTTP | Retryable | Meaning |
|---|---|---|---|
| `invalid_request` | 400; 405 for a method the path does not serve, 408 for a body that does not arrive in time, 413 for a body past its route's limit | no | The request does not parse or breaks a field rule |
| `unsupported_combination` | 400 | no | Valid fields that cannot be combined, or a feature the target does not offer |
| `unauthenticated` | 401 | no | No credential, or a credential that does not verify |
| `forbidden` | 403 | no | A revoked tenant or a rotated credential epoch. Never a resource of another tenant. |
| `not_found` | 404 | no | No such resource for this tenant |
| `lifecycle_conflict` | 409 | no; yes where the state is transient (a sandbox in a handoff) | The state does not accept the command |
| `idempotency_conflict` | 409 | no | The key was used with another semantic digest |
| `operation_superseded` | 409 | no | A newer operation replaced this one |
| `explicit_resume_required` | 409 | no | The sandbox is paused and the call needs a running guest that it does not resume |
| `revision_gap` | 409 | no | `Last-Event-ID` is above the operation's revision; refetch the snapshot |
| `snapshot_not_ready` | 503 or 409 | yes or no | The checkpoint is not ready: 503 and retryable while it is being prepared, else 409 and not retryable |
| `not_capturable` | 409 | no; yes where its reason is a busy holder | A capture the sandbox's mounts, disks or devices do not allow now; the message names the reason ([node/mounts.md](../node/mounts.md#eligibility)) |
| `gone` | 410 | no | A tombstone, or the ended row of the node that ended the run |
| `sandbox_not_ready` | 422 | no | The guest did not become ready (on create); a taken stock guest not ready |
| `quota_exceeded` | 429 | yes | The tenant's approximate quota or running limit |
| `rate_limited` | 429 | yes | The tenant's request rate; `Retry-After` is the limiter's wait |
| `capacity_unavailable` | 503; 429 when the tenant's own create queue is full | yes | No node can take the work now, or something the request needs (the control store, the quota's counter, a node's machinery) does not answer now |
| `owner_unavailable` | 503 | yes | The owner of the sandbox cannot be reached now |
| `restoring` | 503 | yes | A restore of the sandbox is pending |
| `artifact_unavailable` | 503 | yes | An artifact cannot be read now |
| `snapshot_not_restorable` | 503 | yes | No node of this cell can restore the checkpoint now |
| `publication_failed` | 409 | no | A publication failed terminally; a publication that failed for a passing cause answers `artifact_unavailable` (503, retryable) |
| `create_outcome_ambiguous` | 500 | no | An attempt of the create is still unknown; delete the listed `sandbox_ids` or wait |
| `operation_outcome_ambiguous` | 500 | no | A side effect may have happened and cannot be proven |
| `internal` | 500 | no | A defect or an unclassified failure. A passing fault is never answered `internal`, so an alert on this code finds defects only |

## Rules

1. **One table.** The code, the status and the retryability come from one table in one module of
the API server, shared by the standalone node. A build check fails when a code has no row.

2. **Absence, never denial.** Another tenant's resource answers `404`, so a code never reveals that
an ID exists.

3. **`410` is earned.** `gone` comes only from a durable tombstone or from the ended row of the node
that ended the run by a kill or at its deadline. A timeout, silence or a missing hint answers
`404` or a retryable `503`. A tombstone is dropped 3 days after its write; then the answer is `404`.

4. **Known outcomes keep their cause.** A failure whose outcome is known (`not_applied`) answers its
cause's own code and retryability. A step of a start that by itself cannot say what it did is settled by the
sandbox's row, written before anything of the start: once the row is gone or ended, the failure is `not_applied`,
under the step's own cause. Only a failure whose outcome is unknown answers an
`*_outcome_ambiguous` code.

5. **No internal code leaks.** Internal codes map to public codes by the table below; the public
contract cannot name one, and a check fails the build if it does.

## What a peer says to a tenant

The store, a node and the admin worker answer an error as `{code, message, public_detail, retryable, request_id}`.

- `message` is for the operator. It may name a node, an address, a path of the host or a table. The API server writes it to its log with
  the request ID and the first 1 KiB of it, at `warn` where the answer is a failure of the cell and at `info` where it is a refusal. No public body carries it.
- `public_detail` is optional, at most 512 bytes, and written for the tenant: why a sandbox cannot be captured, what its hook said, which
  limit it met. A public body carries it as its `message`. The API server does not use one that is too long or names the node that wrote it.
- Without a detail, a public body carries the fixed text of its code.

**A peer never judges the tenant's credential.** The API server admitted the tenant itself. So `unauthenticated` of a peer, and `forbidden`
without a detail, say that the peer refused the API server: the tenant reads `internal` (500, not retryable), and
`agentrun_events_total{event="peer_credential_refused"}` counts it. `forbidden` with a detail refuses what the tenant asked, for
example to name an object of another tenant.

An answer that is no error body, for example of a proxy, is no answer: the call may have been done, and nothing is "absent".

## Internal codes

Internal codes travel on the internal routes between API servers, the control store, the admin
worker and nodes ([contracts/node-control.md](node-control.md), [contracts/placement.md](placement.md)).

| Internal code | Meaning | Public code |
|---|---|---|
| `stale_instance` | The request names another incarnation of the node | `capacity_unavailable` (the scheduler places again) |
| `stale_run` | A command names another run of the sandbox | `lifecycle_conflict` |
| `anchor_superseded` | An anchor write met a newer anchor | `lifecycle_conflict` |
| `auth_epoch_conflict` | A pushed tenant policy would take the decision of a later `auth_epoch` back, or change one without a higher epoch; a repeat cannot succeed | (the API server keeps the stored policy) |
| `not_here` | Owner ingress: this node does not hold the sandbox (a hint) | `owner_unavailable` after resolution |
| `attempt_expired`, `attempt_cancelled` | A create attempt passed its deadline or was cancelled | `capacity_unavailable`; `not_found` for a read of a cancelled attempt |
| `request_deadline_exceeded` | Admission after `not_after` | `capacity_unavailable` |
| `no_warm`, `stock_held` | No idle stock of the key fits; every idle stock of the key is held by a probe ([node/warm-stock.md](../node/warm-stock.md#the-take)) | (the scheduler places a create instead) |
| `warm_ceiling` | The warm ceiling is reached | (warm controller only) |
| `warm_not_ready` | Taken stock is not ready | `sandbox_not_ready` |
| `not_restorable`, `infeasible` | This node cannot restore the checkpoint, or cannot serve the start | `capacity_unavailable` (placed elsewhere) |
| `disk_full`, `root_full` | The node's disk, or one delta root, is above its refusal watermark | `capacity_unavailable` |
| `mounts_unreconciled` | The node has not read its mount ledger since its start | `capacity_unavailable` |
| `chain_full` | A disk chain reached its depth limit | `lifecycle_conflict` |
| `archive_in_flight` | An archive or handoff of the run may have sent its commit | (the API server writes the tombstone) |
| `node_registration_required` | The store holds no registration of the calling incarnation: the node registers again | `internal` |
| `node_tag_conflict`, `node_tag_taken` | Registration answers | `internal` |
| `auth_epoch_conflict` | The store holds a policy of a later revocation than the one an API server pushed | `internal` (the push alone meets it) |
| `invalid_request` | The node refuses the request's fields | `invalid_request` |
| `unsupported` | The node or the guest profile does not offer the operation | `unsupported_combination` |
| `node_infeasible` | This node cannot serve the start (a subject is named) | `capacity_unavailable` after placement elsewhere |
| `capacity_unavailable` | No room on this node now | `capacity_unavailable` |
| `artifact_unavailable` | An artifact cannot be read now | `artifact_unavailable` |
| `remote_unavailable`, `network_unavailable`, `backing_failed`, `store_failed`, `vmm_failed`, `budget_exhausted` | A host fault with a known outcome | A create: retried on another node, then `capacity_unavailable`; another operation: `capacity_unavailable` |
| `start_failed` | The template's start command or its readiness probe failed, or a hook declared that its failure aborts the operation: the application's own failure, which another node would start no better | A guest fault: a create fails and is never retried; `invalid_request` (400, not retryable) |
| `guest_not_ready` | The guest did not become ready | `sandbox_not_ready` |
| `build_spoiled` | The guest of a startup build was ready and is no longer whole at its capture: nothing was captured, and the next build boots another guest | `capacity_unavailable` |
| `cancelled` | The attempt was cancelled | `not_found` for a read of it |
| `conflict` | The state does not accept the command | `lifecycle_conflict` |
| `idempotency_conflict` | An operation ID replayed with another request digest | `idempotency_conflict` |
| `ambiguous` | The node cannot prove whether the effect happened | `create_outcome_ambiguous` or `operation_outcome_ambiguous` |
| `wire_mismatch` | The guest's agent speaks a wire major the node does not | `unsupported_combination` |
| `archive_settling` | A resume found an archive whose commit may have been sent, and could not settle it in two passes, or the node has no archive authority; a move of a paused sandbox while the store of a live mount lacks a change | `owner_unavailable` (503, retryable) |
| `not_held` | A kill of an ended row: the node holds no run | (resolution reads the row or the anchor) |
| `disk_version_not_found` | A disk version that is not on this node: never taken, deleted, past its end time, another tenant's, or of an ended sandbox. "The sandbox is not here" is `not_here`, which alone makes the API server look for another owner | `not_found` (404) |
| Every placement `RejectionCode` ([schemas/placement.proto](schemas/placement.proto)) | A node refused a placed create | The scheduler places again; when no node admits before the deadline, `capacity_unavailable`. Four keep their own meaning: `invalid_request` fails the create `invalid_request`, `disk_version_not_found` fails it `not_found` without another node being tried, `snapshot_not_ready` answers `snapshot_not_ready`, `create_cancelled` ends a cancelled attempt |

### The node's answers on the wire

A node answers an error [with a message and a public detail](#what-a-peer-says-to-a-tenant), and with `Retry-After` in whole seconds,
at least 1, on a retryable one. Its HTTP mapping:

| Node error | Code | Status | Retryable |
|---|---|---|---|
| Invalid request; `start_failed` (the application's start, its readiness, or an aborting hook) | `invalid_request` | 400 | no |
| An unsupported combination; `infeasible` on a node asked directly | `unsupported_combination` | 400; 409 | no |
| Not found (sandbox, operation, template) | `not_found` | 404 | no |
| A conflict, a stale fence or run, a claimed snapshot, a template name held for other content | `lifecycle_conflict` | 409 | no |
| Archived; a sandbox that resumes only when asked | `explicit_resume_required` | 409 | no |
| An idempotency conflict | `idempotency_conflict` | 409 | no |
| A capture that the mounts, disks or devices do not allow | `not_capturable` | 409 | where its reason is a busy holder |
| Capacity, the warm ceiling, busy, a spent budget, a create's host fault, `build_spoiled` | `capacity_unavailable` | 503 | yes |
| An admission cancelled, expired, fenced | `attempt_cancelled`, `attempt_expired`, `lifecycle_conflict` | 409 | no |
| A fault, an artifact or remote process unavailable, an origin error other than integrity | `artifact_unavailable` | 503 | yes |
| Recovering, a take in flight, the network unavailable to another operation than a create, mounts not reconciled, an archive settling, a store refusing writes | `owner_unavailable` | 503 | yes |
| `guest_not_ready` of a create, whose VM ended with it | `sandbox_not_ready` | 422 | no |
| `guest_not_ready` of another operation | `operation_outcome_ambiguous` | 503 | yes |
| `ambiguous` | `operation_outcome_ambiguous` | 500 | no |
| `snapshot_not_ready` | `snapshot_not_ready` | 503 while being prepared, else 409 | while being prepared |
| `snapshot_not_restorable` | `snapshot_not_restorable` | 503 | yes |
| A terminal publication failure | `publication_failed` | 409 | no |
| An origin's content that does not hash to its name; a driver error; a VM operation not proven `not_applied` | `internal` | 500 | no (a VM operation applied or indeterminate: yes, to reconcile) |

A take that names another incarnation is refused `owner_unavailable`, retryable.

## Node refusals in placement

A node's refusal of a placed create is typed: a closed code, a phase, and an optional subject (a
template, an origin, an artifact). A verdict (`infeasible`, `not_restorable`) is remembered against
its subject; a fault (`node_fault`) or a busy answer (`node_busy`) weighs in the node's fault score
([control-plane/scheduling.md](../control-plane/scheduling.md#fault-scores-and-refusal-memory)).

## Side-effect dispositions

Every node operation and every VMM driver call reports one disposition:

| Disposition | Meaning | Caller's action |
|---|---|---|
| `not_applied` | Nothing changed | May retry by its cause |
| `applied` | The effect happened | Done |
| `still_running` | The VM survived a failed capture | Read the capture failure table ([lifecycle/snapshot-fork.md](../lifecycle/snapshot-fork.md#capture-failure)) |
| `gone` | The VM no longer exists | As the table says |
| `indeterminate` | The effect may have happened | Keep the resources; reconcile; never release on a guess |

## Data-plane errors

The public ingress and owner ingress answer a client the error body with these codes, and no other. The owner's marked `421 not_here`
([node/network/ingress.md](../node/network/ingress.md#the-order-of-checks)) is an answer to the public ingress only, which passes to the next candidate or
answers `503 owner_unavailable`; it never reaches a client.

| Status | Code | Retryable | Meaning |
|---|---|---|---|
| 400 | `invalid_ingress_request` | no | A malformed request or route, an upgrade on the SDK route, a second `Authorization` |
| 401 | `invalid_capability` | no | No ticket, a bad signature, an unknown key |
| 401 | `capability_expired` | no | The ticket expired |
| 401 | `unsupported_capability_version` | no | Another claims version |
| 403 | `capability_scope_denied` | no | The ticket's profile, sandbox or port does not cover the request; a refused SDK path |
| 403 | `sdk_port_needs_sdk_origin` | no | The SDK daemon's port on the path origin |
| 404 | `not_found` | no | No such sandbox |
| 409 | `explicit_resume_required` | no | A paused sandbox that traffic may not wake |
| 409 | `owner_unresolved` | no | Archived, as an API server answered |
| 409 | `unsupported` | no | A desktop route on a guest that has no such desktop, or no program for it |
| 409 | `guest_refused` | no | A desktop's helper refused the request: the element is gone or is another one now. The message is the guest's |
| 410 | `gone` | no | Deleted, as an API server or the owner answered |
| 429 | `connection_limit` | yes | A replica's, a node's or a sandbox's connection bound, or a sandbox's bound of agent streams |
| 503 | `restoring` | yes | A restore of the sandbox is on its way, as an API server answered; `Retry-After` is the server's |
| 503 | `owner_unavailable` | yes | The owner or the guest cannot be reached, or drains; `Retry-After: 1`, or what an API server said |
| 503 | `route_closed` | yes | The SDK route is closed while the daemon starts; `Retry-After: 1` |
| 504 | `outcome_unknown` | yes for `GET`, `HEAD`, `OPTIONS` and `TRACE` and for a read of a desktop's elements, with `Retry-After: 1`; no for every other request | The request went to the owner, or from the owner to the guest, and no answer head came: it may have run |

On the SDK origin the public ingress says these errors in the SDK's words, with the native code beside
([contracts/e2b-facade.md](e2b-facade.md#errors-on-the-sdk-origin)).

**`owner_unavailable` says that nothing of the request reached a guest**, so every method may be sent again; a request that may have
run is never answered with it. The SDK maps `outcome_unknown` to `operation_outcome_ambiguous`, and `guest_refused` to `lifecycle_conflict`.

## Vectors

`vectors/errors/codes.valid.json` lists every public code with its status and retryability, so a
client, the facade and the server check one table; the data-plane codes are this page's second table.
