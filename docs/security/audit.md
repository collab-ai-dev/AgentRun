# Audit

| Field | Value |
|---|---|
| Status | Normative. Proposed target design; no implementation exists. |
| Scope | What the system records about tenants' actions and flows: egress audit, operation records, request logs, and their limits |
| Owner area | security |
| Depends on | [node/network/egress-workers.md](../node/network/egress-workers.md#egress-audit), [operations/metrics.md](../operations/metrics.md#logs) |

| Record | What it holds | Where | Never holds |
|---|---|---|---|
| Egress audit (a policy that names `metadata` or `full`) | Each flow's decision and end: sandbox, tenant, run, admission, policy, destination, name, decision, reason, bytes, duration; at `full` the HTTP header names | `<network.audit.file>.<worker>`, mode 0600, rotated at `rotate_mib` | A payload |
| Operations | Every durable operation (kind, resource, state, revisions, result or error) in the control store; every node mutation in the node's journal | The control store; the node database | Secrets, environment values |
| Request logs | Route, tenant, sandbox, status, code, request ID, duration | Each API server's log | Request bodies, headers carrying credentials, query strings of the ingress |
| Ingress logs | Upgrade failures, stream ends, byte counts, fixed error categories | The network process's log | Headers, credentials, payloads |

A node with no audit file refuses a sandbox whose policy audits. **Limits**: ICMP, and exec, file and port operations through owner ingress, are not recorded in the egress audit; a
record that finds the audit queue full is dropped and counted; nothing makes a file tamper-evident (shipping logs to an append-only store is the operator's).
