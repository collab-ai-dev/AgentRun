# Inventories

| Field | Value |
|---|---|
| Status | Index. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The inventories of sandbox-lab this design was checked against, how each was made, and how to regenerate it |
| Owner area | decisions |
| Depends on | [provenance.md](../provenance.md#source-checkpoints) |

Inventories map sandbox-lab, at the checkpoints of [provenance.md](../provenance.md#source-checkpoints), to the AgentRun page that owns each item. They may
name sandbox-lab paths, symbols, commits and record IDs; normative pages may not.

| Inventory | Rows | Made by |
|---|---|---|
| [capabilities.md](capabilities.md) | Every package, unit, manifest, SDK, image, contract and open feature, with its release and owner | Generated from the workspace manifest and the issue tree, with hand-written extras |
| [decisions.md](decisions.md) | Every decision record (484), its disposition and its owner | Generated from the record headers |
| [invariants.md](invariants.md) | Every architecture invariant (59) and its AgentRun home | Made from the invariants page |
| [patches.md](patches.md) | Every Firecracker and Cloud Hypervisor patch and its change specification | Made from the two patch series |
| [defects.md](defects.md) | Every known defect and its AgentRun fix or disposition | From the brief's review, rechecked against the code |
| [api-lessons.md](api-lessons.md) | What each iteration of the contracts fixed, and the AgentRun form | From the contracts' history |
| [settings.md](settings.md) | Every performance, availability or density setting | Generated from the settings ledger |

A generator is rerun after its source changes; a row whose owner anchor does not resolve fails the documentation check.
