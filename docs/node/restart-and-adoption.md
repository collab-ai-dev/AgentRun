# Restart and adoption

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | How a restarted control process enumerates and adopts surviving VMMs, devices, network state and holds; the owner lease; the recovery phases and what reopens admission; the restart of the remote and network processes |
| Owner area | node |
| Depends on | [node/control-process.md](control-process.md), [node/store.md](store.md), [lifecycle/failure-matrix.md](../lifecycle/failure-matrix.md), [vmm/README.md](../vmm/README.md#discovery-and-adoption) |

## Rule

A restart of a node process never ends a sandbox that a caller was answered about. A running guest
is adopted. An outcome the node cannot prove is quarantined. A `creating` or `restoring` row that
no caller was answered about is ended and recorded as cancelled, never recovered.

## Owner lease

Each VMM process has an **owner manifest** in its run directory, `<system_dir>/vms/<backend id>/owner.json`: JSON, written by the
control process to a temporary file of mode 0600 and renamed into place (no `fsync`). It is written after the process holds its slot,
its leaf's limits are set, its start ticks are read and its disks and memory are laid out, and **before** the VM is configured or started;
a restore writes it the same way.

| Field | Type | Meaning |
|---|---|---|
| `version` | u32 | The manifest schema of the backend (Firecracker and Cloud Hypervisor each number their own) |
| `backend_id` | text | The VM's backend ID |
| `pid`, `process_start_ticks` | u32, u64 | The VMM process and its start time in clock ticks from `/proc/<pid>/stat` |
| `owner_lease` | object | The owner claim below |
| `template` | text | The template reference it booted from |
| `network_adapter_profile_version` | u32 | The guest's network profile |
| `io_engine` | `sync` or `async` | Firecracker only: the block engine |
| `track_dirty_pages` | bool | Firecracker only: dirty-page tracking |
| `written_pages` | `dirty_log` or `pagemap` | How the next capture learns the written pages ([node/memory/capture.md](memory/capture.md)) |
| `spec` | object | The VM's IR ([vmm/README.md](../vmm/README.md)), with its current size: a resize writes the size reached here |
| `netns_path` | text | The network namespace it runs in |
| `tap_queue_fds` | array of int | Firecracker only: the TAP queue descriptors it was lent |
| `memory` | object | `booted {base, top}`, `layered {base, top, devices}` or `paged`; a capture moves `top` to the sealed layer (or `base` to a full image) |
| `attached_fs` | array | Cloud Hypervisor only: the file systems attached |

The **owner claim** (`owner_lease`) is signed:

| Field | Type | Meaning |
|---|---|---|
| `version` | u8 | 1 |
| `sandbox_id` | text | The sandbox |
| `tenant` | text or null | The tenant |
| `generation` | u64 | The row's execution generation at the start |
| `nonce` | text | 32 random bytes as hexadecimal, new for each start |
| `signature` | text | HMAC-SHA256 over the fields below, as hexadecimal |

The MAC input is: the ASCII domain `agentrun-owner-lease-v1`; the version byte; the sandbox ID
length-prefixed (8-byte big-endian length, then bytes); a byte 1 followed by the tenant
length-prefixed, or a byte 0; the generation as 8 bytes big-endian; the nonce length-prefixed. The
key is `<system_dir>/owner.key`: 32 random bytes, mode 0600, created once and linked into place
atomically. A backend stores only the signed claim, never the key. Vectors:
[vectors/node/owner-lease.valid.json](../vectors/node/README.md).

A VMM is adopted only when its claim verifies against the node's key **and** names the row's
sandbox, tenant and execution generation, **and** the process matches the manifest: the start ticks of `/proc/<pid>/stat` equal
`process_start_ticks`, `/proc/<pid>/ns/net` has the device and inode of `netns_path`, and (Firecracker) `io_engine` and `track_dirty_pages`
equal the node's (tracking is forced for a layered memory); Cloud Hypervisor also checks that the process runs as the VMM account. A live API
socket with no manifest that verifies is reported with no owner, and the node quarantines it. A host power loss can lose the node database's last
transactions; a claim of a generation that the row no longer names is then not adopted, so a lost
tail never becomes double ownership.

## Phases

| Phase | What runs | What the node answers |
|---|---|---|
| Inventory | Rows matched to live VMMs, operations replayed, native network rebuilt, orphans reaped, launch ledger rebuilt, disk cuts finished, mount sessions reconciled | `/livez` and `/readyz` only; every other route `503` with `Retry-After: 1` |
| Settling | The interrupted operations begin ([below](#interrupted-operations)). Every adopted guest is asked, because adoption proves the process, not that the guest is usable. The guests wait in one queue that 16 workers take from, each ask bounded by `agent_probe_check_bound` (5 s): no guest waits for a silent one. The question is the readiness handshake, bound to the sandbox, tenancy and execution and checked against the template's lower images; a pending environment is delivered after it. Only an answer that proves the guest unusable quarantines; anything else is asked again, 1 s doubling to 300 s | Every sandbox that owes nothing. A gated sandbox refuses mutations `503`; a kill passes. Admission stays closed (`recovering`). |
| Serving | Every guest was asked once, answered or not, or `recovery.settle_deadline_secs` (30) passed, also where an ask hangs | Everything. A sandbox whose guest has not answered stays gated on its own. |

### Sandboxes that wait

A sandbox stays gated on its own clock for as long as one of these holds, and the rest of the node serves:

| Gate | What is not known or done | The next try |
|---|---|---|
| Not held | The recovery of its row told nothing ([Adoption evidence](#adoption-evidence)). The row stands as the previous process left it, with its charge, its network slot and its open admission. Its VMM is not `unaccounted`, so the sweep does not end it | The row's whole recovery again, at most 4 sandboxes at once, 1 s after the first and doubling to 300 s, up to a fifth longer by the sandbox |
| Unsettled | Its guest has not answered | The guest is asked again, on the same clock |
| Unfinished | An operation the restart interrupted | It is finished once; no clock |

A refused mutation answers `503` with `Retry-After` of the next try and says what is waited for. A kill always
passes: it binds the VMM itself, whatever the VMM's API answers. There is no last try: the tenant's memory is in a
VMM that is stopped or hung, so nothing ends it on a timer. `agentrun_sandboxes_unheld`,
`agentrun_sandboxes_unsettled` and `agentrun_sandboxes_unfinished` count them.

### Interrupted operations

A pause, a snapshot, a fork's source, a resize or a guest's way back from a move that the restart interrupted runs
again on the adopted VM, and a resume or a rollback is finished. None of it is done in the inventory: a capture takes
the time of its guest's memory, and only its own sandbox waits for it. Each such sandbox has a gate of its own
(mutations answer `503`), at most four are worked on at once, and one that has mounts waits until the mount ledger is
reconciled. One that a kill ended meanwhile is left alone. A network policy update is settled in the inventory: it asks
the kernel alone.

### Interrupted resumes

A resume or a rollback's restore that the restart interrupted is not finished in the inventory: its guest needs its
live mounts, and those need the mount ledger and an egress worker. Its row stays `resuming` or `rolling_back`, its
sandbox has a gate of its own (mutations answer `503`), and the rest of the node starts without it. At most four are
finished at once, in this order:

1. Wait until the mount ledger is reconciled, where the sandbox has mounts.

2. Release the live mounts that the interrupted process left: their servers hold ports that it alone knew.

3. With no VM adopted, restore the checkpoint again at the next generation. An adopted guest whose agent is a service
of its own system is first asked for the binding of the run ([guest/README.md](../guest/README.md)).

4. Attach the live filesystems and mount the scratch disks; acquire the live mounts; open the admission; wait until
the worker serves it; have the guest mount its live mounts and toolkits.

5. Commit `running`, then ask the guest as in the settling phase, which opens the gate.

An adopted guest may have mounted a volume from a server that is gone, at the same remount generation. The node says
so in the request (`servers_replaced`), and the agent detaches such a mount and mounts it again.

| What fails | The sandbox |
|---|---|
| Step 4 on an adopted VM | Tried three times, 1 s then 2 s apart, where another try may pass; then `quarantined`, its row naming the reason. It does not go back to its checkpoint: its guest may have run and written for as long as the node was down |
| The binding asked in step 3: the service answers that it never took the run | The VM is ended and the sandbox is `paused` again. Its programs may have run while the node was down, but never as this run, and nobody was told of it. A service that does not answer is asked again once the sandbox runs |
| The restore of step 3, or step 4 after it | As for every resume: the VM is ended and the sandbox is `paused` again |
| Any step, because the process stops | Nothing is decided: the row stays as it is, a VM that step 3 started is ended and an adopted one runs on, and the next process begins at step 1 |

**What reopens admission**: the end of the settling phase clears `recovering`. Admission also
needs every other fence reason cleared: `unreserved` once each reservation is rebuilt,
`unaccounted` once no VMM lacks a row, `store_degraded` once a write probe lands, and no operator
drain.

## Inventory

1. Close admission with the `recovering` fence; read the native network journal.

2. Ask each VMM driver to reap the pool stock a previous process left.

3. Discover live VMMs ([vmm/README.md](../vmm/README.md#discovery-and-adoption)): each driver lists the VMM
processes in its cgroup tree with their run directories. One unreadable directory leaves its own VMM in doubt and
hides no other. A discovery that fails as a whole is made again, 1 s doubling to 30 s, for as long as it takes, and so
is every read and write of the store that the whole inventory waits for. A driver that reports two live VMMs under one
ID refuses the start. A VMM that no file and no row names is ended here: a start that was cut off before it named it
([Owner lease](#owner-lease)). Arm each native network record left `prepared` whose generation has a live VMM: a start
journals its network `prepared` before the network's side effects and records it `active` only
with its last write.

4. For each row: adopt its VMM, replay its operation in flight, and decide what it still owes
([Adoption evidence](#adoption-evidence)). A VMM that runs a `running` or `warm` row is watched
for its exit from here.

5. Record operations whose sandbox is gone.

6. Reconcile native network resources that no row holds; reclaim orphan jails.

7. Reap unpublished claims; hold VMMs that no row accounts for (`unaccounted`). Every VMM the discovery found now has
an owner: it is held for its row, named by one, waits with a sandbox that is not held yet, still exits, or is
`unaccounted`. One in none of these is logged and becomes `unaccounted`.

8. Settle decoded memory images.

9. Rebuild the launch ledger from the surviving executions.

10. Finish the disk cuts that a previous process left in flight.

A recovery that fails for good (two live VMMs under one ID, a store of another version) ends the process with a
failure, so the service manager starts it again and its restart count shows the fault. The process does not stay up
with no sandbox reachable. A sandbox whose inventory was
inconclusive holds its native addresses, so a new sandbox cannot take them. An interrupted create
releases its native network after its VMM has ended and before its row is discarded. A VMM that
does not end leaves the row `quarantined` with its backend ID, holding its resources. A network close
that fails leaves the row as it was, and the next inventory pass ends it again.

## Adoption evidence

| Evidence | Result |
|---|---|
| An unrecorded kill of the sandbox in `<run_dir>/unrecorded-kills/` | Read before any rule below: the kill stands, the row is ended as the kill, and the sweep records it once the store takes writes. A VMM of it that is not adopted or does not end keeps the run's charge and is `unaccounted`, so the sweep ends it. A `running` row with no VMM is not quarantined for it |
| The guest answered and disqualified itself | Quarantined (warm stock is destroyed instead) |
| A live VMM with no trustworthy owner claim, or a claim that does not verify | Quarantined; the row names the backend ID |
| Two operations in flight, two VMMs claiming one sandbox, or a request that does not decode | Quarantined as ambiguous |
| A transitional row (`pausing`, `resuming`, `snapshotting`, `forking`, `rolling_back`, `killing`) with no journal | Quarantined |
| A live VMM with a verified claim one generation behind an `ended` row, or at a paused row's generation | Ended again; the row stays; the store keeps the charge until the VMM exits |
| A `running` row marked `runs_again` with its VMM | Adopted; its guest is given back what its capture took and runs on ([lifecycle/migration.md](../lifecycle/migration.md#rollback-on-the-source)) |
| A `running` row with no VMM, or a paused or ended row with another live VMM | Quarantined |
| A `running` row whose pager or immutable root base failed permanently | The VM is ended. A temporary remote restart waits for takeover; the disk's acknowledged writes remain in its local writer. |
| A `warm` row with no VMM | Unwound |
| A `creating` or `restoring` row | Ended, not recovered; a create's attempt is recorded cancelled |
| A `resuming` or `rolling_back` row with its journal | [Finished beside the serving](#interrupted-resumes), on the adopted VM or by another restore |
| A guest that did not answer, a driver or store call that failed, a VMM or a run directory that could not be looked at, an origin or helper that failed | No evidence. Kept unserved and asked again, 1 s doubling to 300 s, with no time limit ([Sandboxes that wait](#sandboxes-that-wait)). Only the driver's refusal (another claim, generation, process start time or network namespace) proves that a VMM is not the row's |
| A live VMM with no manifest and no pool marker that no row names | Ended with its run directory and its chain directories |
| A capture in flight of an adopted guest whose memory its launch serves (a memory device, a remote part, a decoded base image) | Refused `recovering` (retry after 1 s) until the node's launch registry holds the sandbox's launch again, which the restart rebuilds after every inventory; then taken again beside the serving ([Interrupted operations](#interrupted-operations)). A capture sealed on disk is sealed; otherwise the node runs the guest again and repeats the capture under the same operation, with recovery access. With no VMM adopted, the operation fails |

## What the restart rebuilds

| State | Rebuilt from |
|---|---|
| Live VMM handles and exit watches | Driver discovery and the owner claims |
| Per-sandbox locks, the recovery gate, the warm index | Empty, then the rows |
| The capacity ledger | The rows, then the surviving launches; the charge of VMMs that are still exiting from discovery |
| Live placement offers, inbound holds | Empty: an offer or a hold that a restart lost is asked for again by its scheduler or its migration |
| Network slots and admissions | The native network journal and the kernel objects it names ([node/network/topology.md](network/topology.md#restart)) |
| Device memberships | The remote process's records ([node/remote-process.md](remote-process.md#health-and-restart)) |
| Holds and pins of disk deltas | Their chain directories on disk ([node/disks/chains.md](disks/chains.md#holds)) |
| The flat memory catalog | The files on disk, by an idempotent reconcile ([node/memory/layers.md](memory/layers.md#catalog)) |
| Peer holdings that the range provider serves | The artifact rows that have a peer record |

## Restart of the remote process

The remote process restarts on its own (`Restart=always`, 100 ms). Its channel socket is kept in
the systemd descriptor store. Every guest with remote memory or a remote root stalls until the new
process reopens its backings; no guest ends. The new process adopts its ublk devices with the
kernel's user-recovery flags and reopens each backing from its records
([node/ublk-devices.md](remote-process.md#health-and-restart)). Meanwhile the control process withdraws remote
facts and refuses starts that need a backing, retryably. A start that the node realizes locally is
admitted.

## Restart of the network process

The network process restarts on its own (`Restart=always`, 100 ms). Its data-plane listener and
channel socket are kept in the descriptor store, so new connections wait in the backlog. The
connections it carried end. Owner ingress and user-space egress refuse, retryably, until the
control process states the node again on the new channel. Kernel-enforced policy and NAT keep
working, because they live in the kernel, not in the process ([node/network/README.md](network/README.md#restart)).

## Host reboot

After a host reboot the instance changes. The shards are another boot's and are removed unread; the
node database forgets every sandbox in one transaction; no VMM survives. Recovery finds nothing to
adopt. The control plane learns that the sandboxes are gone from the new instance's registration,
or, under a pinned instance, from a roster that lacks them. A request for the old instance is
refused at the first step of every create, take, restore and cancel.

The node syncs no file, so a file of before the reboot can have its name and its length and hold pages of
zeros. The first start in another boot of the host trusts none of them: it empties every store
([node/disks/roots.md](disks/roots.md#data-directories)), and the node database forgets every artifact, kept
copy, memory encode and import in the transaction that forgets the sandboxes. A publication that was not
stored ends `failed` with a reason that starts with `host_reset`, and so does one whose root only this node
held; one whose root is at the origin keeps its row and its copies. The node's next full report lists the
checkpoints it holds, so the control plane learns which are gone. Another instance on the same boot of the host
(a replaced node pod) forgets the sandboxes alone: its files are whole.
