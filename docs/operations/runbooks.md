# Runbooks

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | Step-by-step operator procedures: drain a node, warm up a node, enable collection on an origin, replace a lost host, make a PVM host, restore the control store, rotate a credential or the forwarded metadata key, find why starts are slow or a guest has no network, stage and activate a tools release |
| Owner area | operations |
| Depends on | [operations/README.md](README.md), [lifecycle/migration.md](../lifecycle/migration.md), [artifacts/collection.md](../artifacts/collection.md) |

## Drain a node

1. `POST /v1/drain` on the node's admin API: the node closes new admissions (its fence reason), is ranked out of placement and stops being hinted as a peer; running sandboxes stay.

2. To move them, `POST /internal/v1/evacuations {node_id}` (migrator role): the admin worker's sweep moves running and paused sandboxes, at most 16 at once
([control-plane/workers.md](../control-plane/workers.md#evacuation-sweep)).

3. Watch `GET /internal/v1/evacuations/{node_id}` until `completed` (the node holds nothing but idle stock) or `incomplete` (read the failures).

4. Stop the units. A node whose evacuation completed holds no sandbox; its peer provider closes once it keeps no checkpoint.

## Warm up a node

Before a node joins its cell: run `agentrund --warm-up-templates --warm-up-toolkits --config FILE`. It reads the cell's pushed set, gives it to the node's push owners, and exits once the node
holds every image and level (or reports what it could not). Then start the units; the node joins already holding what the cell pushes.

## Enable collection on an origin

1. Read the `dry_run` ledger of what a round would condemn: with the collector's store token,
`GET /internal/v1/origins/{origin_id}/condemnations` names the latest condemnation and how many objects it took, and
`GET /internal/v1/origins/{origin_id}/condemnations/{condemnation_id}` answers each with its copies.

2. Set the origin's collector mode to `observe` and let it run.

3. Check that no node counts a touch of a condemned copy (`agentrun_condemned_object_touches_total` stays 0) and that every
admitted node answered every round.

4. Set `enforce` ([artifacts/collection.md](../artifacts/collection.md#modes-and-rollout)). A collector refuses the mode at start until step 3 has been seen to hold in a cell under load, and says so.

## Nothing is collected

`agentrun_collector_condemnation_age_seconds` above 86400: a condemnation waits, and until it ends nothing is deleted from its origin.

1. `agentrun_collector_unanswered_nodes` above 0: the collector's log names, each round, the admitted nodes that did not answer.

2. A node that runs and does not answer: its `agentrun_condemnation_holders_unreadable` is 1 while a record of it does not read, and its log names the record.

3. A node whose host is gone or powered off, and only that: [retire its incarnation](#replace-a-lost-host). The next round decides without it. Nothing retires a silent
node by itself: one that comes back may still read what was condemned.

4. No node is silent: the last outcome in `agentrun_collector_rounds_total{outcome}` says why the round did not end.

## Replace a lost host

1. A silent node is suspected, never declared dead; its sandboxes keep their anchors.

2. Retire the incarnation: `DELETE /internal/v1/registry/nodes/{node_id}/incarnations/{instance_uid}` on the store. Where sandboxes end with it, the call answers `409` and says how many: check that this is the lost
host, and ask again with `?confirm=true`. Retirement withdraws the incarnation: replicated sandboxes restore elsewhere in the next rounds; archived ones resume on demand; every other anchored sandbox there gets its tombstone
(`host_lost`) within a minute ([control-plane/facts.md](../control-plane/facts.md#retirement)). `agentrun_admin_retired_unsettled` is 0 once nothing is left there. Retire only a host that is gone or powered off.

   Its disk versions: the local ones and those still on their way are lost with it, and the durable ones stay. Until
   the node is retired a delete of a durable version that was taken there answers `503`, and so does a change of its
   labels, since a node that is only silent may still have the version and would record it again. A dead node that
   nobody retires therefore keeps its tenants' durable versions, and their quota, until their end times.
   Once it is retired, its other versions are `lost` in the tenants' lists, and a create from one of them is `404`.

   To take a node out of the cell that still runs, [drain it](#drain-a-node) first. A sandbox that keeps disk versions
   does not move: it ends by its own rules or by its tenant. A version that is to outlive the node has to be durable
   before the node is retired: `agentrun_disk_version_uploads_waiting` of the node is 0 when all that were asked for are.

3. Install the new host, run host setup, start the units with the same node ID: a new incarnation registers.

## Make a PVM host

For a host without hardware virtualization ([vmm/pvm.md](../vmm/pvm.md)). It needs Debian or Ubuntu and no Secure Boot.

1. **Decide on Meltdown.** Read `/sys/devices/system/cpu/vulnerabilities/meltdown` on the host. `Mitigation: PTI` means
   that `kvm_pvm` runs only with the mitigation off; give `--pti-off` below only if you accept that.

2. **Build the host's kernel** on any build machine, with the host's own configuration where the two differ:
   `scripts/pvm-host.sh build-kernel --work-dir DIR [--base-config FILE]`. It leaves about 6 GiB in `DIR` and prints the
   tarball's path.

3. **Install it** on the host, as root: `scripts/pvm-host.sh install --kernel TARBALL [--pti-off]`. It is the default boot
   entry from then on, and the hardware KVM modules no longer load. Reboot.

4. **Check it**: `scripts/doctor.sh` passes `kvm-pvm`. Then set the host up as any node's (`agentrund --setup-host`).

5. **Prepare the runtime** with `scripts/prepare-agentrun-runtime.sh`, leaving the `--kernel-…` pins out: it builds the PVM
   guest kernel at the host kernel's commit. `agentrund --doctor --json` must then pass and show a `kvm_abi` that ends
   with `-pvm`.

6. **Pin a kernel for it in the tools release.** A version whose tools hold no kernel for PVM nodes boots on none of them
   ([control-plane/templates.md](../control-plane/templates.md)).

To go back, remove `/etc/modprobe.d/agentrun-pvm.conf`, `/etc/modules-load.d/agentrun-pvm.conf` and
`/etc/default/grub.d/90-agentrun-pvm.cfg`, run `update-initramfs -u -k all` and `update-grub`, and reboot.

## Restore the control store

PostgreSQL's own replication and point-in-time recovery are the store's durability; a nightly job takes a [copy](../control-plane/store.md#copies-of-the-database) and drills its restore.

1. Stop the store's replicas. API servers serve their last policies and templates meanwhile.

2. Put the database back, by the first of these that works:

   - **Promote a replica of the database, or recover it to a point in time.** The server's timeline changes, and every reader of a feed reads again by itself. Where the recovery kept the
   timeline (a file system snapshot, a `pg_dump` loaded by hand), run `agentrun-store-maintenance new-epoch` before the store starts.

   - **Load a copy** into an empty database: `agentrun-store-maintenance restore --from FILE`. It starts a new epoch itself.

3. Run `agentrun-store-maintenance integrity`. A store that refuses to start because its stamps are ahead of the database's counter needs `new-epoch`.

4. Start the store. After a restore that lost no acknowledged commit, start the admin worker: the next rounds reconcile quota, deliver owed notices and settle pending resumes from the nodes' facts.

**After a restore or failover that may have lost acknowledged commits**, the store's invariants no longer hold for what nodes did meanwhile
([decisions/open-questions.md](../decisions/open-questions.md#store-durability-after-a-lossy-restore)): keep the API servers in maintenance (no admission), drain every node,
evacuate or end its sandboxes, and reopen admission only once every node's roster agrees with the anchors.

The collector's first round after its start compares the store's copies with the origin's; restart it after a restore. `agentrun_collector_artifacts_with_lost_objects` above 0
then names what has to be published again ([artifacts/collection.md](../artifacts/collection.md#copies-the-origin-lost)).

Keep the collector in `dry_run` after a restore until the newest object the store knows is older than `min_object_age_secs`: an object uploaded after the copy has no record.

A revocation of a network policy version that was made after the copy is known to the nodes only: each node keeps the highest state it ever saw of a version, and a sandbox
starts under none that a node knows as revoked. Revoke the version again. A tenant policy that was written after the copy is lost with it: post it again,
with an `auth_epoch` above the one it had.

## The store's feeds stand still

`agentrun_control_store_feed_lag_seconds` above 15: a write transaction somewhere on the PostgreSQL server is open, and no policy, node or template change reaches a replica until it ends.

1. The store's log names the transactions open longest: process, application, database, age. Without `pg_read_all_stats` it sees only its own user's; ask the server as its owner:
`SELECT pid, application_name, datname, now() - xact_start FROM pg_stat_activity WHERE backend_xid IS NOT NULL ORDER BY xact_start`.

2. End it by its process (`SELECT pg_terminate_backend(PID)`). A prepared transaction that nobody ends (`pg_prepared_xacts`) holds the feeds in the same way.

3. Give the cell's database a server of its own.

## Rotate a credential

Add the new secret beside the old, reload every holder (`SIGHUP`), move every presenter to it, remove the old one, reload again. For ticket keys, add the public half to every verifier first, sign
with the new key, and remove the old public half once the longest ticket lifetime has passed.

| Credential | Both at once | Holders to reload | Then |
|---|---|---|---|
| A tenant's bearer | Lines of the tenant's `token_file` | Every API server | Give the tenant the new token; remove the old line once no client sends it |
| A tenant's E2B key | Lines of its `e2b_key_file`, at most 4 | Every API server | The same; a file with one key refuses the clients that hold the other |
| A service token (`data_plane`, `warm_controller`, `migration`, `metrics_scraper`, `operator`) | Lines of the section's `token_file` | Every API server | Reload the service that presents it, then remove the old line |
| A node's identity token | Lines of the node's `identity_token_file` | Every API server | Restart the node's control process with the new one, then remove the old line |
| The ticket key | Public halves at every ingress and node | Every verifier, then every API server | [Below](#rotate-the-ticket-key) |

Raise a tenant's `auth_epoch` only to cut a credential that leaked: a planned rotation needs none, and a raised epoch refuses the old credential at once.

### Rotate the ticket key

A key gets a new ID: an API server refuses another seed under the ID in use.

1. Add the new public half beside the old one to `ticket_keys` of every public ingress and to the ticket keys of every node, reload them, and wait for all of them. On a node its file lies in
the directory of the old one: a network process that holds itself to a ruleset (`node.landlock`) reads no other, refuses the reload and keeps its keys.

2. On every API server, add it to `ticket.verifier_keys`, set `ticket.signing_key_id` to the new ID, put the new seed into a file for `ticket.signing_seed_file`, and send
`SIGHUP`. The log says "tickets are signed with another key". A refused reload names what it found and signs with the old key.

3. Wait 86,400 s, the longest life of a ticket, and the clock skew that the verifiers allow. Then remove the old public half everywhere, and the old seed file.

### Rotate the forwarded metadata key

Nodes take the new key before any proxy uses it, and give up the old one after the last proxy did.

1. On every node write the new key above the old one into `network.ingress.forwarded_metadata_key_file` (mode 0400) and send the network process `SIGHUP`. A log line names the file it refused, and
the old keys stay then.

2. Give every public ingress the new key alone (`metadata_key_file`), and `SIGHUP`, or a rollout for pods.

3. Wait until `agentrun_net_forwarded_total{key="second"}` stands still on every node for `forwarded_metadata_max_age_secs`. A proxy that was missed keeps it growing.

4. On every node leave the new key alone in the file, and `SIGHUP`.

## Unclaimed checkpoints are not removed

`agentrun_orphan_sweep_age_seconds` above 86,400: for a day no sweep of the node read every claim on its checkpoints, so it removed
none, and the checkpoints that nothing names fill the disk.

1. The node's log names what did not read at each sweep: a table of the store, a claimed directory that cannot be looked at, or a row
that does not decode, with its key.

2. `agentrund claims --config FILE` prints each such row and the start of its body. It runs beside the node.

3. Find out what wrote the row. Its checkpoint is still on the disk, and the directory's name may be in the body.

4. `agentrund claims --config FILE --delete TABLE/KEY` deletes that row; a row that reads is refused. The next sweep removes
the row's checkpoint where nothing else names it, once it is older than `lifecycle.orphan_age_guard_secs`.

## A document of a disk version cannot be read

`agentrun_disk_version_documents_unreadable` above 0: the node cannot say which objects at the origin its disk versions
stand on. It answers no claim, so the collector takes nothing in the whole cell. Nothing is lost while it stands.

1. The node's log names the file, `<digest>.document` in a version store or in its `upload/`, and why it does not read:
the disk, the mode, or bytes that are not what the name says.

2. A disk that does not read is a disk to replace: drain the node ([Drain a node](#drain-a-node)). A document can be
fetched again: its name is its digest, and the origin has it under `objects/sha256:<digest>.<copy>`. Put it there with
the node's owner and mode, written beside it and renamed.

3. Where the origin does not have it either, no durable version names it: move the file out of the store. Do not remove
it before a sweep of the node has passed and the metric is 0.

## An SDK user is not served

Four conditions cover most of what a user of the E2B SDK sees. The numbers are where to start, not measured limits.

| Condition | Query | First look |
|---|---|---|
| A daemon does not come up | `agentrun_envd_route_closed_oldest_seconds > 60` | The warnings of that node that name the sandbox: why the replacement does not start. Calls to the sandbox answer `503` until it does |
| Daemons end often | `sum by (instance) (increase(agentrun_envd_routes_closed_total[1h])) / sum by (instance) (agentrun_sandboxes{state="running"}) > 0.01` | The label `reason`: `oom_killed` is a guest whose memory is too small, `gone` a guest under load whose daemon did not answer its check, `exited` the daemon's own end, whose last words the log has |
| Creates fail | `sum(rate(agentrun_api_requests_total{route=~"e2b_createSandbox.*",code=~"internal\|.*ambiguous\|.*unavailable"}[5m])) / sum(rate(agentrun_api_requests_total{route=~"e2b_createSandbox.*"}[5m])) > 0.01` | The label `code`, then the same create through `/v1` |
| Calls that nothing serves | `sum(rate(agentrun_api_requests_total{route="unknown"}[1h])) / sum(rate(agentrun_e2b_sdk_requests_total[1h])) > 0.01` | The log line "does not serve": the method, the path and the SDK. A release that is newer than the qualified one is run as a candidate first ([contracts/e2b-facade.md](../contracts/e2b-facade.md#qualification)) |

## Starts are slow, or a guest has no network

The network of a node has its own metrics ([metrics.md](metrics.md#control-process)). Read before anything is changed:
**no `conntrack -F`**, which cuts every guest's connections, and no link, route, table or namespace of the node removed by hand
while it runs. A restart of the control process keeps guests and connections, and takes the whole stock over again: it repairs
no slow stock. What the network holds now, the metrics' figures between two scrapes, is the answer of `GET /v1/network` on the
node's admin API; `?slots=true` names the slot of each sandbox. It comes from the node's memory: `ip` and `nft` in the hub
take the locks that a slow node waits for ([contracts/node-control.md](../contracts/node-control.md#node-admin)).

| Condition | Where it shows | First look |
|---|---|---|
| Starts wait for a slot | `agentrun_native_slots_supplied_total`: `waited`, `built` or `refused` grow; `agentrun_native_slot_waits` above 0 | `agentrun_native_slots{place="ready"}` that climbs again: the burst was larger than the stock, and `pool.slot.low_watermark` is to hold a burst. One that stays at 0: the log's line of the last build that failed, and the next row. More `pool.slot.refill_workers` than 8 make it slower |
| The kernel's lock for links is taken by others | `agentrun_native_slot_step_seconds{step="build"}` far above what it is on this host at rest | `scripts/trace-rtnl.sh` names the processes that hold the lock and those that wait for it. What else makes or lists links here: a container runtime's network plugin, a monitoring agent that lists links each second, a second node that fills its stock, a network manager that takes the node's links for its own (`agentrund --doctor` names the missing files). The node itself has nothing to change |
| Addresses are not given out again | `agentrun_native_sweep_waiting_seconds` past 11, `agentrun_native_network_ipam_slots{state="free"}` falling | The log's line of the sweep that failed. It is tried again each second; running guests keep their network. A table that is nearly full makes its dump slow: `agentrun_native_conntrack_entries` beside `agentrun_native_conntrack_maximum`. Drain the node before the pool ends |
| The pool of addresses ends | `free` at 0 with the sweep in time; `agentrun_native_early_reuse_total` grows | More runs end than the pool holds for the 40 s that each address rests: a wider `network.native.ipv4_cidr` or `ipv6_cidr` on a node that is empty, or fewer slots kept |
| Nothing of any guest leaves the node | `agentrun_native_uplink_up` is 0 | The uplink's root end (`av<tag>0000000000`): something else on the host manages it, or took it down |
| `network.native.trusted_direct` is set, and every flow goes by its worker | The start's warning that it serves nothing: a forwarding setting that is off, or a chain that drops what is forwarded | The setting, or the other program's table (a container runtime's), which has to let the uplink through, both ways; then a restart of the node |
| Single guests have no network | `agentrun_native_runs_without_network`, `agentrun_native_admissions_unserved` | The log names each with its reason, and the node tries again. `agentrun_network_slots_lost_total` above 0: something outside the node removes its links or its namespace |
| A node does not start: "routes of this host overlap the transit pools" | The refusal names each route and its link | A site's route: another `network.native.ipv4_cidr` or `ipv6_cidr`. The uplink of another node (`av<tag>0000000000`): two nodes of one host have pools of their own. Where that node is gone for good, its network stays until it is removed: `ip netns delete arhub-<tag>` (the refusal names it) and `ariso-<tag>`, then `nft delete table inet` for its `ar_policy_<node ID>` and `ar_marks_<node ID>` |
| Admissions run out | `agentrun_native_marks_remaining` at 0 | A restart of the control process at a quiet moment begins the next epoch: every guest's open connections through its worker end |
| The mark ledger's record is gone or does not read | Every networked start is refused with that text | Drain the node, and start it on a new store: with guests still running, no mark is safe to give out |

## Stage and activate a tools release

1. Build the images (a new macOS agent disk with `--same-signer-as` the attestation of the one it follows, else the desktop of every
image prepared with that one stops answering), publish them (`agentrun-remote-image publish-tools`), and stage the release (`PUT /internal/v1/tools-releases/{name}`).

2. Wait until every node's facts show it boots the release's layout and wire major (nodes hold staged images through the push).

3. Activate it. New template versions pin it; existing versions keep their pins.

4. Retire a release once nothing runs it.
