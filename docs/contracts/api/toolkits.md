# Toolkit routes

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The public routes on toolkits: publish, read, list, delete and distribution |
| Owner area | contracts |
| Depends on | [contracts/api/README.md](README.md), [node/toolkits-and-exports.md](../../node/toolkits-and-exports.md) |

| Route | Body | Answer |
|---|---|---|
| `POST /v1/toolkits` | `source{url, endpoint?, region?, access_key_id?, secret_access_key?, session_token?}`, `format` (`directory`, `file`, `tar`, `tar.gz`, `zip`), `extract?`, `owner?{uid, gid}`, `pushed?`, `description?`; idempotency key | `202` with the toolkit (`building`) and its build operation |
| `GET /v1/toolkits` | `cursor`, `limit` | The caller's toolkits, from the replica's catalog |
| `GET /v1/toolkits/{toolkit_id}` | — | One toolkit: `state` (`building`, `ready`, `failed`), its image digest and size, `pushed`, `description`, and for a failed one `error`: why, as its operation says |
| `DELETE /v1/toolkits/{toolkit_id}` | idempotency key | `200` with the final record; a building toolkit is a retryable `409`; running sandboxes keep the image they hold |
| `PUT /v1/toolkits/{toolkit_id}/distribution` | `pushed`; idempotency key | `200`: whether nodes hold the image ahead of starts |

**The source key is taken out of the request before anything else reads it**, reaches the building node, and no record keeps it or the
URL's query in the clear: where the cell holds toolkit seal keys, the build's operation keeps the whole source sealed, for the admin worker
to send the build again, until the operation ends. The source is read over TLS from one host, which must be on the operator's allow list:

| Source | Host | Refused with `400` |
|---|---|---|
| `https://host[:port]/path?query` | `host` | A user in the address; an `endpoint` beside it; half a key |
| `s3://bucket/key` or, for the format `directory`, `s3://bucket/prefix` | The host of `endpoint`, an `https://` URL | No endpoint; an endpoint with a user, a path or a query; a query or a fragment of its own; a `%` that starts no escape; no key where the format is not `directory`; half a key |
| Anything else, `http://` too | | Always |

The name of a bucket is no host, so it is never put on the list. A key or prefix may be written as it is, and `%XX` stands for a
byte of it: `?`, `#` and `%` are `%3F`, `%23` and `%25`. A prefix ends at a `/`, written or not: `s3://b/kits` lists nothing of
`kits-old/`. One that lists no object fails its build. `extract` (true where it is absent) belongs to an archive, and is refused with
`400` beside `directory` and `file`. A tenant holds at most 5 toolkits; an image is at most 20 MiB.

**`pushed` has one budget, at the publication and at the distribution route alike**: past the operator's number of pushed
toolkits of a tenant or of the cell, or of their bytes ([operations/configuration.md](../../operations/configuration.md)), the
request is refused as `quota_exceeded` and nothing is published. An image counts once, however many toolkits have its digest;
one that is still built counts as 20 MiB, so a build that was accepted fits when it settles; a failed one does not count.
