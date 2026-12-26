# Audit

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | What the system records about who changed what and about tenants' flows: the API server's audit file, egress audit, operation records, request logs, and their limits |
| Owner area | security |
| Depends on | [node/network/egress-workers.md](../node/network/egress-workers.md#egress-audit), [operations/metrics.md](../operations/metrics.md#logs) |

| Record | What it holds | Where | Never holds |
|---|---|---|---|
| Egress audit (a policy that names `metadata` or `full`) | Each flow's decision and end: sandbox, tenant, run, admission, policy, destination, name, decision, reason, bytes, duration; at `full` the HTTP header names | `<network.audit.file>.<worker>`, mode 0600, rotated at `rotate_mib` | A payload |
| [Changes](#changes) (an API server whose configuration names `audit.file`) | Each change with its caller, its outcome and the client's address | The named file, mode 0600, rotated at 128 MiB with 8 files kept | A body, a header, a token, a ticket |
| Changes at the control store | The registration of a tenant, a tenant's policy, the retirement of a node's incarnation, the decision on a condemnation: the role that asked, the object and the request ID | Each store process's log, at `info` | Secrets |
| Operations | Every durable operation (kind, resource, state, revisions, result or error) in the control store; every node mutation in the node's journal | The control store; the node database | Secrets, environment values |
| Request logs | Route, tenant, sandbox, status, code, request ID, duration | Each API server's log | Request bodies, headers carrying credentials, query strings of the ingress |
| Ingress logs | Upgrade failures, stream ends, byte counts, fixed error categories | The network process's log | Headers, credentials, payloads |

A node with no audit file refuses a sandbox whose policy audits. **Limits**: ICMP, and exec, file and port operations through owner ingress, are not recorded in the egress audit; a
record that finds the audit queue full is dropped and counted; nothing makes a file tamper-evident (shipping logs to an append-only store is the operator's).

## Changes

An API server writes one JSON line when the answer of a call is known. `grep <sandbox ID> audit.log` then names who killed the sandbox, from where and with
what result.

| Event | Written |
|---|---|
| A public operation or one of the E2B facade that changes something, a create and an issued ticket included | Always, also when it was refused or its client left before the answer (`client_left`) |
| A call of an operator or of a platform service that changes something: a migration, an evacuation, warm stock made or killed | Always |
| The registration of a node | Always. The other calls of nodes are steps of operations, which the control store keeps |
| A reload of the configuration, with the sections that changed | Always |
| Any call refused with `unauthenticated`, `forbidden` or `rate_limited` | The first 10 in a minute for each client and code. `held_back` in the next line counts the ones left out. A scan of tokens does not fill the file |

| Field | Meaning |
|---|---|
| `at_ms`, `replica`, `request_id` | The time in Unix milliseconds, the replica, and the ID that the answer carries |
| `actor` | `kind` (`tenant`, `node`, a service's role, `replica`, `unknown`), `id`, and `credential`: the place of the token in its configured list, from 0. A rotation is over when no line names the old place |
| `action` | The contract's name of a public operation (`e2b_` before one of the facade); the method and the path of an internal route |
| `object`, `made` | What the path names, and the path of what the call made |
| `tickets` | Each ticket that the call issued, a create's first one included: `sandbox`, `profile` (`connect`, `ingress`, `port`), `port` where it opens one port, and `expires_at_ms`. Never the ticket |
| `outcome`, `status`, `ms` | `ok` or the public error code, the HTTP status, the duration |
| `peer` | The client's address. Behind a proxy of `audit.trusted_proxies` it is the last hop of `X-Forwarded-For` that is not one |

A call never waits for the file. The lines go through a queue of 8,192 to a thread of their own. A line that finds the queue full, and one that the disk does
not take, is lost and counted in `agentrun_audit_events_dropped_total`. A named file that cannot be opened refuses the start. A stop writes what is queued.
Each process needs a file of its own.
