# Kubernetes operator

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | `agentrun-operator`: a cold-path intent adapter from Kubernetes resources to the public API: its resources, identity, creates and repairs, pause, immutability, requeue, conditions, process, permissions, and the Kubernetes manifests of the control plane and the data plane |
| Owner area | control-plane |
| Depends on | [contracts/api/README.md](../contracts/api/README.md), [operations/units-and-manifests.md](../operations/units-and-manifests.md) |

## What it is

The operator turns Kubernetes objects into calls on the **public API**, with one tenant's bearer token. **It never calls a node, never joins placement,
and Kubernetes holds no runtime state**: a sandbox's truth is its node's.

| Resource | Spec | What the operator does |
|---|---|---|
| `Sandbox` (`sbx`) | `template`, `fromSnapshot`, `pause`, `vcpus`, `memMib`, `labels` | Creates a boot or a snapshot restore; keeps it paused (`node_local`) or running as `pause` says; ends it when the resource is deleted |
| `SandboxBatch` (`sbatch`) | `template`, `replicas`, `vcpus`, `memMib`, `shardSize`, `labels` | Keeps as many sandboxes as `replicas` says, created in shards of at most 128; ends them when the resource is deleted |

The resources live in the group `agentrun.io`, version `v1alpha1`, namespaced; unknown fields are refused. Field types:

| Resource | Field | Type |
|---|---|---|
| `Sandbox` spec | `template` | string, required |
|  | `fromSnapshot` | string (an artifact ID), optional |
|  | `pause` | bool, optional ([Pause](#pause)) |
|  | `vcpus`, `memMib` | u32, u64, optional |
|  | `labels` | map string → string |
| `Sandbox` status | `observedGeneration` | i64 |
|  | `phase` | string: the sandbox's state as the API answers it, or `gone` |
|  | `sandboxId`, `endpoint`, `operationId` | string, optional |
|  | `appliedSpec` | the spec fields the create used (`template`, `fromSnapshot`, `vcpus`, `memMib`, `labels`) |
|  | `appliedPause` | bool, optional |
|  | `createStartedAt` | RFC 3339, optional: a create was sent and its answer is not on record |
|  | `conditions` | list of `{type, status, reason, message, observedGeneration, lastTransitionTime}` |
| `SandboxBatch` spec | `template` (required), `replicas`, `vcpus` (u32), `memMib` (u64), `shardSize` (u32, default 128), `labels` |  |
| `SandboxBatch` status | `observedGeneration`, `sandboxIds` (list, by index), `ready`, `failed` (u32), `appliedSpec` (`template`, `vcpus`, `memMib`, `labels`), `conditions` |  |
|  | `sentThrough` | u32: no index from here on was ever sent a create |
|  | `unsettled`, `createStartedAt` | list of u32, RFC 3339: the indexes sent a create lately, and when the last was sent |

A sandbox the operator creates takes the API's default lifecycle (the deployment's TTL): the resources carry no lifecycle field, so a long-lived one needs a
TTL set on the tenant's default or the template ([decisions/open-questions.md](../decisions/open-questions.md#operator-sandbox-lifetime)).

## Identity

Each created sandbox carries the label `agentrun.io/operator-key`, built from the resource's UID (`k8s:{uid}:1`; a batch replica adds its index), and a replica
also `agentrun.io/operator-batch` (`k8s:{uid}:1`). A create takes no idempotency key, so **the label is how the operator finds a sandbox whose create it did not hear the end of**. A spec that sets
one of the two labels itself is refused (`ReservedLabel`).

**"No such sandbox" follows only from a whole list**: `consistent=true`, followed to its last page. The API refuses such a list, retryable, when one node does not answer. A page that names an
unreached node all the same, a list above 1,024 pages of 1,000 entries, and one that takes longer than 30 s are errors too, and never a short list. Without a whole list the operator
creates nothing that may exist and says `Ready` `Unknown` with reason `ListIncomplete`.

One dead node that nobody withdrew fails every whole list, so the operator asks for one only where the answer is open. The status says where:

| Status of a `Sandbox` | What is known | What the operator asks |
|---|---|---|
| No `sandboxId`, no `createStartedAt` | Nothing was ever sent | Nothing |
| `createStartedAt` | A create may have made a sandbox | A whole list by the label |
| `sandboxId` | Which sandbox it is | That sandbox |
| The resource is being deleted | | A whole list, until it is empty |

A batch asks for a whole list in each reconcile once it has sent a create. While none succeeds, it creates only the indexes from `sentThrough` on.

## Create

1. The finalizer goes on the resource before anything else (`operator.agentrun.io/sandbox`, `operator.agentrun.io/batch`), so the operator hears of every deletion.

2. The operator writes `createStartedAt` (for a batch also `sentThrough` and `unsettled`) and `appliedSpec` under the resource version it knows. An old copy of the resource fails here, and creates nothing.

3. It sends the create, and records the sandbox's ID.

A refusal with a code of the API settles the create: nothing was made, and the record of step 2 is taken back. A lost answer, `internal`, `create_outcome_ambiguous` and an answer that is not the API's do not. The next
reconcile then finds the sandbox in a whole list. **No second create is sent before `createStartedAt` plus the longest create (`--call-timeout-secs`, 120) plus 30 s, and only after a whole list without the sandbox**. The same
time holds for a batch's index whose create was answered: another API server's list may lag the answer.

A batch creates 16 replicas at a time, the operator 64; more wait. The progress is in the status every 5 s. The first refusal ends the shard.

## Too many, and someone else's

| Found | Action |
|---|---|
| Two sandboxes for one `Sandbox` or one index | Keep the one in `sandboxId`, else the oldest that runs, else the oldest; end the others (`DuplicateRemoved`) |
| An index at or above `replicas` | End it, the highest index first, at most 128 in one reconcile (`ScaledDown`) |
| A sandbox with the label whose template or size is not the spec's | Neither take it nor end it (`ForeignSandbox`): labels are the tenant's to set |
| The resource is being deleted | End every sandbox of the resource; remove the finalizer after a whole list without one. A sandbox on record is ended before that, whether or not the list is whole |

The operator reports what it ended beyond a deletion as a Kubernetes event on the resource. **No state waits for a person**, except a refusal by policy, which the condition names.

A `Sandbox` whose sandbox ended (its TTL, a kill through the API) says `SandboxGone`, and the operator never makes another for it. A batch replaces a replica that ended.

## Pause

| `pause` | The operator |
|---|---|
| absent | Does neither: the sandbox may pause when it is idle and run again when it is used. `Ready` is true in both states |
| `false` | Keeps it running: it resumes the sandbox whenever it finds it paused |
| `true` | Keeps it paused: it pauses the sandbox whenever it finds it running |

A pause or a resume carries the key `k8s:{uid}:{generation}:pause:{state}` (`:resume:`), where `{state}` is the run and the `updated_at_ms` of the state that the call leaves. A sandbox that pauses twice under
one generation is resumed twice, and a call that is repeated because its answer was lost is one operation. A repeat is answered as the first call was, so the operator takes the state only from
a read after the call. A kill carries `k8s:{uid}:kill:{sandbox_id}`.

## Rules

| Rule | Behavior |
|---|---|
| Immutability | After a create, a change to `template`, `fromSnapshot`, `vcpus`, `memMib` or `labels` is refused with `ImmutableField`; only `pause` of a `Sandbox`, and `replicas` and `shardSize` of a batch, may change |
| Requeue | After 5 s while something changes, 1 s where there is more to end or to create, 60 s with 10 % spread when the resource is as asked, 10 min once the sandbox is gone |
| Errors | After the error's `retry_after`, else 10 s; a final refusal after 60 s |
| Status writes | None where nothing changed. A reconcile over an old copy of the resource writes nothing |
| Conditions | `Ready`, `True`, `False`, or `Unknown` where the operator could not learn what the resource has |

| Reasons of `Ready` | When |
|---|---|
| `SandboxReady`, `BatchReady` | As asked |
| `SandboxProgressing`, `BatchProgressing`, `Deleting` | Something changes |
| `CreateUnsettled`, `ListIncomplete`, `ControlPlaneUnavailable` | `Unknown`: a create's outcome is open, a node or the API does not answer |
| `ControlPlaneRejected`, `Unauthorized` | The API refused a call; the API refuses the operator's token |
| `ImmutableField`, `ReservedLabel`, `ForeignSandbox`, `SandboxGone`, `DuplicateRemoved` | As above |

## The process

| Part | Rule |
|---|---|
| Replicas | One, `Recreate`. Two would be safe for a resource, because of the resource version; one is enough: running sandboxes do not need the operator |
| Token | `--token-file`, a secret file; read again when it changes, on `SIGHUP`, and when the API answers `401` |
| Trust | `--api-ca-file` names the certificate authority of the API's certificate, the only one trusted then; else the host's roots. Read again with the token, both or neither |
| Transport | An `https` URL. An `http` URL reaches a loopback address only, unless `--api-transport=trusted-proxy` states that something else encrypts the path |
| Metrics and health | `--metrics-listen` (`127.0.0.1:2675`; off the loopback with `--metrics-token-file` or `--metrics-open`): `/metrics` ([operations/metrics.md](../operations/metrics.md#operator)), `/livez`, and `/readyz`, which holds once the resources were read and while reconciles end |
| Stop | `SIGTERM` starts no reconcile and gives those on their way 20 s. A create that is cut off is found by its label |
| Request ID | Each call carries `X-AgentRun-Request-Id`, which the operator logs with a refusal |

## Manifests

| Directory | Contents |
|---|---|
| `kubernetes/control-plane/` | The store (2 replicas over PostgreSQL, a disruption budget), the API servers (2, a disruption budget), the admin worker (2), the collector (2, `dry_run` as shipped; an operator moves each origin through `observe` to `enforce` as its rollout completes, [artifacts/collection.md](../artifacts/collection.md)) |
| `kubernetes/data-plane/` | The public ingress (2 replicas, a disruption budget), its configuration, a Secret of its own, the `Ingress` that ends TLS in front of it and a `NetworkPolicy` for its metrics |
| `kubernetes/operator/` | The operator (1 replica, `Recreate`), a Secret of its own, a `NetworkPolicy` for its metrics, and a `Role` that reads and patches `sandboxes` and `sandboxbatches` and their status, and writes events |

**No control-plane pod mounts a service account token, except the operator.** Nodes are not Kubernetes workloads: the supported node deployment is systemd
([operations/units-and-manifests.md](../operations/units-and-manifests.md)). A check validates every shipped configuration against each binary's `--check` and
every flag a manifest passes against the binary.
