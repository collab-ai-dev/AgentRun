---
id: 14
title: "A toolkit build cannot be sent again by the worker (the source key is not kept)"
type: feature
labels: [type/feature, area/control-plane, priority/p3]
status: open
opened: 2026-12-04
milestone: M7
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

- [ ] A toolkit build whose first send fails completes without a caller retry.
- [ ] The key is never stored in the clear, never logged, and erased when the operation ends
      (tested).
- [ ] The design records the decision (security review of the stored credential).

## References

- `crates/control-plane/api/src/service.rs` (`keyless`, `create_toolkit`), `crates/control-plane/admin/src/nodes.rs`
- `docs/control-plane/workers.md`, `docs/node/toolkits-and-exports.md`, `docs/security/README.md`
- Commit `5978f41`
