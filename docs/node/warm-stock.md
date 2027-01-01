# Warm stock on a node

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | Warm stock as a node holds it: the warm key, building stock, its network, the probe, the take and its fixed order, frozen stock and its take, the warm ceiling, warm kill, restart, and what a node reports |
| Owner area | node |
| Depends on | [control-plane/templates.md](../control-plane/templates.md#warm-profiles), [node/admission-and-capacity.md](admission-and-capacity.md), [node/network/enforcement.md](network/enforcement.md#open-and-close), [node/mounts.md](mounts.md#live-mounts) |

## What warm stock is

**Warm stock is an ordinary sandbox of its tenant**, built by the same create handling as any other and
charged to the tenant's quota. Its warm metadata keeps it as **running** or **frozen** stock, with no ticket and no
listing, until a **take** hands it to a caller. The node routes running stock as `creating`, so a request that
follows a take waits for the take's route ([node/network/ingress.md](network/ingress.md#routes-on-their-way-to-running)). A tenant declares its stock with warm profiles
([control-plane/templates.md](../control-plane/templates.md#warm-profiles)); the control plane builds, refills and
retires it.

| Warm key | Form |
|---|---|
| Restore | `restore:{startup checkpoint artifact ID}:{egress mode}.{adapter profile version}:{class}:{limits}` |
| Boot | `boot:{template artifact ID}:{start digest}:{vcpus}x{mem_mib}:{egress mode}.{adapter profile version}:{class}:{limits}`; the start digest is `none` for a boot with no start |
| A profile that names a network | `n` and 16 hex digits of the canonical digest of the limits and the network together, in place of the limits part, so stock built under a network the profile no longer names is under a key no resolution names, and is retired |
| Frozen | `frozen:` and the canonical digest of the running key |

The labels, the lifecycle and the policy of a take are not in the key: a take binds them.

## Building stock

1. The steps of a boot or a restore run with egress withheld, or open under the profile's network where its
warm specification says `network_open`. Withheld egress withholds the admission alone: the slot is bound to the
create's policy in the hub's interception set, no mark is taken and no gate opens, so a take
under that policy binds nothing. A binding the kernel refuses fails the build. A restored guest takes its restore's seed with its readiness; every
guest is probed once after its application is up. Booted stock is delivered its template start's own environment before
its application launches, as a boot is, and no tenant's: the stock's row records no environment version, so the take's
delivery finds nothing stale.

2. Commit `warm` with no business deadline, and record `ready_at`.

3. Arm the exit watch on the VMM's process descriptor, as every create does.

A warm create reserves room under the [warm ceiling](#warm-ceiling) and is refused at elevated host pressure. A
template mount slot holds a placeholder, never a live mount: stock is built with no request mount.

## Probe

A probe thread asks each idle running guest once per `warm.probe_period_secs` (30), claiming the sandbox first. **The probe
paces itself**, as the agent probe does: a tick of 1 s owes population × tick ÷ period questions, the fraction carried to
the next, and asks the longest unasked first, one at a time, each within 5 s. A round stops once its tick is over and owes
the rest, so silent guests slow the rounds and never stack them. A
VMM exit or a failed probe destroys the stock. **A take never waits for a probe**, and the taken sandbox keeps its
stock's exit watch. At high host pressure the probe ends idle stock instead of probing it, for the whole of each tick:
stock costs no tenant anything. What a live offer holds is promised: neither is done to it before the offer ends. Frozen
stock is not probed. The node's own profiles are refilled by a thread of their own, for a build takes as long as a create. A build that
its guest fails (an application that does not start, a hook that aborts, a guest that does not become ready, a budget it used up) is not
tried again at once: that tenant's key waits 10 s, doubling to 600 s, and a build that succeeds ends the waits. A node without room says
nothing of the guest and lengthens no wait.
**A guest that a probe asks still counts as stock**, for the node's refill and in its reports: it is idle again within
milliseconds, or ends and is missed then. A refill that missed it meanwhile would build one more, which nothing ends.

## The take

A take (`TakeWarm` on the placement channel) has this fixed order:

1. Check the expected node incarnation.

2. Mark the take's operation running in the warm index. A second delivery in flight gets a retryable refusal; a take
already committed answers the sandbox it took, and one that failed and lost its stock answers that failure again.

3. Validate the request: tenant and key, shape, policy, the effective network against the node's
current probe, its DNS servers against the node's boundary, and its live mounts against each provider's room. A
request no stock satisfies answers `no_warm` and costs nothing.

4. Move one sandbox from idle to taken by a compare-and-swap in the index, oldest idle first, so the stock that waited
longest leaves first; pick again when the chosen one has ended, at most three picks.

5. Under the sandbox's lock: take the live mounts' count, before frozen stock is restored, so a provider with no room costs no
VM and the stock stays as it was; acquire their servers; keep the stock's open admission
where the take's digest is the stock's and it forwards no live mount and serves no toolkit, otherwise close it,
bind the request's policy and open an admission with the forwards; hold the toolkit images before the network;
have the guest mount the live mounts, then the toolkits; bind labels, lifecycle, the live mounts and a TTL counted
from the take.

6. Tell the guest the create's `memory_guard` and `idle_reclaim`, where it names them (the restore of frozen stock said the
second in its hello). Record the configuration intent in the live row (no sync) before the first thing that only this caller's
guest may see: a hook that runs once, the caller's variables, a restart. Run the owed `after_restore` hook on every take of
stock restored from a checkpoint, with or without a restart, once the guest holds the caller's variables
([lifecycle/create.md](../lifecycle/create.md#take)); an abort destroys the taken sandbox. With an
environment and no `restart_application`, overlay the caller's
variables on the map that the guest holds and hand the ready SDK daemon the whole map: what starts from then on sees them, and what runs
already does not, as after a restore. The API server asks this only where a create without stock shows the same: a restore, or a boot of
a template whose start has no command. With `restart_application`, apply the caller's environment to the
guest and the SDK daemon over the start's own that booted stock was launched under (what a boot of the template gives
the same create), and restart the fixed application with readiness. Recovery discards stock with an unfinished
intent, and stock for which a take had acquired live mounts: its guest may hold what is that caller's.

7. Check the take's budget once more: a take that is ready after it is destroyed, because whoever asked has stopped
looking for the sandbox. Commit `running` and the take's operation in one write. A repeated delivery must carry the same restart flag and
environment, and returns the completed result without delivering or restarting again.

Stock that a probe, a kill or an exit has claimed is not idle: a take passes it over. Where every idle stock of the key
is held by a probe, the take answers `stock_held` (retryable at once), otherwise `no_warm`
([D-7](../decisions/register.md#deviations-from-sandbox-lab)). A take has no cancel: before step 4 it has changed nothing,
so a caller that leaves costs nothing; from step 4 the sandbox is the caller's, and a caller that leaves before the API
server publishes the take's answer has the API server kill the sandbox it took.

**A ready offer holds stock.** Warm stock that serves a queued offer is an idle running sandbox of the key that no offer holds
and the recovery gate allows; frozen stock serves no offer. An offer for operation O holds the first eligible sandbox in index
order, and asking again for O answers the same one; the index maps both ways. The hold ends at the offer's expiry, decline or
redemption, or when the sandbox leaves idle. While held, another operation's take passes it over (shortfall `held`), a warm
kill answers `held_for_offer`, a listing shows `held_for_offer: true`, and the state report does not count it ready. The take
that redeems the offer names the sandbox and considers only it: one no longer idle, or held for another operation, answers
`no_warm`. The exit watcher's claim takes a sandbox even while it is held, and the offer's take then answers `no_warm`; a held
sandbox whose ID placement cannot carry releases the offer.

**A take of running stock needs no VM capacity admission and works at any pressure.** A take whose live mounts find no
room, or whose toolkits cannot be checked or fetched, gives the stock back; any other failure after step 4 destroys the
sandbox it took. The transaction that ends the row records the failed take under its operation, and the answer (`failed`) names the
sandbox and says whether it ended. Stock whose end is not proven, whether a take, a probe or a warm kill ends it, is
`quarantined` with the cause: it holds the node's memory still, and nothing looks for it among the stock again. An explicit application restart takes a place in the restore gate and a place of the starts lane,
keeping readiness waits off the mutation lane; past the gate it is refused as capacity.

## Frozen stock

A profile keeps `count - frozen_count` running sandboxes and `frozen_count` local checkpoints, both best effort.

- A frozen build runs the application and the guest's `before_checkpoint` hook, takes a local memory checkpoint, and completes its
preparation before it enters the idle index. An aborting hook fails the build. It becomes takeable in the paused state only after the checkpoint is prepared. Its roster projection
stays `warm` through every internal transition, so no user lists it. Its route is its row's paused state, which no
session reaches without a ticket that only a take issues.

- The warm index charges its running shape while it builds, then releases that shape when it pauses; the ledger keeps
the disk charge and any VMM resources still being released. Its pause schedules no archive. **The node reserves no
capacity for a later take.** High disk pressure may discard frozen stock, since no caller owns it.

- A frozen take holds the stock claim and the sandbox's lock, uses the local restore planner, the restore gate and a place of the
starts lane under the caller's readiness budget, and records the take operation in the resume journal before a VM starts. The restore
leaves the stock isolated; the take then binds mounts, opens egress, runs the owed hook and commits the handover.

- A capacity refusal leaves the checkpoint available; a failure after a VM starts tries to destroy it. An indeterminate
restore without a VM handle keeps its quarantine, launch and charge; a repeated take stays in doubt while that row
exists and cannot claim another checkpoint. Cleanup releases the charge only after it ends the VM or the backend
proves no VM exists.

- A create tries running stock first and frozen stock after an explicit miss; an unknown take does not start a second
take in the other tier. A restart discards an unfinished frozen build or take and keeps completed frozen stock.

## Warm ceiling

`warm.max_fraction` (0.25) bounds idle and building stock as a share of the vCPUs and memory the node's capacity ledger
can sell (not of the host's physical resources), fixed at start and rounded down; a warm create past it
is refused `warm_ceiling`, and the scheduler tries the next node, ranking a node at its ceiling last.

## Warm kill

A warm kill ends a sandbox only while it is idle stock of the stated tenant that no take, offer, probe or other kill has
claimed; otherwise it answers `taken`, `held_for_offer`, `busy` or `not_found`. The control plane retires surplus stock by
ID only, from a fresh listing (at most 1,024 sandboxes a listing, 64 IDs a kill call).

## Restart

A restarted control process keeps the open admission of stock that runs under its own network, under the stock's own
digest and with no mount forward, where the kernel still binds that network and the tenant's authority stands: the stock's
flows go on. It closes any other admission a crash left on stock (which may be a take's that died before its commit), and
the next take opens the rest. Stock whose egress is withheld holds no admission to restate, so the start binds it to its
policy again; a binding the kernel refuses is logged, and the slot stays denied until a take binds it. On a running node, a revoked version or a newer mandatory epoch closes an open stock's
admission.

## What a node reports

Each state frame reports idle and creating stock per tenant and key, running and frozen apart, and the takes since the
last report; the scheduler counts its own picks and takes that no report shows yet, so the replacement of a take goes where the take emptied
([control-plane/facts.md](../control-plane/facts.md#state-reports)). The node counts takes in flight and their peak.

## Settings

| Key | Default |
|---|---|
| `warm.max_fraction` | 0.25 |
| `warm.probe_period_secs` | 30 |
