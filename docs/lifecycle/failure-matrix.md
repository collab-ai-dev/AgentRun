# Failure matrix

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | What each failure class does to a sandbox in each state, and the rule that keeps it safe |
| Owner area | lifecycle |
| Depends on | [lifecycle/README.md](README.md), [node/restart-and-adoption.md](../node/restart-and-adoption.md), [architecture/deployables.md](../architecture/deployables.md), [architecture/invariants.md](../architecture/invariants.md) |

## The one rule

**Silence never manufactures a terminal state.** Agent silence, a lost RPC answer, a missing cache
entry, a stale view, an unreachable node and a lost fact stream are each answered as unavailable,
retryable or unknown. A terminal state comes only from a decoded answer of the node that ended the
run, a durable tombstone, or the fenced lost-node reap.

## Failures by component

| Failure | What it interrupts | What it never does | Recovery |
|---|---|---|---|
| Control process crash or restart | The node's owner API answers `503` with `Retry-After: 1` until inventory ends; admission closes (`recovering`) until the node serves; fact and placement streams reconnect | End a guest (its VMMs are separate processes; the unit kills only the main process); stop guest I/O; stop sandbox connections (the network process serves the routes it last received) | Inventory, settling, serving ([node/restart-and-adoption.md](../node/restart-and-adoption.md)) |
| Control process orderly stop | Exchanges in flight get `stop_drain_secs` (10) | End guests | The next start |
| Remote process crash | Every guest with remote memory or a remote root stalls until the new process reopens its backings; the control process withdraws remote facts and refuses starts that need a backing, retryably | End a guest; lose a published object | The new process adopts its ublk devices and records ([node/remote-process.md](../node/remote-process.md#health-and-restart)) |
| Network process crash | Connections it carries end; guest egress through user space and owner ingress refuse, retryably, until the control process states the node again | Affect memory, disk or VMs | The control process states the routes again on the new channel ([node/network/README.md](../node/network/README.md#restart)) |
| VMM process exit | That sandbox only: its run ends with `vmm_exited`, `oom_killed` or, where its backing ended first, `backing_lost` | Affect another sandbox | [delete-expiry.md](delete-expiry.md#a-vmm-that-exits) |
| Guest agent silence | Exec, files and readiness for that sandbox | End the sandbox | Reported unresponsive after 3 missed probes |
| API server replica crash | Its in-flight requests; a create attempt it sent stays unknown | Lose an owner, a tombstone or an archive (none lives only in a replica) | Another replica serves; the admin worker advances handoffs and settles pending resumes; the stray reaper of a live replica ends ready orphans; a ready attempt the dead replica dispatched lives until its TTL (a stated limit, [create.md](create.md#charge)) |
| Admin worker crash or tenure loss | Reaps, settles, notices, evacuation sweeps, forks in flight | Act with a stale tenure (every effect carries the tenure fence checked where it lands) | The next tenure holder; each pass is idempotent under its operation and fence |
| Collector crash or stall | Deletes in flight | Delete a copy that a newer record names (each delete names one physical copy) | The next tenure holder ([artifacts/collection.md](../artifacts/collection.md)) |
| Control store unavailable | Archive commits (they back off), archived resumes (retryable `503`), tombstone writes, handoff commits (the source stays stopped until its deadline) | Block an ordinary create, a take, a local pause or resume (of a tenant with a network ceiling too), a tenancy-zero kill, a ticket issue | Clients retry with their keys |
| Derived state (Redis) unavailable | Directory reads fall through to the tag node and the anchor; approximate quota follows the tenant's degradation policy | Assign an owner, decide quota authority, or decide a terminal state | Writers queue and drop past their bound; the directory rebuilds from fact streams |
| Ingress proxy replica crash | Its connections | Change any state | Clients reconnect to another replica |
| Host reboot | Every sandbox on the host | Recover node-local sandbox state | A new incarnation; protected sandboxes are restored elsewhere ([protection-and-host-loss.md](protection-and-host-loss.md)) |
| Permanent host loss | Every sandbox on the host | Recover a sandbox without a replica or an archive | Operator retirement, then replica restores |

## Partitions

| Partition | Behavior | Rules |
|---|---|---|
| A node cut off from the control plane | The node keeps serving its sandboxes, local pauses and resumes, data-plane traffic and tickets that clients already hold. The control plane's quota and fairness drop the node (a silent node holds nothing). Owner resolution answers `503 owner_unavailable` for its sandboxes. The lost-node reap writes tombstones only when all five criteria hold. | Silence is not death; quota counts live nodes only |
| A node cut off during a create | The attempt stays unknown; the scheduler passes it over after `not_after` plus the skew allowance and cancels it at the node when contact returns; the charge waits | An unknown attempt keeps its charge |
| A pending-restore target cut off | A resume passes it over by exact compare-and-set; its run is discarded as obsolete when contact returns | Positive evidence before cleanup |
| A pause during a partition, before a reap | The node's own pause keeps the sandbox paused. The reap never tombstones a sandbox its node may pause on its own, because the node states no expiry for it ([contracts/fact-plane.md](../contracts/fact-plane.md#roster)), so no tombstone is written and no obsolete-run check meets it. On a lost node such a sandbox answers `503 owner_unavailable` until the operator retires the incarnation, as a paused one does | A sandbox its node may pause never expires by the reap |
| An API server replica cut off from the store | It serves creates, takes, local operations and tickets; store-backed operations answer `503` | No hot path needs the store |
| The data plane cut off from the API servers | The ingress proxy routes by its route cache and the node tag; a ticket verifies offline | Tickets need no owner read |

## Failures by node state

The table says what a **control process restart** does to a row, because only that failure meets a
row in every state. Every other failure in the tables above keeps the row's state.

| State at the restart | Evidence | Result |
|---|---|---|
| `creating`, `restoring` (a create or a fork child) | The VMM ended, or none | Ended and recorded as cancelled; a redelivery is refused |
| `creating`, `restoring` (a create or a fork child) | A VMM that does not end | Quarantined with its backend ID; it keeps its resources until a kill proves the VMM gone |
| `restoring` (an archived restore) | — | Ended with no effect where no VM is adopted; never restarted |
| `warm` | VMM adopted | Kept; stock with an unfinished configuration intent is destroyed |
| `warm` | No VMM | Unwound |
| `running` | VMM adopted, lease verified | Kept and watched |
| `running` | No VMM | Quarantined |
| `running` | The pager or the immutable root base failed permanently | The VM is ended |
| `pausing`, `snapshotting`, `forking` | Journal present, capture sealed on disk | The seal is finished: the checkpoint is held and recorded, then a VMM that a pause left is ended. A VMM that is gone keeps its chain directory until then |
| `pausing`, `snapshotting`, `forking` | Journal present, capture in flight, guest adopted | Held until the launch registry holds the guest's launch again ([node/restart-and-adoption.md](../node/restart-and-adoption.md#adoption-evidence)), given back its disks and pages where the capture left it stopped, then captured again under the same operation |
| any transitional state | No journal | Quarantined |
| `paused`, `archiving` | No VMM, or a VMM at the paused generation | Kept; a VMM one generation behind is ended again |
| `paused` with a held VM (running handoff) | — | The held VM is ended; the handoff goes on or rolls back by a restore |
| `running` with `runs_again` (a held VM on its way back) | A VMM at the row's generation | Adopted, given back its disks and pages where it stands still, and running; its checkpoint goes |
| `running` with `runs_again` | No VMM | Quarantined: the guest may have run after its checkpoint |
| `killing` | Journal | The kill is finished |
| `quarantined` | — | Kept quarantined |
| `ended` | A live VMM with a verified lease one generation behind | The VMM is ended again; the row stays |
| any | Two operations in flight, two VMMs claiming one sandbox, or a request that does not decode | Quarantined as ambiguous |
