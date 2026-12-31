# Operations

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | How an operator runs AgentRun: the pages of this area, the command line of each binary, and the operator's standing rules |
| Owner area | operations |
| Depends on | [node/README.md](../node/README.md), [control-plane/README.md](../control-plane/README.md) |

| Page | Holds |
|---|---|
| [configuration.md](configuration.md) | Every file and section, and the operator's view of each area's settings |
| [units-and-manifests.md](units-and-manifests.md) | systemd units, host setup and host files, Kubernetes manifests |
| [upgrades.md](upgrades.md) | Upgrading nodes, VMMs, tools releases, the control plane, contracts |
| [metrics.md](metrics.md) | Metrics per process, logs, and the memory gauges |
| [runbooks.md](runbooks.md) | Drain, warm-up, collection rollout, host loss, store restore |

## Command line

| Binary | Forms |
|---|---|
| `agentrund` | `--config FILE` (the control process); `remote --config FILE`; `net --config FILE`; `--dev` (development profile, simulated backend); `--check`; `--doctor [--json] [--no-proofs]` (qualify the host as the start would); `--setup-host [--dry-run]`; `--warm-up-templates`, `--warm-up-toolkits` (hold a cell's pushed set before joining); `toolkit-build`, `layer-encode`, `egress --settings FILE --id UUID --socket PATH` (confined children; [node/network/egress-workers.md](../node/network/egress-workers.md#the-worker-executable-and-its-unit)); `remote-ask --socket PATH serving`, `remote-ask --socket PATH close-backings` (ask a remote process and exit: `serving` exits zero only while it serves; `close-backings` closes every backing, each named by its incarnation, then releases the device stock and the devices started ahead, and prints what it closed and released); `claims --config FILE`, `claims --config FILE --delete TABLE/KEY` (print the rows whose claim on a checkpoint does not read, exiting non-zero where there is one, or delete one; [runbooks.md](runbooks.md#unclaimed-checkpoints-are-not-removed)) |
| `agentrun-agent` | PID 1 of a Linux guest; `--net-init`; `--env-exec`; `--android-init`, `--android-ready`, `--android-serving`, `--android-exec`; `--wire-version` |
| `agentrun-api-server`, `agentrun-admin`, `agentrun-collector`, `agentrun-store`, `agentrun-store-maintenance`, `agentrun-ingress`, `agentrun-desktop-gateway`, `agentrun-operator` | `--config FILE` (or flags), `--check` |
| `agentrun-oci-template`, `agentrun-remote-image` | Template image tools ([artifacts/template-images.md](../artifacts/template-images.md)) |
| `agentrun` (CLI) | Tenant and operator commands over the public API: sandboxes, templates, toolkits, desktops, diagnostics; `metrics` reads the exposition of one process ([metrics.md](metrics.md#where-metrics-are-served)) |

## Standing rules

1. A node that does not qualify its host does not start: `--doctor` names each failed requirement ([vmm/host-qualification.md](../vmm/host-qualification.md)).

2. Every secret is a file of its own; every rotation is a reload ([security/keys-and-credentials.md](../security/keys-and-credentials.md#rules)).

3. Several nodes may share a host only with distinct node IDs, accounts, mark ranges and data directories; the host-wide claim directory serializes their starts.

4. A performance number counts only from a host no other node shared ([implementation/benchmarks.md](../implementation/benchmarks.md)).
