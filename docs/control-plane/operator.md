# Kubernetes operator

| Field | Value |
|---|---|
| Status | Normative. Proposed target design; no implementation exists. |
| Scope | `agentrun-operator`: a cold-path intent adapter from Kubernetes resources to the public API: its resources, identity, immutability, requeue, conditions, permissions, and the Kubernetes manifests of the control plane and the data plane |
| Owner area | control-plane |
| Depends on | [contracts/api/README.md](../contracts/api/README.md), [operations/units-and-manifests.md](../operations/units-and-manifests.md) |

## What it is

The operator turns Kubernetes objects into calls on the **public API**, with one tenant's bearer token. **It never calls a node, never joins placement,
and Kubernetes holds no runtime state**: a sandbox's truth is its node's.

| Resource | Spec | What the operator does |
|---|---|---|
| `Sandbox` (`sbx`) | `template`, `fromSnapshot`, `pause`, `vcpus`, `memMib`, `labels` | Creates a boot or a snapshot restore; pauses (`node_local`) or resumes on `pause`; deletes on resource deletion through a finalizer |
| `SandboxBatch` (`sbatch`) | `template`, `replicas`, `vcpus`, `memMib`, `shardSize` | Creates replicas in shards of at most 128 |

The resources live in the group `agentrun.io`, version `v1alpha1`, namespaced; unknown fields are refused. Field types:

| Resource | Field | Type |
|---|---|---|
| `Sandbox` spec | `template` | string, required |
|  | `fromSnapshot` | string (an artifact ID), optional |
|  | `pause` | bool, optional |
|  | `vcpus`, `memMib` | u32, u64, optional |
|  | `labels` | map string → string |
| `Sandbox` status | `observedGeneration` | i64 |
|  | `phase` | string: the sandbox's state as the API answers it |
|  | `sandboxId`, `endpoint`, `operationId` | string, optional |
|  | `appliedSpec` | the spec fields the create used (`template`, `fromSnapshot`, `vcpus`, `memMib`, `labels`) |
|  | `appliedPause` | bool, optional |
|  | `conditions` | list of `{type, status, reason, message, observedGeneration, lastTransitionTime}` |
| `SandboxBatch` spec | `template` (required), `replicas`, `vcpus` (u32), `memMib` (u64), `shardSize` (u32, default 128), `labels` |  |
| `SandboxBatch` status | `observedGeneration`, `sandboxIds` (list), `ready`, `failed` (u32), `conditions` |  |

A `Sandbox` carries the finalizer `operator.agentrun.io/sandbox`: on deletion the operator kills the sandbox (idempotency key
`k8s:{uid}:{generation}:kill`), then removes the finalizer. A pause or a resume carries `k8s:{uid}:{generation}:pause` or `:resume`, so a retried
reconcile of one generation repeats one operation. A sandbox the operator creates takes the API's default lifecycle (the deployment's TTL): the resources
carry no lifecycle field, so a long-lived one needs a TTL set on the tenant's default or the template ([decisions/open-questions.md](../decisions/open-questions.md#operator-sandbox-lifetime)).

## Identity

Each created sandbox carries the label `agentrun.io/operator-key`, built from the resource's UID (`k8s:{uid}:1`; a batch replica adds its index). Before a
create the operator lists the tenant's sandboxes with that label and reuses the one it finds; a second match (or a batch's
too many or duplicate replicas) sets `Ready` false with reason `ControlPlaneRejected` and stops. The list is the API's ordinary list, which may lag a
create just made ([control-plane/facts.md](facts.md)): a reconcile that lists before its own create shows sees nothing and creates again under the same
label, which the next reconcile reports as a second match ([decisions/open-questions.md](../decisions/open-questions.md#operator-sandbox-lifetime)). A batch lists the tenant's sandboxes
once per shard. Because a create takes no idempotency key, **the label is how a retried reconcile finds its own sandbox**.

## Rules

| Rule | Behavior |
|---|---|
| Immutability | After a create, a change to `template`, `fromSnapshot`, `vcpus`, `memMib` or `labels` is refused with a condition; only `pause` may change |
| Requeue | Every reconcile requeues after 5 s |
| Conditions | `Ready`, with reasons such as `SandboxReady`, `BatchProgressing`, `ControlPlaneRejected` |
| Errors | The condition is set to `ControlPlaneRejected` first; every error then requeues after its `retry_after`, else 10 s (10 s for a transport error, `429`, `503`, a Kubernetes or finalizer error); a final code comes back after 10 s too |

## Manifests

| Directory | Contents |
|---|---|
| `kubernetes/control-plane/` | The store (2 replicas over PostgreSQL, a disruption budget), the API servers (2, a disruption budget), the admin worker (2), the collector (2, `dry_run` as shipped; an operator moves each origin through `observe` to `enforce` as its rollout completes, [artifacts/collection.md](../artifacts/collection.md)) |
| `kubernetes/data-plane/` | The public ingress (2 replicas, a disruption budget), its configuration, a Secret of its own, the `Ingress` that ends TLS in front of it and a `NetworkPolicy` for its metrics |
| `kubernetes/operator/` | The operator (1 replica, `Recreate`), and a `Role` that reads and patches `sandboxes` and `sandboxbatches` and their status |

**No control-plane pod mounts a service account token, except the operator.** Nodes are not Kubernetes workloads: the supported node deployment is systemd
([operations/units-and-manifests.md](../operations/units-and-manifests.md)). A check validates every shipped configuration against each binary's `--check` and
every flag a manifest passes against the binary.
