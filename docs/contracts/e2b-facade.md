# The E2B facade

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The E2B-compatible REST facade that an API server mounts, the envd surface the guest serves to the E2B SDK, the data-plane path of an SDK call, the supported method and error matrix, and how a release of the SDK is qualified |
| Owner area | contracts |
| Depends on | [contracts/api/README.md](api/README.md), [contracts/api/sandboxes.md](api/sandboxes.md), [contracts/errors.md](errors.md), [contracts/tickets.md](tickets.md), [node/network/ingress.md](../node/network/ingress.md), [guest/linux-agent.md](../guest/linux-agent.md#the-sdk-daemon) |

## Target

The facade is compatible with the public E2B Python SDK release **`e2b==2.26.0`** (PyPI, uploaded
2026-06-06; wheel `e2b-2.26.0-py3-none-any.whl`, SHA-256
`55cdb88b30d3026084fff862275815d88ffd37665814f73f09beea9c057de5bc`) and with the JavaScript SDK release
**`e2b@2.28.0`** (npm, of the same day). It is compatible with the
public E2B SDK, not with any other product's API. Other SDK releases are candidates until the
qualification suite below passes against them in both targets.

Evidence (sandbox-lab): observed code and a recorded live run of the same suite against 2.26.0,
33 of 33 cases on a dual-stack cell. The runs against this facade are in [Qualification](#qualification).

## Shape

- An API server mounts the facade under `e2b.path_prefix` on its public listener. An SDK points
`E2B_API_URL` at the public endpoint plus that prefix.

- The facade holds no state but the [named creates](#named-creates) of the last minutes, and adds no network hop: each call runs the native operation in
process through the API server's service layer.

- The SDK reaches a sandbox's daemon at `https://{port}-{sandbox_id}.{e2b.sdk_domain}`. A
sandbox ID is 47 characters, so the label fits one DNS label of 63 characters
([contracts/identity.md](identity.md#sandbox-id)). The public ingress needs a wildcard
certificate for `*.{sdk_domain}` on port 443.

- Middleware order: a body limit of 64 KiB on every route (it bounds a create's whole body, so a facade create carries less environment than the
native 128 KiB allows; a larger body answers `413`, before authentication where its length is declared, else after it, when it is read); authentication; a `501` fallback for an unserved path
or method (after authentication, so an unauthenticated unserved path answers `401`); the
per-tenant rate limit, on served routes only.

- Request bodies refuse unknown fields. Every extractor rejection answers `400` in the E2B body.

## Authentication

| Item | Rule |
|---|---|
| Header | `X-API-Key` (the SDK sends `X-API-KEY`; header names are case insensitive) |
| Key format | `e2b_` followed by 64 lower-case hexadecimal digits |
| Key to tenant | 1 to 4 keys per tenant, one a line of the tenant's `e2b_key_file`, so that a new key works before the old one is withdrawn ([the steps](../operations/runbooks.md#rotate-a-credential)). A key is looked up by its SHA-256 digest beside every other credential of the process, whatever their number. It authorizes what the tenant's bearer token does, under the same credential epoch, on the facade's routes alone: a bearer opens none of them, and a key none of `/v1`. |
| Reload | Keys load at start and on `SIGHUP`. A duplicate key, or a key equal to any other identity's token, refuses the load. |
| Stale epoch or revoked tenant | `403` |

## Routes

Each served call maps to native operations of [contracts/api/sandboxes.md](api/sandboxes.md).
The facade mints a fresh native key `e2b-{uuidv7}` for each native mutation it makes. The one key that a client may send is that of a
[named create](#named-creates).

| Method and path | Request | Response | Native operations | Retry behavior |
|---|---|---|---|---|
| `POST /sandboxes` | `NewSandbox` ([fields](#create-fields)) | `201 Sandbox` | Template lookup; `sandboxes.create` (waits for ready); `tickets.issue` for port 49983, TTL 86400 s | A retry creates another sandbox. A refusal names every `sandbox_ids` attempt it may have left. If the ticket issue fails, the facade kills the sandbox and answers the error; if the kill fails too, the answer is a `500` that names the sandbox, which no release of the SDK sends again. |
| `POST /v2/sandboxes` | `NewSandbox` | As `POST /sandboxes` | The same create, for a release from 2.51.0 on, which sends it here. An absent `timeout` is 300. `cpuCount` and `memoryMB` name [its size](#size-of-a-create); `pausedRetentionSeconds` is `400` unless it is null | With an `Idempotency-Key`, [safe](#named-creates); without one, as `POST /sandboxes` |
| `GET /v2/sandboxes` | Query `metadata`, `state` (repeated or comma-separated: `running`, `paused`), `limit` 1 to 100 (default 100), `nextToken`; any other parameter `400` | `200 [ListedSandbox]`, header `X-Next-Token` | `sandboxes.list` with a label and a state filter, [whole or refused](#list-rules) | Read |
| `GET /sandboxes/{id}` | — | `200 SandboxDetail` | `sandboxes.get`; `tickets.issue` | Read; a fresh ticket on every call |
| `DELETE /sandboxes/{id}` | — | `204` | `sandboxes.kill` | A second kill answers `404` |
| `POST /sandboxes/{id}/pause` | Empty, or `{"memory": bool, "requireHealthyGuest": bool}`; the second, true, is `400`: a pause here says nothing of the daemon's health | `204` | `sandboxes.pause` with `memory` false mapped to a filesystem-only pause. The native pause and, where it answers `202`, the archive share one wait of 50 s; then `503`, and the pause goes on: a guest's hook may take ten minutes, and the next call finds the pause under way or done. A native `409` is [settled by the sandbox's state](#a-refused-pause). | Each pause is its own. A second pause of a sandbox its node holds paused answers `204` (the native pause answers the record); of an archived sandbox, the native `explicit_resume_required` answers `409`, which the SDK reads as success. |
| `POST /sandboxes/{id}/connect` | `{"timeout": u32}`, required | `200` if it was running, `201` if it was resumed; `Sandbox` with a fresh ticket | `sandboxes.get`. Its [SDK daemon](#connect) is judged before anything changes. If pausing or archiving: poll with a backoff from 50 ms to 1 s for up to 50 s, then `503 owner_unavailable`. If paused: `sandboxes.resume`. If restoring: join it with `sandboxes.resume`. A resume that outlasts the same 50 s answers `503 owner_unavailable` and goes on; the next connect joins it. Then [extend](#connect-extend). A sandbox whose state changes under the call is [read again](#connect). | Safe to repeat: extend never shortens |
| `POST /v2/sandboxes/{id}/connect` | Empty, or `{"timeout": u32, "memory": bool, "cpuCount": u32, "memoryMB": u64}`; `timeout` is 300 by default | As `POST /sandboxes/{id}/connect` | The same connect, for a release from 2.51.0 on. The others say [how a paused sandbox resumes](#connect) | Safe |
| `POST /sandboxes/{id}/timeout` | `{"timeout": u32}`, 0 refused | `204` | `sandboxes.get` (a paused sandbox answers `404` "is paused"); `sandboxes.patch` of the lifecycle `ttl_secs` where it differs; `sandboxes.touch`. A change refused because the state moved on is made once more after another read, which says whether the sandbox paused or ended | Moves the deadline to now plus `timeout`, sooner or later |
| `GET /sandboxes/{id}/metrics` | Query `start`, `end` (must parse as integers; ignored); any other parameter `400` | `200 [SandboxMetric]`, always one element | `sandboxes.usage`, which the owner node reads from the guest daemon's metrics | Read |

Every other route of the 2.26.0 client answers `501` with
`{"code": 501, "message": "<METHOD> <path> is not served by this deployment"}`. This covers the v1
list, `GET /sandboxes/metrics`, logs, refreshes, `POST /sandboxes/{id}/resume`, snapshots
(`create_snapshot`), `PUT /sandboxes/{id}/network` (`update_network`), and every `snapshots/`,
`tags/`, `templates/` and `volumes/` route. A `501` spends no rate budget.

### Create fields

| E2B field | Translation |
|---|---|
| `templateID` | `name`, `owner/name`, or either with `:N`, N ≥ 1, a version (the E2B spelling, which the facade turns into the native `owner/name@N`). A bare name is the caller's own template. Anything else, `base:latest` included, is `400`. |
| `timeout` | The TTL in seconds. Absent is 15. 0 is `400`. At most 604800. |
| `autoPause` | `on_expiry: pause`; otherwise `kill` |
| `autoPauseMemory: false` with `autoPause` | `expiry_pause_kind: filesystem_only` |
| `autoResume.enabled` | `auto_resume`; absent is false |
| `metadata` | Labels, at most 128. An empty map is absent. |
| `envVars` | The sandbox environment under the native rules: at most 128 entries; names `[A-Za-z_][A-Za-z0-9_]*` of at most 256 bytes; values of at most 32 KiB; 128 KiB in total. Reserved names are refused ([guest/linux-agent.md](../guest/linux-agent.md#environment)). They are laid over the template's own, whether the create boots, restores a startup checkpoint or takes warm stock, and the bounds hold for the two together. An empty map is absent, so the template's apply. |
| `allow_internet_access`, `network.allowOut`, `network.denyOut` | One inline egress policy ([Egress translation](#egress-translation)) |
| `network.allowPublicTraffic`, `secure` | Accepted and ignored: the daemon always requires its credential |
| `network.maskRequestHost`, `network.rules`, `mcp` | `400`, naming the field. An empty map of `network.rules` or `mcp` asks for nothing and is served |
| `volumeMounts` | At most 16. Each `name` is `<provider>://<volume>[/<subpath>][?secret=&access=read_only\|exclusive\|shared_write&cache=&cache_secs=&cache_lookups=all\|positive&hold_budget_ms=]`, each option at most once, mounted as a live mount `vol<i>` over NFS that remounts on resume ([node/mounts.md](../node/mounts.md)). `cache_secs` and `cache_lookups` are the mount's `cache_secs` and `cache_lookups`; `hold_budget_ms` is the sandbox's `live_fs.hold_budget_ms`, one value: two mounts that name two are `400` naming the second and "one value". The ranges, and whether the mount is cached, are the native create's rules. Slashes at the end of the subpath are dropped, so `nas://vol/` is the volume's root; an empty segment inside it is `400` |
| any unknown field | `400`, whose message names the field and the qualified release; the replica counts it (`agentrun_e2b_unknown_fields_total`) and logs its name once: the first sign of a client with a later release |

The template version must run the SDK daemon (`start.envd: true`); otherwise `400` naming envd. One whose pinned tools image names no release of the
daemon is `400` too, before any native create: the SDK parses the release in the answer, when the sandbox would run already.
The start is a restore where a startup checkpoint of the version is ready under the cell's default guest network and a node that takes
creates restores it, else a boot; `agentrun_e2b_starts_total{from}` counts each and why it was a boot. A failed restore never falls back to
a boot.

The SDK's commands and its files run in the template's image, not in the tools, as the account that the call names, else the start's `user`, else
the daemon's default. [What the daemon needs from an image](#what-the-daemon-needs-from-an-image) says what the image holds for them, and what
happens without it.

`Sandbox` answer: `templateID` (the template version's artifact ID), `sandboxID`, `alias` (the
`templateID` as sent), `clientID` `""`, `envdVersion` (the daemon release the version pins),
`envdAccessToken` (a data-plane ticket for port 49983), `domain` (`sdk_domain`).
`trafficAccessToken` is never set.

### Size of a create

| The version | A create that names another size than its start has |
|---|---|
| Has no ready startup checkpoint | Boots at that size |
| Has one, and boots too | Boots at that size instead of the restore, which is slower; `agentrun_e2b_starts_total{from="other_size"}` counts it. What the create leaves out stays as the start has it |
| Starts from a checkpoint alone (it carries its source's memory) | `400` naming the field and the size that the version has |

A size that is the start's own changes nothing: the create restores.

### Named creates

A release from 2.51.0 on names each create of the second path by an `Idempotency-Key`, 1 to 255 of `[a-z0-9-]`, and sends it again with the same key where
no answer came.

| The key named | Answer |
|---|---|
| Nothing yet | The create runs, and goes on if its client leaves |
| The same create, which made a sandbox | `201` with that sandbox and a fresh ticket |
| The same create, which runs | It is waited for as a connect waits, up to 50 s; then `409`, `idempotency_in_progress` |
| The same create, which was refused and made nothing | Nothing is kept of it: the call runs a create |
| The same create, which may have left a sandbox | `422`, `idempotency_outcome_unknown`, with what the first answer said. It never becomes a second sandbox |
| Another create (the body differs in more than the order of its maps) | `409`, `idempotency_request_mismatch` |

The replica that served the create keeps this for 600 s from its end, 256 keys a tenant: a new key takes the place of the oldest whose create ended, and is `429` where
every one runs. Replicas share nothing of it, so a create sent again through another replica is another create: a balancer that keeps a client's connection
is what makes the key hold.

### Listed and detail fields

| Field | Value |
|---|---|
| `templateID` | The template that the sandbox's record names, `owner/name:N`. A read, a list and a connect look nothing up, so they need no control store. |
| `sandboxID`, `clientID` | As above; `clientID` is `""` |
| `startedAt` | The sandbox's creation time |
| `endAt` | The running deadline; the last change time when paused; "never" is `9999-12-31T23:59:59Z` |
| `cpuCount`, `memoryMB`, `diskSizeMB` | The size and the writable disk |
| `metadata` | Every label |
| `pausedRetentionSeconds`, `expiresAt` | Always null: a paused sandbox is never deleted by its age. A later release does not read an answer without them |
| `state` | `running` or `paused` ([State mapping](#state-mapping)) |
| `envdVersion` | From the tools release the sandbox runs, read from the replica's in-memory tools catalog (refreshed every 5 s). A read and a list show `0.0.0` for a sandbox whose release is not known or that runs no SDK daemon: the SDK does not parse it there, and a list leaves none out. A connect is [refused](#connect). |
| Detail only | `envdAccessToken`, `domain`, `lifecycle{autoResume (absent reads true), onTimeout}`. It names no `volumeMounts`, so the `volume_mounts` that the SDK shows is empty also for a sandbox that has some: the native record does not carry them |

### State mapping

| Native state | E2B state |
|---|---|
| `running`, `snapshotting`, `forking`, `rolling_back`, `resuming` | `running` |
| `creating`, `restoring` (a read only) | `running` |
| `pausing`, `paused`, `archiving`, archived, a pending restore | `paused` |
| `killing`, `quarantined`, ended, deleted | Not listed; a read answers `404` |

### List rules

- `metadata` is decoded twice (the SDK quotes then URL-encodes it): the value is split on `&`, each pair on its first `=` (a pair with no `=` has an
empty value), then the key and the value are each form-decoded twice (`+` a space, `%XX` a byte, hex in either case; the result must be UTF-8). An
empty key or a key holding `=` is `400`. Repeated `metadata` parameters add up. At most 16 labels filter; a key given two values is refused; every
label must match.

- `nextToken` is the native cursor in base64url without padding.

- A page is whole, or it is refused: a client that ends what it does not find in a list must not be told a part. A node that does not answer within the
list's deadline, and archived sandboxes that cannot be read, make it `503`. Two kinds of nodes are left out of a page and
counted in a metric: one that has been silent for longer than `api_server.lost_declare_after_secs` (counted from when the replica learned of it, where it was never
heard), whose sandboxes read as lost, and one that the replica does not admit. A sandbox created within one heartbeat may be missing.

- Archived sandboxes are listed as `paused`.

### A refused pause

The SDK reads a `409` on a pause as "it is paused already". So a native answer that would be a `409`, on the pause or while its archive is waited
for, is settled by a read of the sandbox:

| The sandbox is | Answer |
|---|---|
| `paused`, archived, or a pending restore | The native `409` |
| `pausing` or `archiving` (another pause) | Waited for within the pause's 50 s, then read again; `503` at the end |
| `killing`, `quarantined`, ended | `404` |
| in any other state: it runs on | `503` whose message says so and why the pause was refused. `Should-Retry` is the native answer's `retryable`: `false` where a process holds a mount that the pause leaves out, `true` for a handoff under way |

A pause that the guest's own hook aborts is no `409`: it is the native `400` with `Should-Retry: false`, whose message names the hook, and the
sandbox runs on.

### Connect

A connect answers what the SDK can use, or changes nothing. Before a resume or a longer deadline the replica finds the daemon release of the sandbox's
tools image in its tools catalog: an image without the daemon is `400` naming `start.envd` (the native API serves such a sandbox); an image that the
catalog does not know yet is `503` with `Retry-After: 1`.

The state can change between the read and the resume or the extension: a sandbox at its deadline pauses or ends. On `lifecycle_conflict`,
`explicit_resume_required` and `operation_superseded` the facade reads again and goes on from the new state, at most 3 times for a refusal that does not
pass by itself, and always within the connect's 50 s. The answer is `201` where the call resumed the sandbox.

A connect of the second path may say how a paused sandbox resumes. One that was paused with its memory resumes as it was: `memory: false`, and a size
that is not its own, are `400` naming the field. One whose disk alone was paused boots, at the size that the call names. A sandbox that runs, or resumes
already, goes on as it is.

### Connect extend

If `timeout` is 0 or `now + timeout` is not past the current deadline, nothing changes. Otherwise
the facade patches `ttl_secs` (this changes the policy for later resumes) and touches. A resume
first restarts the TTL the sandbox holds.

### Metrics sample

One sample taken at the call, by the owner node's `GET /metrics` on the guest daemon (with its access token, only once the daemon is ready, within 2 s), timed by
the node's clock: `timestamp` (RFC 3339 in UTC with `Z`, whole seconds), `timestampUnix` (the same second), `cpuCount`, `cpuUsedPct`, `memUsed`,
`memTotal`; `memCache`, `diskUsed` and `diskTotal` are 0 where the daemon did not report them. Missing any of `cpuCount`, `cpuUsedPct`, `memTotal`
and `memUsed` is no daemon figures, which answer `503` with `Retry-After: 1` (the native `sandbox_not_ready` as retryable; the source answered
`500` here, a defect). A paused sandbox answers `409`. There is no history.

### Egress translation

| Request | Policy |
|---|---|
| No deny entry at all, and `allow_internet_access` not `false` | No change to the default policy |
| A deny of `0.0.0.0/0`, or `allow_internet_access: false` (counted as one) | Allow only `allowOut`, or nothing; IPv4 and IPv6 both close. The allowed CIDRs are aggregated and the domains sorted and deduplicated: one rule of any transport over the CIDRs and one domain rule, or `allow.mode none` |
| A partial CIDR deny | `unrestricted` with one deny rule: the aggregated denied CIDRs less the aggregated allowed ones |
| An entry of `denyOut` that is a domain | `400`: a deny names an address or a CIDR only |
| Each entry | `0.0.0.0/0`, an address (a host prefix), a CIDR (its host bits cleared) or a domain pattern. An unspecified address is `400`, and so is a network of one under any other prefix (`0.0.0.0/8`, `::/0`): it names no host, or more than its author meant |
| A domain in `allowOut` without a deny-all | `400` with E2B's message for domains that need a block-all |
| More than 256 entries in a list | `400` |
| A default network with an inline policy of its own | Any restriction is `400`; a packet-only inspection refuses allowed domains |

## Error matrix

The E2B body is always `{"code": <HTTP status>, "message": <text>, "error_code": <word>}`; the message is for people and may change, the
[word](#error-codes) does not. `Retry-After` is sent on
`429` and `503` only. `Should-Retry: true` or `false` is on every error: whether the same call, sent again as it is,
can succeed and does nothing twice. A rate-checked answer also carries `RateLimit-Limit`, `RateLimit-Remaining`
and `RateLimit-Reset`.

| Native error code ([contracts/errors.md](errors.md)) | E2B status |
|---|---|
| `invalid_request`, `unsupported_combination` | 400 |
| `unauthenticated` | 401 |
| `forbidden` | 403 |
| `not_found`, `gone` | 404 |
| `lifecycle_conflict`, `idempotency_conflict`, `operation_superseded`, `explicit_resume_required`, `revision_gap`, `snapshot_not_ready`, `snapshot_not_restorable` | 409 |
| `not_capturable` | 400: a pause the sandbox's mounts or devices do not allow must raise in the SDK, which reads a `409` on pause as success |
| `quota_exceeded`, `rate_limited`; `capacity_unavailable` answered as 429 natively (the tenant's own queue is full) | 429 |
| Any other `capacity_unavailable`, `owner_unavailable`, `artifact_unavailable`, `restoring` | 503 |
| `create_outcome_ambiguous`, `operation_outcome_ambiguous`, `sandbox_not_ready`, `publication_failed`, `internal` | 500 |

The table is exhaustive: a native code added later fails the build of the facade until it has a row.
Another tenant's sandbox answers `404`. A sandbox ID that does not parse answers `404`. A failed
archive operation answers `503` when it is retryable and `500` otherwise. On a pause, [the sandbox's state](#a-refused-pause)
decides about a `409`.

`Should-Retry` is the native answer's `retryable`; an answer that leaves the outcome of a create open says `false`. Of the facade's own errors, `true` are:
the rate limit, a transition that outlasted the 50 s, a daemon release that is not known yet, a sample without figures, and an archive that failed in
passing. A transition that outlasted the 50 s says `Retry-After: 15`, more than what is left of the SDK's 60 s: the SDK then raises the answer, where
with less it would send the call again and end it in the middle with a timeout.

### Error codes

`error_code` says the cause in one word. A native error keeps its [native code](errors.md), with two in E2B's words: `sandbox_capacity_unavailable` for
`capacity_unavailable` and `internal_server_error` for `internal`. The facade's own:

| `error_code` | Status | Cause |
|---|---|---|
| `invalid_request` | 400 | A body, a query, a header or a value that does not hold |
| `field_not_served` | 400 | A field that this deployment does not serve, or that the qualified release does not send |
| `template_without_envd`, `sandbox_without_envd` | 400 | No SDK daemon runs there |
| `request_too_large` | 413 | The body is above 64 KiB |
| `unauthenticated` | 401 | No key, or none that is known |
| `not_found` | 404 | No such sandbox of this tenant |
| `sandbox_paused` | 404 | The call needs a sandbox that runs |
| `route_not_served` | 501 | No such route here |
| `rate_limited` | 429 | The tenant's rate, or its [keys](#named-creates) |
| `idempotency_request_mismatch`, `idempotency_in_progress` | 409 | [Named creates](#named-creates) |
| `idempotency_outcome_unknown` | 422 | [Named creates](#named-creates) |
| `sandbox_left_behind` | 500 | A create failed, and so did the kill of what it made; the message names the sandbox |
| `pause_refused` | 503 | [A refused pause](#a-refused-pause) |
| `pause_failed` | 503 or 500 | The archive of a pause failed |
| `sandbox_in_transition` | 503 | A pause or a resume outlasted the 50 s |
| `envd_release_unknown`, `envd_figures_missing` | 503 | The replica does not know the daemon's release yet, or the daemon gave no figures |

What the 2.26.0 SDK raises (evidence: the SDK's `handle_api_exception` and its sandbox API module):

| Answer | SDK behavior |
|---|---|
| Any `401` | `AuthenticationException` |
| Any `429` | `RateLimitException` |
| `get_info`, `set_timeout`, `pause` `404` | `SandboxNotFoundException` |
| `kill` `404` | Returns `False` |
| `connect` `404` | `SandboxNotFoundException` ("Paused sandbox ... not found") |
| `pause` `409` | Treated as success |
| `create` `404` (unknown template) | `SandboxException("404: ...")` |
| `create` with `envdVersion` below 0.1.0 | The SDK kills the sandbox and raises `TemplateException` |
| Any other status ≥ 300 | `SandboxException("<status>: <message>")` |

Later releases of the Python SDK send a refused call again by themselves, up to 3 times within the request's timeout, and wait for `Retry-After`. In
2.60.0, 2.64.0 and 2.68.1 `Should-Retry` alone decides where it is present, else the statuses `429`, `502`, `503` and `504` do. Earlier ones know the
status alone: 2.51.0 repeats a `429`, 2.52.0 and 2.53.1 also a `502` and a `503`. So a create that may have left a sandbox answers `500`, which none
repeats. All of these raise `ServiceBusyException` for a `503`, which is no `SandboxException`.

The JavaScript SDK reads the same answers, under its own class names (`AuthenticationError`, `RateLimitError`, `SandboxNotFoundError`,
`SandboxError`) and with timeouts in milliseconds. Two of its calls tell more: `pause` answers `false` for a `409`, and an upload or a command
goes through an HTTP client that speaks HTTP/2 where the front offers it. It finds a `404` by the member `code` of the body, so every
error of the facade carries its status there.

## The guest daemon (envd)

| Item | Rule |
|---|---|
| Daemon | The unmodified upstream E2B envd, version **0.8.0**, built statically from the public E2B infrastructure repository at its tag `2026.30` with Go 1.26.6; its digest is pinned in the tools release ([guest/boot-contract.md](../guest/boot-contract.md#tools-drive)) |
| When it runs | Only when the template version sets `start.envd: true` |
| Start | The node asks the guest agent to execute `/run/agentrun-tools/bin/envd -port 49983`, named `e2b-envd`, with a liveness check `GET /health` and no restart |
| Initialization | The node sends `POST /init {accessToken, defaultUser, defaultWorkdir, envVars}` |
| Credential | 32 random bytes per sandbox as 64 hexadecimal characters, kept in the node row only. The guest's metadata address `169.254.169.254` is answered by the guest agent with `{instanceID: sandbox ID, envID: template reference, address: "", accessTokenHash: the lowercase hexadecimal SHA-512 of the credential's 64-character text}`. |
| Protocol | Connect RPC with the JSON codec and no compression; unary calls `application/json`, server streams `application/connect+json` with 5-byte envelopes; `connect-protocol-version: 1` |
| Port | 49983 |

### What the daemon needs from an image

The daemon starts no program itself: it goes through programs of the image, and the SDK asks for a shell by its path. The platform's own agent needs
nothing of the kind, so an image that runs well without the daemon may lack one of these:

| Needed | For | Without it |
|---|---|---|
| `/bin/sh` | Every command: the daemon's wrapper | Every command fails |
| `/bin/bash` | `commands.run` and terminals | Both fail |
| `ionice`, `nice` | The wrapper, which looks for them on `PATH` | It works, and the command keeps the daemon's priority. Release 0.5.28 needs both under `/usr/bin`: without one every command fails |
| The template's user, in `/etc/passwd` | Every call of the default user | `401`: invalid default user |
| That user's home directory, or the template's `cwd` | Commands without a directory of their own | `400`: the directory does not exist |
| A quick login profile | `commands.run` starts a login shell each time | It works, and every command pays for it. A startup build measures it, and warns in the node's log above 10 ms |

An image is better without `socat`: the daemon starts one for each program that listens on the guest's loopback, and nothing here uses them.

A startup build checks this by running one command as the SDK does ([control-plane/templates.md](../control-plane/templates.md#startup-checkpoints)).
A template that is only booted, with no startup checkpoint, is not checked.

### The SDK route of the owner node

The owner's network process admits only these calls on the SDK route, as exact paths, `POST` only
([node/network/ingress.md](../node/network/ingress.md#the-sdk-route)):

| Service | Methods |
|---|---|
| `process.Process` | `List`, `Connect`, `Start`, `Update`, `StreamInput`, `SendInput`, `SendSignal`, `CloseStdin` |
| `filesystem.Filesystem` | `Stat`, `MakeDir`, `Move`, `ListDir`, `Remove`, `WatchDir`, `CreateWatcher`, `GetWatcherEvents`, `RemoveWatcher` |
| HTTP | `GET /files`, `POST /files` (the query passes through); `GET /health` |

It refuses with `403` every other path, `POST /init`, `GET /envs`, `GET /metrics`, `PUT` and
`DELETE /files`, `/files/compose`, `GET` on an RPC path, an unknown method, a percent-encoded
spelling and a trailing slash. It refuses with `400` any protocol upgrade or WebSocket, and any
`Authorization` other than exactly one `Basic`. While the daemon starts or is replaced, the route
is closed: calls in flight are cut, and a new one waits up to 2 s for the next daemon, then gets `503` with `Retry-After: 1`
([node/network/ingress.md](../node/network/ingress.md#the-sdk-route)).

`GET /health` is admitted so that the SDK's `Sandbox.is_running()` works; this is a deviation
([decisions/register.md](../decisions/register.md#deviations-from-sandbox-lab)). It neither wakes a paused sandbox nor keeps a running one from its
idle pause.

### Data-plane path of an SDK call

1. The SDK sends the call to `{port}-{sandbox_id}.{sdk_domain}` with the ticket in exactly one
`X-Access-Token` header.

2. The public ingress parses the host (case and port ignored; the label splits at its first `-`),
verifies the ticket offline for this sandbox and this port ([contracts/tickets.md](tickets.md)),
strips `X-Access-Token` and cookies, and forwards the ticket as `X-AgentRun-Capability` to the
owner node. A `cap` query is refused on this origin. Port 49983 on the path origin is refused.

3. The owner's network process verifies the ticket again, strips `Authorization` and `Cookie`, adds
back the Basic user, sets `X-Access-Token` to the daemon credential, and relays to the guest over
HTTP/1.1 through the guest agent. It removes `X-Access-Token` from the response.

4. The public ingress says every error that is not the guest's own in the SDK's words ([below](#errors-on-the-sdk-origin)).

The SDK's `E2b-Sandbox-Id` and `E2b-Sandbox-Port` headers are ignored. `E2B_SANDBOX_URL` header
routing is not served.

### Errors on the SDK origin

The SDK raises by the `code` in an error's body, which it knows as a Connect code or as a number, and by two texts of the proxy that its daemon
usually stands behind. A native code would be unknown to it or, as `not_found`, mean a missing file. So on the SDK origin, for every port, the body is
`{code, message, agentrun_code, retryable, request_id}`, and the header `x-agentrun-code` repeats the native code ([contracts/errors.md](errors.md#data-plane-errors)).
Metrics and logs count such an answer by its native status. The other origins keep the native body.

| Native code | Status and `code` | `message` | `is_running()` |
|---|---|---|---|
| `not_found`, `gone`, `owner_unresolved`, `explicit_resume_required` | `502`, `502` | `The sandbox was not found: ` and the reason | `False` |
| `owner_unavailable` of a guest port on which nothing listens, except the daemon's | `502`, `502` | `The sandbox is running but port is not open` | |
| `owner_unavailable`, `route_closed`, `restoring` | `503`, `unavailable`, with `Retry-After` | The reason | Raises |
| `outcome_unknown` | `504`, `unavailable` | The reason | Raises |
| `connection_limit` | `429`, `resource_exhausted`, with `Retry-After` | Which limit | Raises |
| `invalid_capability`, `capability_expired`, `unsupported_capability_version` | `401`, `unauthenticated` | The reason, and to connect for a new token | Raises |
| `capability_scope_denied` | `403`, `permission_denied` | What was refused | Raises |
| `invalid_ingress_request` | `400`, `invalid_argument` | The reason | Raises |

What a call then raises:

| Cause | `commands.run()`, `files.exists()` in 2.26.0 | The same in 2.68.1 |
|---|---|---|
| The sandbox does not run | `TimeoutException` | `SandboxNotRunningException` |
| The daemon or the owner is away | `TimeoutException` | `SandboxUnreachableException` |

The SDK sends a unary RPC again, up to three times, when the connection breaks before an answer, and never after an answer with a status. A daemon
that ends in the middle of an answer breaks it, so such a call may run twice; a stream is never sent again. That is the SDK's own rule for every broken connection.

**Signed file URLs are not served.** `download_url()` and `upload_url()` compute a signature from the token the SDK holds, which is a ticket and not
the daemon's credential, and the URL carries no header. Such a request answers `401` with the advice to use `files.read` and `files.write`.

## Rate limits

The facade shares the native rate groups ([control-plane/api-servers.md](../control-plane/api-servers.md#rate-limits)):

| Group | E2B calls |
|---|---|
| Create | create |
| List | list |
| Read | read, metrics |
| Delete | kill |
| Pause (a budget for each sandbox) | pause |
| Ticket | connect |
| Mutate | timeout |

## Configuration

| Key | Rule |
|---|---|
| `e2b.path_prefix` | `/` plus lower-case segments; not under `v1`, `internal`, `healthz` or `readyz` |
| `e2b.sdk_domain` | A lower-case DNS name; also set on the public ingress |
| `[[tenants]] e2b_key_file` | Only where `[e2b]` is configured; 1 to 4 keys, one a line |

## Limits

| Limit | Statement |
|---|---|
| Create wait | The native create waits up to `placement.create_wait_timeout_secs` (60) plus the template's readiness timeout, which can exceed the SDK's own 60 s request timeout. A create whose caller left is ended ([lifecycle/create.md](../lifecycle/create.md)); one whose client left between the ready sandbox and the answer is killed (`agentrun_e2b_unanswered_total`). An answer that was sent and lost on its way leaves a sandbox that the SDK never learned of, which lives its TTL; a [named create](#named-creates) sent again finds it. |
| `set_timeout` | Rewrites the sandbox's TTL policy, so a later resume restarts with the new TTL. A paused sandbox answers `404`. |
| Connect | Always resumes, whatever `autoResume` says |
| Traffic auto-resume | Only on the owner node, only with `auto_resume` true and a pause that kept memory; otherwise the SDK reads that the sandbox does not run. The public ingress never resumes, so an archived sandbox is resumed only by connect. |
| Filesystem-only pause | `memory: false` and `autoPauseMemory: false` take a filesystem-only pause; its resume boots, so processes are lost |
| Daemon credential | The ticket in `envdAccessToken` expires after 24 h; the SDK calls `connect` again for a fresh one |
| First call after a restore | The daemon's memory comes from the checkpoint page by page as it is first used, so the first call of a sandbox that was created by restore or resumed is slower than the next: 61 ms against 2.3 ms on a nested host, about 940 page faults of the guest (M-377). A create by restore waits for the daemon's initialization, which meets the same faults |
| Metadata | Cannot change after create: no route serves it |
| Browsers | Every port on the SDK origin needs a ticket in `X-Access-Token`; a browser uses the path origin's `?cap=` URL from the native ingress route instead. A page of another origin cannot call the SDK origin: the check that its browser sends first carries no ticket, and is refused |
| Resize, MCP, volumes API, snapshots, network update | Not served |

## Qualification

A release of the SDK is qualified when this suite passes against it, in two targets: a simulated
cell (the facade over an in-process simulated backend with templates `base`, `snap` and `plain`)
and a live managed cell with a guest running the pinned daemon. The suite refuses an unqualified
installed release unless it is run as a candidate, and refuses to run with `E2B_SANDBOX_URL` set.

Both targets run the same files, those of `agentrun-cp-e2b`, so a case cannot be in one and missing from the other. A target
states what it can do beside the facade, by name: `guest`, `clock` (the run moves it), `native` (the run reads the native creates), `tenants` (other
tenants' keys), `rate`, `refusals`, `snapshot`, `ipv4` and `ipv6` (an address its guests reach), `volume` and `volume-write`, `native-api`, `archive`, `file-metadata` (the
daemon keeps what an upload says of a file: 0.8.0 does, 0.5.28 does not). A case names what it needs, and a need that the target does not state is the one way to skip a case: the run says how many each absent capability cost, never
calls a skipped case passed, and refuses a capability that comes without its variables. The number of cases is recorded, so a case that is lost ends the run
too. A run of a part of the suite says so and qualifies nothing.

The JavaScript suite is one file, `js/suite.mjs`, with the cases of the Python one under the same names. It leaves the 25 cases that ask
the cell rather than an SDK (guest ports, egress, the metadata address, mounted volumes, the daemon's life) to the Python suite by name, and refuses to run
where the two lists differ otherwise.

| Group | Cases |
|---|---|
| Control plane (both targets) | create; create with no template; create from a snapshot; `set_timeout`; connect extends and resumes; a second pause; an archived sandbox in lists and its connect; kill twice; kill and pause at timeout; metrics; list by metadata, by state and by page; 3 egress shapes; an unknown sandbox; 11 refusals; the refusals of a volume name |
| Translation (simulated only) | the native create behind a request; a restore of a ready startup snapshot; a deadline to the second; the metrics' exact figures; 3 egress documents; a refused create makes no native one; a revoked tenant; another tenant's sandbox; a refused pause; a spent rate budget |
| Data plane (live only) | commands; environment variables; files and their metadata; a directory watch; a pause keeps files, environment and processes; reconnect; `is_running()`; a call that resumes a paused sandbox, and one that may not; the metadata document's ID; port 80; a restored credential; the tickets of ports; the default template; egress reach for each family |
| Daemon (live only) | a daemon that ends, hangs, or ends at rest is replaced; one that nobody talks to rests and answers the next call; a ticket ends at its time |
| Volumes (live only, with a provider volume) | a volume is mounted; it takes its access; it is mounted again after a resume; a cached one keeps its bounds and its mapped stores through a pause |
| Owed in the live target | the cases of volumes: no cell of the acceptance serves a provider volume |

A change of the pinned daemon release or of the SDK release runs the live target before it lands. The acceptance scenario
`r2.e2b.conformance`, or `r2.e2b.conformance-js` for the JavaScript SDK, is that target on one host: a cell whose node boots real guests, the public ingress behind a TLS front, and a
root image with what the SDK's commands need. It mounts no provider volume and its guests have no IPv6, so it skips the cases of both, and with daemon 0.5.28 the one of a file's metadata.
`r2.e2b.refused-pause` pauses, through the facade, a sandbox whose own hook refuses it, on the simulated backend and over real guests.

Who installs the SDK gets its newest release. So the merge gate runs the Python suite with two releases, and both must pass every
case: the qualified one, which `conformance/requirements.txt` names, and a newer one, which `conformance/requirements-newest.txt`
names. Each file states every package by its version and its digests, and nothing else is installed. The newer one is raised at least
once a month: `scripts/e2b-candidate.py --pin newest` prints its file. What came out since runs once a week in a job of its own, for both SDKs:
`scripts/e2b-candidate.py [release]...` runs the suite against the simulated cell with each release that is named (`js@` before one
of the JavaScript SDK), else with the newest of both. A release from 2.51.0 on sends a
create and a connect to paths of their own, and one before 2.68.1 began to require two members that no answer had.

| Release | Simulated cell | Live cell |
|---|---|---|
| 2.26.0, qualified | 56 of 56 cases, 2026-12-27 | 75 of 75 cases on Firecracker, daemon 0.8.0, x86_64, 2026-12-27; 22 skipped: 15 need the simulated cell, 3 IPv6, 4 a provider volume. aarch64 last ran with daemon 0.5.28, 2026-12-25 |
| 2.60.0, 2.68.1 (the newest of 2026-12-25) | 56 of 56 cases each, 2026-12-26 | not run |
| 2.38.0, 2.46.4, 2.51.0, 2.53.1 | 55 of 55 cases each, 2026-12-25, before the case of a refused pause | not run |
| JavaScript 2.28.0, qualified | 56 of 56 cases, 2026-12-27 | 57 of 57 cases on Firecracker, daemon 0.8.0, x86_64 with Node 24.18, 2026-12-27; 15 skipped, which need the simulated cell. aarch64 last ran with daemon 0.5.28, 2026-12-25 |
| JavaScript 2.38.3, 2.46.1, 2.51.0, 2.55.0, 2.62.2, 2.68.0 (the newest of that day) | 55 of 55 cases each, 2026-12-25, before the case of a refused pause | not run |
