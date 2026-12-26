# Decisions

| Field | Value |
|---|---|
| Status | Index. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | Where AgentRun's decisions live, how to read a decision record and a difficulty row, and how a decision changes |
| Owner area | decisions |
| Depends on | [AGENTS.md](../AGENTS.md) |

| Page | Holds |
|---|---|
| [register.md](register.md) | AgentRun's deviations from sandbox-lab, the API forms beyond sandbox-lab's, and the conflicts between the brief and the source |
| [open-questions.md](open-questions.md) | What is left to a measurement or the team, what AgentRun does meanwhile, and the owner's choices settled as sandbox-lab's behavior; its parts by area hold the gaps each implementation step met |
| [sentry.md](sentry.md) | The sentry, the address space switcher and the sentry's OCI runtime |
| [storage.md](storage.md) | Local copy-on-write disks: the delta format, the engine in the VMM, chains, folds and roots |
| [ublk.md](ublk.md) | The ublk devices the remote process serves |
| [memory.md](memory.md) | Guest memory: layers over a shared base, captures, restores and their density |
| [remote.md](remote.md) | The remote process, remote reads, peers, the durable origin, publication, encode and collection |
| [migration.md](migration.md) | Running and paused handoffs, rounds, protection replicas and host loss |
| [vmm.md](vmm.md) | The VMM backends and their patches, confinement of the VMM, host qualification, the guest boot and agent |
| [network.md](network.md) | Sandbox networking, policy enforcement, egress and ingress, tickets and credentials |
| [node.md](node.md) | The node's control process: its store, admission, warm stock, restart and adoption |
| [workspace.md](workspace.md) | The workspace: layering by crate, the crate decomposition and its merges, the closures the checks hold |
| [control-plane.md](control-plane.md) | The cell: API servers, the control store, identity and ownership, tickets, facts, placement and store-side lifecycle |
| [inventories/decisions.md](../inventories/decisions.md) | Every sandbox-lab decision record with its disposition and the AgentRun page that owns its mechanism |

## How to read a record

Each area page holds the **architecture-defining decisions** of its area and the **analysis of its hard problems**. The mechanism of each
decision lives on the normative page the record names as its home; a record holds the reasons only, and may cite sandbox-lab's records,
issues, commits and measurements as evidence (an `M-` ID is a row of [provenance.md](../provenance.md#measurements)).

| Field of a record | Meaning |
|---|---|
| Problem | The problem and the guarantee the design must keep |
| Baseline | The chosen design, and its home page |
| Alternatives | What was considered, and why each loses |
| Cost | CPU, memory, disk, network and kernel objects |
| Failure | What a failure of the mechanism does |
| Evidence | Its category: a measurement (`M-` ID), a qualification (a test or drill that passed), inferred (read without a run), or an owner decision |
| Qualification | The AgentRun test that qualifies it ([implementation/](../implementation/README.md)) |
| Reversal | The condition that would reverse it |

A **difficulty row** names what makes a problem hard, what went wrong in sandbox-lab (each a defect, a regression or a failed prototype), the
rule that answers it here, the test that catches a regression, and the risk that remains. A re-implementation that skips these rows is likely
to repeat the defects they record.

## How a decision changes

1. A change that may cost performance, availability or density shows its cost and the alternatives, and waits for the owner's explicit approval before any page changes.

2. An approved change edits the owning page and adds or amends a register row in the same change, stating the old conclusion and the reason.

3. A decision that reverses a sandbox-lab record names the record in the register and moves its inventory disposition to the deviation.

4. An open question that is decided leaves [open-questions.md](open-questions.md) for the owning page and, where it deviates from sandbox-lab, the register.
