# Upgrades

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | How each part is upgraded without losing sandboxes: node processes, VMM binaries and restore formats, guest kernels and tools releases, the control plane, the stores' schemas, and contracts |
| Owner area | operations |
| Depends on | [contracts/README.md](../contracts/README.md#versioning), [node/restart-and-adoption.md](../node/restart-and-adoption.md), [vmm/README.md](../vmm/README.md#restore-compatibility) |

## Node processes

| Process | Upgrade | What guests see |
|---|---|---|
| Control | Restart the unit | Nothing: VMMs outlive it (they run outside its kill scope) and the new process adopts them by their owner claims; lifecycle calls answer retryable while it recovers |
| Remote | Restart the unit | Remote-backed guests stall until the new process takes their devices back with ublk user recovery and reopens their backings; none ends |
| Network | `SIGUSR2` hot upgrade | Agent streams reconnect; other sessions end after a bounded grace; egress workers keep their flows |
| Egress workers | Install the new executable | New executions go to groups of the new version once it has prepared capacity; old groups serve their executions until they end |

**A channel between node processes upgrades by its major and minor**: one major talks at any minor; a process of another major is refused and nothing is served until both run one major. Upgrade
the processes of a node together where a major changes.

## VMM binaries and restore formats

A checkpoint restores on a node whose VMM reads its restore format: the same family, at the same or a newer revision. A VMM minor upgrade keeps every checkpoint restorable; a new family (a VMM
major, another KVM ABI class, PVM against hardware) does not, and placement sends such checkpoints only to nodes of their family. Before upgrading a cell's VMM family, archive or move what must
survive, and prepare templates' startup checkpoints for the new class.

## Guest kernels and tools releases

A template version pins one tools release for its life; a new kernel or agent reaches templates only through a new version ([control-plane/templates.md](../control-plane/templates.md#tools-releases)).
A node keeps booting every layout, agent wire major and SDK daemon version that a pinned release uses; a release is retired only once nothing runs it.

## Control plane

API servers, admin workers and collectors are stateless: a rolling update replaces them one at a time. A node admits the streams of the replicas being replaced and their successors at once (the
stream limit counts a 25 % surge). The store's replicas are interchangeable over one database.

## Store layouts

**Neither store migrates.** The node database and its shards carry a schema version, and the control store a layout number; each refuses at open a database of
another version and does not migrate it (the statements that declare tables create only what is absent, so a table of another shape would open and then fail
every read and write). A layout number moves whenever a persisted shape changes meaning, a check fails a change of declared tables or indexes until it moves,
and it is never spelled twice.

| Store | An upgrade that changes the layout |
|---|---|
| A node's database | Evacuate the node, stop it, empty its system directory and every data directory, start the new build: the node rebuilds from empty directories ([node/README.md](../node/README.md)) |
| The control store | Not supported in place: an offline export of the old layout and an import into the new one, which is not designed ([decisions/open-questions.md](../decisions/open-questions.md#store-layout-migration)) |

## Contracts

A frozen contract changes atomically: its specification, fixtures, generated code, adapters and implementation in one change, with no dual protocol and no migration window. The public API's major
moves with every breaking change and ships with every SDK ([contracts/README.md](../contracts/README.md#change-rules)).
