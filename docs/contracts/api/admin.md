# Operator routes

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | Tenants and their policies, and the routes operators and platform services call on API servers: nodes, evacuations, migrations, tools releases, toolkit hosts, warm stock for the warm controller, the data plane's reads, and metrics; each with its credential role |
| Owner area | contracts |
| Depends on | [contracts/api/README.md](README.md), [security/keys-and-credentials.md](../../security/keys-and-credentials.md), [control-plane/store.md](../../control-plane/store.md), [lifecycle/migration.md](../../lifecycle/migration.md) |

## Roles

Every operator route takes a bearer token of exactly one role; one secret is one identity, and a process refuses to start when two roles share
a secret ([security/keys-and-credentials.md](../../security/keys-and-credentials.md)).

| Role | Routes |
|---|---|
| `operator` | Evacuations on API servers. The node snapshot, tools releases and toolkit hosts are **control store** routes of the store's admin worker role, not API server routes; `GET /internal/v1/tools-releases` also takes an API server's store token ([control-plane/store.md](../../control-plane/store.md)) |
| `migrator` | Migrations and evacuations, the admin worker's handoff round and evacuation sweep, and when a server heard a node |
| `warm_controller` | The warm-stock routes |
| `data_plane` | The node table and owner resolution, for the public ingress |
| `metrics_scraper` | `/internal/v1/metrics` |

## Tenants

**A tenant exists because an operator names it in `[[tenants]]` of the API server configuration**; no public or operator route creates
one. At boot, and at a reload that adds the name, each replica registers the name with the control store (`POST /internal/v1/tenants`
`{name}`: `201` with a drawn ID for a new name, `200` with the existing tenant), so a lost answer never makes a second tenant, and then
upserts the tenant's policy (`POST /internal/v1/tenants/policies`). A tenant ID is eight characters of `[0-9a-z]`, drawn uniformly by the
store from the operating system's random source, again on a collision, at most 8 times. A tenant leaves at a restart without it;
`revoked = true` stops serving it at once.

| Policy field | Meaning |
|---|---|
| `quota_mode`, `quota_limit`, `quota_margin` | Approximate quota over live nodes ([control-plane/scheduling.md](../../control-plane/scheduling.md#approximate-quota)) |
| `local_bucket_capacity`, `local_refill_per_second` | The per-replica admission bucket when the shared counter is unreachable (10 and 1.0 a second) |
| `archive_target`, `archive_after_secs` | Where and when a pause archives by default |
| `replica_period_secs` | Protection rounds by default ([lifecycle/protection-and-host-loss.md](../../lifecycle/protection-and-host-loss.md)) |
| `fork_max`, `sandbox_vcpus_max`, `sandbox_mem_mib_max` | Bounds of one request (100, 32, 65,536) |
| `data_disk_gib_max`, `disk_version_keep_last_count` | The most GiB that a sandbox's data disk and the space of its disk versions take together (64; 0: neither), and the newest disk versions that stay where a create's rules name neither a count nor a time (100; 0: none filled in) ([api/sandboxes.md](sandboxes.md#disk-versions)) |
| `durable_disk_version_gib_max`, `durable_disk_version_max` | The most GiB that the distinct objects of the tenant's durable disk versions take at the origin (1,024), and the most of these versions (10,000); 0 in either lets the tenant have none. Checked where a version is recorded, so a lower value ends none that exists |
| `default_class`, `max_class` | Classes |
| `remote_memory`, `root` | The backends the tenant's sandboxes may use; a request narrows them, never widens (defaults: `device`; `served` and `assembled`) |
| `virt` | The kind of node the tenant's sandboxes run on: `any` (default), `hardware` or `pvm` ([control-plane/scheduling.md](../../control-plane/scheduling.md)) |
| `network_ceiling` | A policy version every selection is intersected with |
| `revoked` | Every tenant route answers `403` from the next policy poll; issued tickets run to their expiry, and its idle warm stock is ended within two rounds of the warm controller |
| `auth_epoch` | Raising it rotates the tenant's credentials: a credential of any other epoch answers `403`, a newer one too until its policy arrives; a revoked tenant answers as an unknown one, `403`. It never goes back, and a change of `revoked` or `network_ceiling` needs a higher one ([control-plane/store.md](../../control-plane/store.md#which-policy-may-replace-another)) |
| `artifact_sharing` | Whom the tenant may share artifacts with |

## Nodes

| Route | Behavior |
|---|---|
| `GET /internal/v1/nodes/snapshot` | A control store route: the authoritative admitted-node snapshot: every node with its registration, incarnation, facts freshness, fence reasons, drain state and capacity |
| `DELETE /internal/v1/registry/nodes/{node_id}/incarnations/{instance_uid}` | A control store route: retire the incarnation of a host that is gone. It answers the node and how many sandboxes end, are restored and go back to their archive; where any ends, it needs `?confirm=true` ([control-plane/facts.md](../../control-plane/facts.md#retirement)) |
| `POST /internal/v1/nodes:heard` | `{instances[1..1024]}`: how long ago this API server heard each incarnation, `silent_ms`, or null where it never did; migrator token. It is the answering server's own word, so the lost-node reap asks each one ([control-plane/workers.md](../../control-plane/workers.md#lost-node-reap)) |
| `POST /internal/v1/evacuations`, `GET .../{node_id}`, `POST .../{node_id}:cancel` | Evacuate a node: move each sandbox that can move ([lifecycle/migration.md](../../lifecycle/migration.md#evacuation)) |

A node is drained on the node itself: `POST /v1/drain` on its admin API, with the node's admin token, closes new admissions (a fence
reason) and leaves running sandboxes ([node/control-process.md](../../node/control-process.md#admission-fence)).

## Migrations

| Route | Behavior |
|---|---|
| `POST /internal/v1/migrations` | `{sandbox_id, target_node_id?, source_node_id?, on_timeout?: abort \| force_complete}` and an idempotency key: `202` with the migration; whether it moves a running or a paused sandbox follows the sandbox's state ([lifecycle/migration.md](../../lifecycle/migration.md#1-request-and-plan)) |
| `GET /internal/v1/migrations/{migration_id}` | Its state and steps |
| `POST /internal/v1/migrations/{migration_id}:abort` | Roll back where the commit has not happened |
| `POST /internal/v1/migrations/{migration_id}:advance` | Place and confirm the restore of a committed handoff; any API server, the admin worker or the migrator ([lifecycle/migration.md](../../lifecycle/migration.md#7-advance-and-confirm)) |
| `POST /internal/v1/sandboxes/{id}:recover` | Restore a replicated sandbox whose owner's incarnation is withdrawn, from its latest replica; migrator token ([control-plane/workers.md](../../control-plane/workers.md)) |

## Tools releases

These are control store routes, under the store's admin role.

| Route | Behavior |
|---|---|
| `PUT /internal/v1/tools-releases/{name}` | Stage a release: its images by system, architecture and flavor, their digests and attestations (`201`; `200` when the same; `409` when another) |
| `POST /internal/v1/tools-releases/{name}:activate` | Make it the default pin of new versions |
| `POST /internal/v1/tools-releases/{name}:retire` | No new version pins it; versions that pin it keep it |
| `GET /internal/v1/tools-releases` | Every release and its state |

## Toolkit hosts

`PUT /internal/v1/toolkits/hosts`, a control store route under its admin role, replaces the allow list of the hosts a toolkit publication may fetch from.
An entry is a lowercase host name or an IPv4 address, and allows that host alone: none below it. Another entry is refused with
`400`, and the list stays as it was.

## Warm stock

`POST /internal/v1/warm-stock:resolve`, `:create`, `:list`, `:kill`: the warm controller's calls ([control-plane/templates.md](../../control-plane/templates.md#building-and-retiring-stock)).

## Data plane reads

`GET /internal/v1/data-plane/nodes` (the node table: tag, ingress address, transport) and `GET /internal/v1/data-plane/sandboxes/{id}/owner`
(owner resolution, [control-plane/ingress.md](../../control-plane/ingress.md)). Both are reads that answer from the replica's view.

## Metrics

`GET /internal/v1/metrics`: the replica's metrics in the Prometheus text format ([operations/metrics.md](../../operations/metrics.md)).
