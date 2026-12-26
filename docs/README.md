# AgentRun design

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The entry point of the AgentRun design: who reads what, the document map and the conflict rule |
| Owner area | product |
| Depends on | [AGENTS.md](AGENTS.md), [glossary.md](glossary.md), [product/README.md](product/README.md) |

AgentRun runs untrusted code in microVM sandboxes: a single-host node runtime and a cell control
plane in one Rust workspace. This directory is the complete design that the workspace implements; what it
does not do yet is an open entry in `issues/`. [AGENTS.md](AGENTS.md) is the
documentation standard; [glossary.md](glossary.md) defines every special term.

## Reading paths

| You are | Read, in order |
|---|---|
| A new developer | 1. [product/README.md](product/README.md). 2. [architecture/README.md](architecture/README.md). 3. [lifecycle/README.md](lifecycle/README.md). 4. [architecture/invariants.md](architecture/invariants.md). 5. [implementation/milestones.md](implementation/milestones.md): what you build first. 6. [architecture/workspace.md](architecture/workspace.md): where your code goes. 7. [implementation/build.md](implementation/build.md): how you set the repository up and build every artifact. 8. [architecture/hot-paths.md](architecture/hot-paths.md): the performance techniques every path keeps. |
| An area owner | 1. The page of your area from the map below. 2. Its contracts in [contracts/](contracts/README.md). 3. [architecture/invariants.md](architecture/invariants.md). 4. The decisions and difficulties of your area in [decisions/](decisions/README.md), and its deviations in [decisions/register.md](decisions/register.md). 5. Its tests in [implementation/acceptance.md](implementation/acceptance.md). |
| An operator | 1. [operations/README.md](operations/README.md). 2. [node/README.md](node/README.md) and [control-plane/README.md](control-plane/README.md). 3. [operations/runbooks.md](operations/runbooks.md). 4. [operations/metrics.md](operations/metrics.md). |
| A reviewer | 1. [decisions/register.md](decisions/register.md), its deviations first, then the area pages of [decisions/](decisions/README.md). 2. [decisions/open-questions.md](decisions/open-questions.md). 3. [architecture/hot-paths.md](architecture/hot-paths.md) and [architecture/budgets.md](architecture/budgets.md). 4. [validation/reader-audit.md](validation/reader-audit.md) and [validation/checks.md](validation/checks.md). 5. [inventories/](inventories/README.md) for completeness against sandbox-lab. |

## Document map

| Directory | Holds |
|---|---|
| [product/](product/README.md) | The product contract, the guarantees, the public semantics ([semantics.md](product/semantics.md)), the capability matrix ([capabilities.md](product/capabilities.md)) and the releases ([releases.md](product/releases.md)) |
| [architecture/](architecture/README.md) | Deployables and failure domains ([deployables.md](architecture/deployables.md)), data and ownership flows ([flows.md](architecture/flows.md)), invariants ([invariants.md](architecture/invariants.md)), the Rust workspace ([workspace.md](architecture/workspace.md)) and its crates ([crates.md](architecture/crates.md)), hot paths ([hot-paths.md](architecture/hot-paths.md)), budgets ([budgets.md](architecture/budgets.md)) |
| [contracts/](contracts/README.md) | Identity, errors, the public API ([api/](contracts/api/README.md)), the E2B facade, tickets, node control, node channels, the fact plane, placement, the peer transport, the guest wire |
| [lifecycle/](lifecycle/README.md) | Every state machine of a sandbox: create, pause and resume, archive, snapshot and fork, delete and expiry, resize, migration, protection and host loss, the failure matrix |
| [node/](node/README.md) | The control process, the node store, restart and adoption, admission and capacity, warm stock, local disks ([disks/](node/disks/README.md)), memory and capture ([memory/](node/memory/README.md)), the remote process, ublk devices, networking ([network/](node/network/README.md)), mounts, toolkits and exports |
| [vmm/](vmm/README.md) | VMM integration, the Firecracker and Cloud Hypervisor change specifications, host qualification, the jail |
| [guest/](guest/README.md) | The boot contract, the Linux and Android agent, Windows, macOS, desktop services |
| [sentry/](sentry/README.md) | The sentry, a user-space kernel under every tenant process of a sentry guest, complete enough to build from an empty repository: the address space switcher (interface and kernel patch), the sentry's architecture, its system calls, memory and processes, files and network, its confinement and control channel, observability, `sentry-oci`, the regression gates and the build plan |
| [artifacts/](artifacts/README.md) | Portable formats, encode, publication, collection, remote reads and peers |
| [control-plane/](control-plane/README.md) | API servers, the control store, anchors and owner resolution, scheduling, the fact plane consumers, workers, templates, the operator, the public ingress, the desktop gateway |
| [security/](security/README.md) | The threat model and trust matrix, isolation, keys and credentials, audit |
| [operations/](operations/README.md) | Configuration, units and manifests, readiness and drain, upgrades, key rotation, backup, metrics, runbooks |
| [implementation/](implementation/README.md) | Milestones, the test strategy, acceptance scenarios, fault injection, benchmarks |
| [decisions/](decisions/README.md) | **Why the design is as it is**: for each area, a record of each architecture-defining decision (problem, baseline, rejected alternatives, cost, failure, evidence, qualification, reversal) and the analysis of its hard problems; the register of deviations from sandbox-lab; the open questions |
| [inventories/](inventories/README.md) | The proof that nothing of sandbox-lab was dropped |
| [vectors/](vectors/README.md) | Golden vectors and their expected decodes |
| [validation/](validation/README.md) | The reader audit, the worked traces and the record of checks run |
| [provenance.md](provenance.md) | Source checkpoints, evidence categories, measurements quoted, and what was not verified |
| [tools/](tools/check_docs.py) | `check_docs.py` and `check_vectors.py` |

## Conflict rule

1. The three principles of [product/README.md](product/README.md#principles) outrank every page.

2. A contract page in [contracts/](contracts/README.md) wins over any other page on a byte or a field.

3. A state machine in [lifecycle/](lifecycle/README.md) wins over any other page on a transition.

4. [operations/configuration.md](operations/configuration.md) wins on a setting's key and default.

5. Otherwise the page that the [document map](#document-map) names as the home of the fact wins.

6. Any other conflict is a defect of this design: record it in
[decisions/open-questions.md](decisions/open-questions.md) and take the reading that serves the
principles best.
