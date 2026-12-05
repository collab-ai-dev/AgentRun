---
id: 14
title: "A toolkit build cannot be sent again by the worker (the source key is not kept)"
type: feature
labels: [type/feature, area/control-plane, priority/p3]
status: closed
opened: 2026-12-04
milestone: M7
closed: 2026-12-05
resolution: fixed in the commit on branch worktree-agent-a0a9627b4b5eca19e (the build's operation keeps its source sealed under a toolkit seal key until it ends; the admin worker sends the build again)
---

## Summary

`POST /v1/toolkits` takes the source's credentials (`access_key_id`, `secret_access_key`,
`session_token`) out of the request, records the operation without them, and sends the build with
the key to one node. No record keeps the key, so the worker cannot send the build again: a send
that fails is answered to the caller, and only the caller's retry under the same idempotency key
sends it again. Inferred from the code path, not observed: a build never delivered (for example,
the API server stops between recording the operation and the send) ends only at the worker's grace
unless the caller retries.

## Motivation

Every other long operation is driven to completion by the worker after the API server answers. A
toolkit build is the exception: its progress depends on the caller retrying, and a lost send costs
the operation.

## Current behavior

- `crates/control-plane/api/src/service.rs`: `keyless` (the recorded request, no key, no URL query
  or fragment) and `create_toolkit` (sends the build with the key; "A replay sends the build
  again (the node answers the one its operation started)").
- `crates/control-plane/admin/src/nodes.rs`: the worker reads the build's result
  (`toolkit_build`); it has no key to send a build.
- `docs/decisions/open-questions.md`, "The cell's side of toolkits and exports", "The key and the
  replay".

## Proposed solution

Keep the source key sealed for the operation's life: encrypted under the cell's keyring
(`crates/control-plane/api/src/keyring.rs`) in the operation's record, readable by the worker only,
erased when the operation ends. The worker then resends a build whose send failed.

## Alternatives considered

- Keep today's behavior (key never stored): the smallest exposure of the credential; the cost is a
  caller-driven retry.
- Have the node fetch with a short-lived credential the cell mints: needs an issuer the cell does
  not have for third-party stores.

## Acceptance criteria

- [x] A toolkit build whose first send fails completes without a caller retry.
- [x] The key is never stored in the clear, never logged, and erased when the operation ends
      (tested).
- [x] The design records the decision (security review of the stored credential).

## Resolution

The seal key is a secret of its own, not one derived from the cell's keyring: the keyring's
secrets are tokens that identities present, and one secret is one identity. The API servers read
1 to 8 toolkit seal keys from `[toolkits] seal_key_file` (a secret file, read again at a reload,
refused when it equals any token of the keyring); the admin worker reads the same keys from
`SANDBOX_TOOLKIT_SEAL_KEYS` (refused when it equals a token the worker presents). The section is
optional: without it nothing is sealed and a build behaves as before.

`agentrun-internal-api` gains the codec (`seal::SealKeys`): AES-256-GCM (`ring`, already rustls's
provider) under the first key, a random 96-bit nonce, associated data binding the seal to the
operation, the toolkit and the tenant, the key named by the first 8 bytes of its SHA-256 so a
rotation opens what an older key sealed. Neither the keys nor an error prints a key or a source.

`CoordinatorPlan` gains `toolkit_build` (in `specs/openapi/internal.yaml` first): the build as sent,
with no key and no query or fragment, its deadline fixed at the plan's acceptance plus 300 s, and
the sealed whole source. No table changes: the plan already rides in the operation's body. The
store's `save_change`, which every transition that ends an operation goes through, drops the sealed
source in the same transaction.

`POST /v1/toolkits` sends the recorded build with the caller's source; where the plan keeps a sealed
source, a send that gets no answer or a retryable refusal is answered `202` (the worker repeats it),
a final refusal is answered to the caller. The admin worker's toolkit pass, when the plan's node
(still admitted) keeps no result of the build and the worker holds the seal's key, opens the source
and sends the build (`send_toolkit_build`) until the build's deadline, past which the build fails; a
send with no answer or a retryable refusal waits for the next pass, a final refusal fails the build.
A seal under a key the worker does not hold keeps the 30 s grace.

Tests: the codec (`seal.test.rs`, 8: round trip with no secret in the sealed text, nonce freshness,
a seal moved to another build, altered and short seals, rotation, no key, key text refusals,
printing); the store (`a_toolkit_build_s_sealed_source_is_kept_while_it_runs_and_erased_when_it_ends`,
through a failure and through completion); the API server (the record holds no key, query or
signature in the clear; a retryable send failure answers `202` with the source sealed and opening
whole; a final refusal is answered; without a key a failed send is answered and a retry sends it;
the seal keys are read with the secrets and refused when shared); the admin worker (a build whose
send failed is sent again with the opened source and completes with no caller retry; a busy or
silent node is asked again; a final refusal fails it; past the deadline nothing is sent; a key not
held keeps the grace; a lost lease sends nothing; the environment's keys). The decision and the
security review are recorded in the design's open questions on the node, "The cell's side of
toolkits and exports", "The key and the replay".

## References

- `crates/control-plane/api/src/service.rs` (`keyless`, `create_toolkit`), `crates/control-plane/admin/src/nodes.rs`
- `docs/control-plane/workers.md`, `docs/node/toolkits-and-exports.md`, `docs/security/README.md`
- Commit `5978f41`
