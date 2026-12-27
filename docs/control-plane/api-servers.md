# API servers

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | One API server replica: its routers and credentials, its tasks, its boot from the store or a boot snapshot, its reload, hot-path concurrency rules, rate limits, health and configuration |
| Owner area | control-plane |
| Depends on | [control-plane/README.md](README.md), [contracts/api/README.md](../contracts/api/README.md), [control-plane/scheduling.md](scheduling.md), [control-plane/facts.md](facts.md) |

## One server, every route

The API server has no roles: one binary serves every route on one listener, and every replica is the same as every other.

| Router | Credential | Routes |
|---|---|---|
| Public tenant API | Tenant bearer | `/v1/...` |
| E2B facade | Tenant E2B key | The facade's calls under its path prefix |
| Node routes | Node identity | Registration, archive commit, handoff, abandon and fail, archive object index, peer discovery, network-policy content and catalog sync |
| Metrics | Metrics scraper | `/internal/v1/metrics` |
| Data plane | Data-plane service | The node table, owner resolution |
| Warm controller | Warm controller | `/internal/v1/warm-stock:{resolve,create,list,kill}` |
| Migration and lost nodes | Migrator | `POST /internal/v1/migrations`, `/internal/v1/sandboxes/{id}:recover`, `/internal/v1/nodes:heard` |
| Migration and evacuation | Migrator or operator | `/internal/v1/migrations/{id}` and its verbs, `/internal/v1/evacuations` |
| Health | None | `/healthz`, `/readyz`. The internal listener's `/readyz` answers `{state, nodes_admitted, nodes_reported}`: how many admitted nodes stated what they hold since the replica started, which does not change the status; the public one answers a word alone |

**The gate of a router.** Each router stands behind the gate of its credential, and a gate reads the request's head only. It
proves the caller, and for a tenant it also checks the policy and the budget of the route's group. It then hands the caller and
the body rules to the handler. A refused request (`401`, `403`, `429`) is answered with its body unread; over HTTP/1 the answer says
`Connection: close`, since the rest of the body cannot be told from a next request. A public route takes its group and its body
limit from one table, and a route without a row there serves nobody. A walk over both contracts in the tests calls every route
without a credential and with each wrong one.

**Request bodies.** A handler reads its body after the gate, whole, by three bounds:

| Bound | Value | Past it |
|---|---|---|
| The route's limit | 64 KiB; 1 MiB for a create, a fork, an environment, a policy, a warm profile, a toolkit or a template's startup, and for the services' calls; 8 MiB for a template's registration and a node's calls | `413 invalid_request` |
| The memory of all bodies | `api.body_memory_mib`; one tenant has at most a quarter of it, the nodes together another, the services another | `429 rate_limited` past the share, `503 capacity_unavailable` past the whole, with `Retry-After: 1` |
| Time | 30 s, and 1 s more for each 64 KiB that arrived | `408 invalid_request` |

The memory is taken as the body arrives, in steps of 64 KiB, and given back when the body is decoded. A create that waits for its
sandbox holds none of it.

**Connections and open requests.** Each connection and each open request holds memory and a descriptor, so each has a bound:

| Bound | Value | Past it |
|---|---|---|
| Connections of a replica | `api.max_connections` | The next one waits in the kernel's queue |
| Connections of one client address (an IPv4 address, an IPv6 network of 64 bits) | `api.max_connections_per_address`; none for a peer with a certificate of the cell, nor behind a trusted proxy | Closed |
| The head of a request | 10 s from its first byte, 32 KiB | Closed; `431` |
| A connection without a request | 120 s | Closed after its last answer |
| An answer the client does not take | 60 s | Closed |
| HTTP/2 | 128 requests a connection; a ping every 30 s, answered in 10 s | Refused by the protocol; closed |
| Requests a tenant has open at a replica | `rate_limits.max_in_flight`, one count for creates and one for the rest | `429 rate_limited`, `Retry-After: 1` |
| Requests of all tenants open at a replica | `api.max_in_flight` | `503 capacity_unavailable`, `Retry-After: 1` |

A create is open while it waits for a node and a guest, so creates have their own count: a tenant whose creates all wait still reads, pauses and
deletes. A request counts until its client has taken the answer or gone. Node and service calls count in neither bound: a node commits its archives
while tenants overload the replica. Event streams have [bounds of their own](../contracts/api/README.md#synchronous-answers-and-operations). A replica raises its limit
of descriptors to the hard limit at the start, and refuses to start where that is below what its connections and nodes may need.

**What the log says of a request.** One line at the answer's head: the request ID, the operation, the tenant, the sandbox its path names, what it made, the
code, the status and the time. It is a warning for a `5xx` and for a read that took more than 10 s, `info` for a change and `debug` for any other. At most 1,000
such lines above `debug` are written in a second; the next one says how many were held back. A peer's own words about a failure stand in a
line of their own, with the same request ID ([contracts/errors.md](../contracts/errors.md#what-a-peer-says-to-a-tenant)). The series are in
[operations/metrics.md](../operations/metrics.md#control-plane).

**An identifier in a path.** The first act of a route is to parse each identifier its path holds into its typed form: no text of
a request goes on. A sandbox, operation or template name that does not parse is absent (`404 not_found`), as another tenant's is;
a snapshot, toolkit or warm-profile ID that does not parse answers `400 invalid_request`. A snapshot or toolkit ID states its
tenant, so a delete of another tenant's answers `404` without a store call. The path of a call to the store or a node is built
part by part, each value percent-encoded as one segment or one query value: a value never moves the caller's tenant out of
the query.

`/readyz` answers ready when the placement engine can run a round, which needs one live admitted node. A replica that stops answers it with
`503` and serves everything else on for `api.lame_duck_secs`. Give the load balancer of the tenants a probe whose period is shorter than that.
`/readyz?exclude=nodes` leaves the live node out of the condition; any other `exclude` answers `400`. A balancer that nodes register through asks this one, as
the Kubernetes manifest does: else the first node of a cell waits for a ready replica, and the replica for a live node.

**A stop** has four steps, and a second signal goes straight to the last:

1. `/readyz` answers `503`, event streams end, and each HTTP/1.1 answer tells its client to open another connection. Everything is served, for `api.lame_duck_secs`.
2. The replica accepts no connection, and each open one ends with its last request.
3. It waits for the open requests, for `api.stop_drain_secs`: longer than `placement.create_wait_timeout_secs`, so that no create is cut.
4. It cuts what is left, as if those clients had gone, and waits for at most 5 s until each sandbox their creates left is killed. A pause or a resume that is
cut goes on at its node, and the client's repeat with the same idempotency key gets its answer.

Give the process the sum of the three waits and 5 s more to stop: 90 s with the defaults.

## Tasks

| Task | What it does |
|---|---|
| Node registry watch | Keeps [the node table](#the-node-table) every second; registrations and fencing only |
| Fact streams | Holds one fact stream to every node of the table ([control-plane/facts.md](facts.md)); without `[tls]` none is dialled |
| Roster claims | Reads the anchors of restored sandboxes that a roster claims ([control-plane/anchors.md](anchors.md#writers)) |
| Directory keeper | Renews and prunes the directory by the rosters ([control-plane/anchors.md](anchors.md#writers)) |
| Placement step | The engine, the supervisor of the placement channels and the applier of the nodes' reports ([control-plane/scheduling.md](scheduling.md#where-placement-runs)) |
| Policy refresh | Polls the tenant policy snapshot every 5 s with the held revision as `If-None-Match`, and does nothing else: no other store call delays a revocation |
| Policy push | Sends the store each configured policy that differs from the one it holds ([the policy push](#the-policy-push)) |
| Tenant registration | Registers the tenants that wait for the store, 5 s to 60 s apart |
| Tools catalog | Reads the tools releases every 5 s |
| Directory writer | Sends directory changes to the derived state in batches, from a bounded queue that never blocks a request |
| Stray reaper | Ends create attempts and takes whose caller went away |
| Refill worker | Builds one warm sandbox for each successful take |
| Template catalog sync | Reads the catalog whole once, then by changes when the store names a higher generation ([templates.md](templates.md#the-template-catalog)) |
| Network catalog | Every second, syncs the network-policy versions of the tenants whose creates named one in the last 60 s, and reads the version of each tenant's `network_ceiling` that it does not know, at most 256 a second. Every start of a tenant pins its ceiling, a resume on the owner node included, so none waits for the store |
| Toolkits | Reads the toolkit list every 5 s, where it changed |
| Generation announcements | Announces each template generation the replica learned from the store through Redis, and hears those of the other replicas: a higher one wakes the catalog sync at once. An announcement names no template and grants nothing |
| Redis connector | Connects in the background when the replica started without Redis |
| Boot snapshot keeper | Writes the boot snapshot again every `boot_snapshot_interval_secs` (60) where a policy, a node, a tenant, a tools release or a known ceiling changed |
| Reloader | Reloads tenants, credentials and the node table on `SIGHUP` |

### The node table

The table has two sources. The store's registry says which incarnation of a node is registered, and where it answers. The
configuration's `nodes` says which incarnations this replica may call, and with which token. The replica keeps both and derives the
table from them, so a reload and a registry read can end in either order.

The replica reads the whole registry at its start. Then it reads the store's node watch each second, at most 256 rows after its
cursor, and a full page is followed at once by the next. A quiet cell costs one empty answer a second whatever its size. The
replica reads the whole registry again when a page does not follow from what it holds (a restored database answers a lower
revision), and every 10 minutes ± 20% to check the feed. An answer to a read that was sent before the newest one is dropped. While
the store does not answer, the replica keeps its table and asks again after 2 s, doubling to 10 s.
`agentrun_node_table_age_seconds` shows it.

A registration that this replica accepts is in its table before the node is answered.

**A registered node whose incarnation the configuration does not admit stays known.** It is never called and never placed on. Its
sandboxes are `503 owner_unavailable`, not absent, and a list names it unreached. This is the state of every replica that an operator
has not reloaded yet after a node joined or its host started again: `agentrun_nodes_unadmitted` counts them, and a value that stays
above 0 for 10 minutes means a reload that is missing or was refused.

The replica watches its tasks. When the policy refresh, the node registry watch or the directory writer ends, the replica stops
with an error and its supervisor starts it again: a replica that misses every later revocation is of no use. Every other task
starts again in place after 1 s. Each end counts `agentrun_events_total{event="task_ended"}`.

## Boot

1. Read the configuration file and every secret it names; install the tokens presented to the store and to each node.

2. Within `boot_store_deadline_ms` (10,000): read the policy snapshot, the node registry and the tools releases, register each configured tenant,
and send the policies that differ from the store's, 16 calls at a time. Write these answers to `boot_snapshot_file`, whose directory is made where it is missing. A replica that
starts with the file its cell runs writes no policy and moves no revision. A policy the store does not take in time follows in the
background.

3. When the store does not answer in time, read the same answers from the boot snapshot file and log its age and revisions; a configured tenant the file does not name
waits for the store. With no file, a replica whose call was refused asks the store again every 500 ms until that deadline: in a cell that starts, the store is up in a
moment. **After it, with no file, the replica does not start.**

4. Install each caller's credential table; connect to Redis in the background (degrading by each tenant's policy until it answers); build the placement
catalog, the fairness policy and the engine; install the admitted nodes; start the tasks; bind the listener.

**The boot snapshot file** is one line of JSON (format, time, replica, revisions, SHA-256 of the body) and the body. The replica writes
a new file with mode 0600 and renames it over the old one. It refuses a file of another format, one whose digest does not match, one
that another user owns or may write, and one above 64 MiB. By a file older than `boot_snapshot_max_age_secs` (86,400) it
answers reads and kills, and refuses each create, fork and ticket (`503`, retryable) until the store answers.

The replica takes `SIGHUP`, `SIGTERM` and `SIGINT` before it boots: a reload asked for during the boot runs after it, and a stop ends the boot.

A replica started from its boot snapshot serves as a running replica serves through a store outage, and takes the store's newer answers when it returns.

## Reload

On `SIGHUP` a replica reads its configuration and secrets again (signals that come during a reload ask for one more, of the file as it is then) and installs, **all of it or none of it**: added tenants (registered first), a new placement
policy where a tenant's weight, queue or running limits changed (checked whole before the engine takes it), new keyring tables (tenant bearers, E2B keys, epochs; node
identity and control tokens, a joining node and a node's new incarnation; the store token; service tokens), each tenant's rate limits, `placement.replicas`, and the
[ticket key](../security/keys-and-credentials.md#ticket-keys). A reload is refused
whole, and the running tables stay, when it changes any other setting (the refusal names it), brings a ticket key that the verifiers do not hold, removes a tenant, names a secret it cannot read, adds a tenant the store does not
register within `boot_store_deadline_ms`, states a tenant's authority older than the store's policy, or carries a policy the engine refuses. **Only an added
tenant makes a reload wait for the store**: a revocation or a rotation acts at once on this replica, and the changed policies follow by the policy push. A tenant that waits for
the store never fails a reload. The replica's certificate is taken apart from this, at the same signal and whenever its files change
([isolation.md](../security/isolation.md#transport-between-processes)). A pair that a start would refuse refuses no reload: the rest is installed, the old certificate stays
in use, the refusal is a warning in the log, and the files are tried again at their next change. **Every secret file has no group or other permission, is at most 16 KiB, is a regular file, and is opened without following a symlink**; a
replica refuses a start or reload that finds two identities holding one secret.

### The policy push

A replica owes the store the policies of its file until the store has taken them. The push task compares them with the policy
snapshot, sends the ones that differ, 16 at a time, and reads the snapshot again. A push the store does not answer is sent
again after 1 s, doubling to 30 s. A refusal that a retry cannot change (`auth_epoch_conflict`, `invalid_request`) is logged as an
error, counted as `policy_refused` and dropped. A newer reload replaces what is left of the older one. A store that answers from another
[feed epoch](store.md#feeds-after-a-restore) (a backup, or another database) is compared with the whole file again. Where it knows a tenant's name by another ID, that is
another tenant to a replica that runs: it refuses the tenant (`403`), logs the error, and serves the new one after a restart.

**A token of an epoch above the store's is served**: the operator rotated the tenant's tokens and the store has not taken the new
policy. The older tokens are gone from this replica's table. The settings are the store's until it takes the push. A token of an
epoch below the store's is refused. `agentrun_policies_unpushed` and `agentrun_policies_stale` (tenants whose file is older than the
store) stand above 0 while an operator has something to look at.

## Hot-path concurrency

| Rule | Mechanism |
|---|---|
| The node view is an immutable snapshot behind an atomic pointer; one writer builds the next | The node table is built again when a node of it changed, never at a contact; the directory is a tree of 256 × 256 pointers to sorted leaves (a change copies the table and one leaf) |
| A policy snapshot is replaced only by a strictly higher revision and never expires | Last-known-good holder |
| The template catalog is read without a copy | Shared records under a read lock |
| Concurrent owner lookups and template reads of one key make one call | Singleflight |
| **A create makes no store call** when the replica holds the template, the policy versions and the toolkits it names | Each is held in memory and kept current by a task |
| A take makes no Redis call | — |
| Every Redis call has one deadline (`redis.deadline_ms`, 1 ms to 1 s); every store call one (15 s) | — |
| Placement composition runs on one actor task; node commands use bounded owners | [scheduling.md](scheduling.md) |
| A restore reads its artifact's manifest from a cache, not the store | Kept 5 s (`RESTORE_READ_TTL`), at most 2,048 manifests in two generations |

**Liveness labels.** At `lost_declare_after_secs` (600) of a node's silence its sandboxes read as `lost` (a `GET` answers `503`
with a reason); at `evict_after_secs` (3,600) the node is `evicted` and its sandboxes stop counting against quota. A server
refuses to start unless evict is at least lost and at least 600 (the deadline bucket), and evict must equal the admin worker's.
Placement uses a node's facts for at most `placement_max_staleness_secs` (15, three 5 s beats). **Measured scale of one
replica** (Evidence (AgentRun), M-24, M-26, M-28; simulation and benches on a laptop, diagnostic): the engine takes 0.26 of a core at 10,000 creates a second on 5,000
nodes, and one core places 40,000 to 50,000 a second; the view and each channel's reader keep 15.6 KiB a node at 200 tenants and 100 templates.

**Call deadlines.** Every call to a node or the store takes one of these:

| Class | Deadline | Calls |
|---|---|---|
| Fast | 15 s | Every store call; node reads (get, query, environment, application, network binding, usage, diagnostics, restore status, fence restore); patch, seal of a fork source, release of an artifact, toolkit build, export reads, migration hold and release, warm listing |
| Guest read | 45 s | Sentry dumps |
| Resize | 45 s | A resize; the node has 30 s of it ([lifecycle/resize.md](../lifecycle/resize.md#what-a-resize-does)) |
| VM work | 180 s | Kill, touch and the other mutations; a peer-held artifact's hold; a handoff's prefetch; toolkit export; rollback; discard of a superseded run; cancel of a create attempt; kill of idle warm stock |
| Pause | 180 s plus the hook wait | The request's `hook_timeout_ms`, else 600,000 ms, plus 10 s |
| Resume restarting the application | 180 s plus the longest application restart (1,860,000 ms) | — |

A connect waits at most 1 s, and a node's pre-dial probe 2 s. An answer is at most 8 MiB, a network-policy sync 18 MiB.

**The network policy catalog.** Of each tenant whose creates name network policies, a replica holds the state and the content digest of
the versions they named: at most 256 a tenant and 1,024 tenants, past which what was used longest ago goes. The versions a create names
that are not held are asked for in one call for all of them (at most 16 references a call), which also brings the changes since the last
one; a tenant has one such call at a time, at most 8 tenants have one at once, and the others wait. A task syncs, every second, the
tenants whose policies a create named in the last 60 s and whose last sync is 3 s old, so their creates make no call. A create that finds
its tenant's last sync older than 5 s reads the changes first, for 1 s at most. While the store does not answer, what is held goes on: an
active version starts, one known to be retired or revoked is refused, and one that is not held is a retryable refusal. A referenced
version that is not `active` answers `409 lifecycle_conflict`, and one the tenant never had `404 not_found`: the store's answer says for each version it does
not bring which of the two it is (`missing`), and a tenant it does not know at all is `404` there.

**The toolkit catalog.** A replica holds the cell's toolkits and the hosts a build may fetch from. A task asks the store for the list every
5 s with the revision held. A create, an export or a build that names a toolkit the replica does not know, or knows as still building,
waits for a read that began after it, so a toolkit another replica made a moment ago is found; such reads are at least 250 ms apart and
one serves everybody who waits. The answer of a write this replica makes stands beside the list until a list of that revision is read.

Every internal hop is mutual TLS 1.3 on kept HTTP/2 connections (pinged every 20 s idle, closed after 3,600 s unused, given no new request after about an hour, a node's opened as soon as its fact stream answers, resumed from a session ticket), so no
request waits for a handshake ([security/isolation.md](../security/isolation.md#transport-between-processes)). Measured (M-69, shared host): p50 with one request in flight 43 us
on a kept mutual-TLS connection (about 18 us above cleartext), 325 us with a resumed handshake each request and 660 to 744 us with
a full one; at 16 in flight one HTTP/2 connection carried 33,000 to 55,000 requests a second against 5,300 to 5,600 with full handshakes.

## Rate limits

[contracts/api/README.md](../contracts/api/README.md#rate-limits) holds the groups and headers. Each replica's limiter is in its own memory and holds the
tenant's budget divided by the number of replicas; `agentrun_api_rate_limit_requests_total{group, mode, decision}` counts each checked request.

**The replicas count each other.** Every 5 s, in the background, each says in the derived state that it lives (`{prefix}:api-replicas`) and reads how many said so within
20 s, by Redis's clock. Two reads in a row that agree replace the number: a replica that comes or is killed moves the shares after at most 30 s, one that stops leaves the
count at once, and a Redis that starts again without its data moves nothing. A tenant's debt goes over to the new share, so no change gives a burst. While Redis is away the last count
stays. Without `[redis]`, and from a start until the first count, `placement.replicas` is the number, so state it right: `agentrun_api_replicas{source}` shows both, and a
warning an hour says that they differ.

## Configuration

| Section | Holds |
|---|---|
| `api` | `listen`, `transport`, `internal_listen`, `internal_transport`, `platform_certificates`, `body_memory_mib`, `lame_duck_secs`, `stop_drain_secs`, `max_connections`, `max_connections_per_address`, `max_in_flight` |
| `tls` | The replica's certificate, key and CA |
| `classes` | Each class's limits of disk, egress and flows |
| `api_server` | Replica ID, public and ingress endpoints, defaults for shape, lifecycle and network, timing bounds, boot snapshot settings |
| `placement` | Domain, create wait ceiling, return margin, node channel timeouts, `replicas` |
| `store` | `url`, `token_file` |
| `redis` | `url`, `key_prefix`, `deadline_ms`, `directory_ttl_secs` (optional) |
| `ticket` | Signing key ID and seed file, the public halves that the verifiers hold (optional) |
| `data_plane`, `warm_controller`, `migration`, `metrics_scraper` | Service token files, one token per line |
| `e2b` | `path_prefix`, `sdk_domain` (optional) |
| `toolkits` | `seal_key_file` (optional section) |
| `tenants`, `nodes` | Tenants by name with their policies, rate limits and tokens; admitted node incarnations with their tokens |
| `node_addresses` | `require_tls`, `allowed_cidrs`, `require_name` (optional section) |
| `audit` | `file`, `trusted_proxies` (optional section) |

Keys the sections above hold, with their defaults (design goals, not measured):

- `api_server.replica_id`: required and not empty; `AGENTRUN_API_SERVER_REPLICA_ID` overrides it (the Kubernetes manifest sets
the pod name). `public_endpoint` and `ingress_endpoint`: HTTP origins.

- `api_server.browser_domain`: none. The `browser_domain` of the public ingress: an ingress URL then names a host below it, one for each
port of each sandbox ([ingress.md](ingress.md#origins)). Without it the URL is a path of `ingress_endpoint`, which a browser takes for one site.

- Who shows a certificate: `api.platform_certificates` `required` or `optional`, `required` where the transport is `tls`; `api.internal_listen` none, with
`api.internal_transport` (`api.transport` where unset) ([isolation.md](../security/isolation.md#transport-between-processes)). Each listener has the bounds of open connections for itself.

- Which addresses the nodes may state ([isolation.md](../security/isolation.md#transport-between-processes)): `node_addresses.require_tls`, set where the transport of the
internal routes is `tls`; `node_addresses.allowed_cidrs` none; `node_addresses.require_name` `false`.

- The [audit file](../security/audit.md#changes): `audit.file` none, and `audit.trusted_proxies` none: the networks of the proxies whose `X-Forwarded-For` names the client.

- `api.body_memory_mib` 256 (32 to 65,536): the memory of the request bodies a replica reads at once.

- A [stop](#one-server-every-route): `api.lame_duck_secs` 5 (0 to 60) and `api.stop_drain_secs` 75 (0 to 3,600).

- What is open at once: `api.max_connections` 8,192 (16 to 1,048,576), `api.max_connections_per_address` 2,048 (0 for no bound) and `api.max_in_flight` 16,384 (1 to 1,048,576).
Lower the bound of an address where clients reach the replica directly: the default leaves room for a balancer whose few addresses hide every client.

- Defaults of a create: `default_vcpus` 2, `default_mem_mib` 2,048, `default_disk_mib` 4,096, `default_runtime_profile` `default`,
`default_ttl_secs` 3,600, and `default_network` ([operations/configuration.md](../operations/configuration.md#retention-and-the-create-wait)).

- Timing and queues: `list_concurrency` 64 (1 to 1,024) and `list_deadline_ms` 2,000 (1 to 60,000), so a list answers in about a
slow node's time and never waits out a hung one; `warm_refill_max_in_flight` 64 (1 to 65,536);
`boot_snapshot_interval_secs` 60 (1 to 86,400); `boot_store_deadline_ms` (1 to 600,000); `boot_snapshot_max_age_secs` 86,400 (60 to 31,536,000); `publication_deadline_secs`
6 hours and `pause_operation_ttl_secs` (each 1 to 86,400); `restore_lease_secs` 900 (1 to 3,600) with `restore_fence_after_ms` 2,000 below
it, and at most 60,000; `silent_target_after_ms` 10,000 (1,000 to 600,000); `archived_resume_timeout_secs` 180 (1 to 3,600); `tag_question_timeout_ms` (1 to below the 15 s fast deadline);
`directory_batch_max` (1 to 65,536) and `directory_pending_max` (1 to 1,048,576); `event_streams_per_tenant` 64 and
`event_streams_max` 4,096 (each 1 to 65,536); `ticket_ttl_secs` 300; `resizable_vcpus_max`
(1 to 32).

- What the artifact planner gives a node: `max_starting_per_node` 16 (1 to 65,536) and `min_free_disk_mib` 1 (1 to 2^30)
([scheduling.md](scheduling.md#settings)).

- `placement`: `round_interval_ms` 100; node connect and request
timeouts 5,000 ms each (the request timeout at most the create wait); `node_keep_alive_interval_ms` 10,000 and
`node_keep_alive_timeout_ms` 5,000 on the placement channels; `replicas` 1 (1 to 1,024), the number of API servers until they [counted each other](#rate-limits); `create_return_margin_ms` below `create_return_margin_from_ms`;
and what the scheduler decides by ([scheduling.md](scheduling.md#settings)).

- `ticket`: `port_tickets` (false): true once every node of the cell knows the `port` profile, for an older one refuses it. `signing_key_id` (not empty) and `signing_seed_file` (32 bytes, unpadded base64url). `verifier_keys` (`{ kid, public_key }` each, as the
ingress's `ticket_keys`; none): where it lists any, a start and a reload refuse a signing key that is not among them.

- `toolkits.seal_key_file`: 1 to 8 toolkit seal keys, each 32 bytes as unpadded base64url, separated by whitespace, the sealing one
first; the admin worker holds the same keys. Each toolkit build's operation keeps its source sealed under the first until it ends
([node/toolkits-and-exports.md](../node/toolkits-and-exports.md#build)). Without the section no source is kept, and only the caller's
retry sends a build whose send failed. A reload reads the keys again but neither adds nor removes the section.

- `classes.<class>.limits`: `disk_mib_per_sec`, `disk_iops`, `egress_mbit_per_sec`, `egress_packets_per_sec` (each a vCPU; absent is
unlimited) and `burst_secs` 30. A rate of 0 refuses the start. So does a rate whose bucket (rate × vCPUs × burst) does not fit
64 bits for the largest sandbox that a tenant may run: saturated, it would read as no limit. Beside them stand the most a create may
ask for in `limits.flows`: `new_flows_per_sec` 512 (1 to 512) and `open_flows` 4,096 (at least 1). They do not grow with the vCPUs, since
a flow costs an entry of a table that all guests of a host share. A create above one is refused with the field's name, never lowered; one
that names neither carries neither, and has the node's own.

- `nodes`: each `node_id`, `instance_uid`, `identity_token_file`, `control_token_file`; at least one node, one incarnation a node ID.

- `metrics`: `exit_file`, and `periodic.{file, interval_secs}` (at least 10). Without `metrics_scraper` nobody reaches
`/internal/v1/metrics`; without `migration` the server admits no migration.

- `redis`: `deadline_ms` 1 to 1,000, `directory_ttl_secs` 1 to 86,400, `key_prefix` 1 to 128 of `[A-Za-z0-9:_-]`.

- A tenant's defaults: `quota_mode` `off`, `quota_limit` and `quota_margin` 0, `redis_degrade` `local_rate_limit`, `archive_target`
`object_storage`, `archive_after_secs` 0, `default_class` and `max_class` `latency_sensitive`, `revoked` false. At least one
tenant; names unique; `auth_epoch` above 0; `config_revision` (absent, else above 0) the operator's version of the tenant's settings: the store
refuses a lower one, and other settings under the same one; an `approx` quota needs a `quota_limit` above 0 and `[redis]`; `e2b_key_file` only
with `[e2b]`; the accepted memory backends and roots not empty, each named once.

- An https store needs `[tls]`; `api.transport` must suit `api.listen`.

`agentrun-api-server --check` validates a file without starting, and reads no other file. `--check=full` reads what a start reads: every secret file by its rules, no
secret under two identities, the ticket and seal keys, and the certificate with its key, CA and dates. Run it with the files of the new replica before the old one stops.
