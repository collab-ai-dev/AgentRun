# Metrics and logs

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | Where each process serves its metrics, the families each area owns, the memory gauges, the perf log lines, and the logging rules |
| Owner area | operations |
| Depends on | [operations/README.md](README.md) |

## Where metrics are served

**Every process serves its own metrics**; a beat carries none, and no process renders another's.

| Process | Endpoint |
|---|---|
| Control | `/metrics` on its control listener |
| Remote | `remote.metrics_listen` (`127.0.0.1:2677`) |
| Network | `network.metrics_listen` (`127.0.0.1:2676`) |
| Egress worker | A private Unix socket beside its management socket |
| API server | `/internal/v1/metrics` (metrics scraper token, and over TLS a certificate of the cell) |
| Admin worker, collector | Their own metrics listeners (`127.0.0.1:2672`, `127.0.0.1:2673`), with `/livez` and `/readyz` |
| Operator | `--metrics-listen` (`127.0.0.1:2675`), with `/livez` and `/readyz` |
| Store | `/metrics` of the store API, with a store role token |
| Public ingress | `--metrics-listen` (`127.0.0.1:2681`), never the public listener |
| Desktop gateway | `metrics_listen` (`127.0.0.1:2684`), with `/livez` and `/readyz` |

**A metrics listener that other hosts reach asks for a token, or its settings say that it asks for none.** On a loopback address it asks for nothing. On any other address the process does not start (a node's network or remote process: the
node file is refused) without a token file, the flag `--metrics-token-file` or the key `metrics_token_file` (`token_file` in the collector's `[metrics]`), or the word that it is open, `--metrics-open` or `metrics_open = true` (`open`); both together are
refused. The file is a secret file of one to eight bearer tokens, one a line, and is looked at again at a scrape, at most once a second, so a rotation needs no signal; a file that is refused then leaves the tokens in use. Only `/metrics` asks: `/livez` and
`/readyz` answer a probe, which shows nothing. In the shipped manifests the listeners ask for the token, except the desktop gateway's, which holds no secret and is open behind its `NetworkPolicy`.

`agentrun metrics` prints the exposition of the process at `--endpoint`, or writes it with `--file` to a new file that only its owner reads: `--path` names where the process serves it (`/internal/v1/metrics` by default), the token file is a scraper's, and `--cert-file` with `--key-file` name the certificate that a cell's listeners ask for over TLS.

Families are named `agentrun_<area>_<name>` and owned by the page of their area; a family's labels are bounded sets, never a sandbox ID or a tenant ID, with two exceptions: the five usage families of the control process (`agentrun_sandbox_cpu_seconds_total`, `agentrun_sandbox_memory_bytes`, `agentrun_sandbox_memory_peak_bytes`, `agentrun_sandbox_io_read_bytes_total`, `agentrun_sandbox_io_write_bytes_total`) carry `sandbox_id` and `tenant_id` and read each VMM's cgroup at a scrape, which is why a scrape renders on a blocking thread in the reads lane; and the warm controller's series by profile carry `tenant` and `profile`, at most 1,024 series together.

## Control process

| Family | Meaning |
|---|---|
| `agentrun_sandboxes{state}` | Rows by state |
| `agentrun_create_refusals_total{code}`, `agentrun_restores_waiting`, `agentrun_warm_takes_in_flight` | Admission ([node/admission-and-capacity.md](../node/admission-and-capacity.md)) |
| `agentrun_lane_limit{lane}`, `agentrun_lane_running{lane}`, `agentrun_lane_waiting{lane}`, `agentrun_lane_wait_seconds{lane}` | Each lane's bound, the calls in it and waiting for it, and each call's wait (buckets 10 µs to 10 s, 14 edges) ([node/control-process.md](../node/control-process.md#threads-and-bounds)) |
| `agentrun_disk_version_stores`, `agentrun_disk_versions_taken_total`, `agentrun_disk_versions_dropped_total{reason}`, `agentrun_disk_version_folds_total` | The stores of disk versions that the node has open, the versions recorded, those that left by why (`rule`, `space`, `expired`, `ended`, `deleted`), and the folds that a compaction placed. Versions lost to `space` are the ones a tenant did not choose to lose ([node/disks/versions.md](../node/disks/versions.md#the-calls-of-one-sandbox)) |
| `agentrun_restore_reads_ahead_total{result}` | The driver's reads of a flat image's `read_first` runs at a restore: `started`, `same_image` (left to a reading of the same image within 2 s), `burst` (skipped while the burst gate is shut) ([node/memory/layers.md](../node/memory/layers.md#catalog)) |
| `agentrun_restores_limit`, `agentrun_restores_held`, `agentrun_restores_held_peak`, `agentrun_restores_refused_total` | The restore gate: admitted restores, running or waiting for a place of the starts lane; refusals include takes that wait for their guest |
| `agentrun_memory_open_reopened_total` | Restores whose memory open, sent beside the disks, named another part than the layout maps: the right one opens and the early one closes at once |
| `agentrun_phase_duration_seconds{phase}` | Each lifecycle phase (boot, restore, readiness, capture, seal, mount, network), and the parts of a create its answer does not time: `create_resume` (VMM start to the agent wait) with `create_memory_fence`, `create_network_activate`, `create_io_reconnect`, `create_guest_resume`; `create_guest_setup` (the agent's answer to the last commit) with its nested parts `create_after_restore` (the template's hook), `create_scratch_mount` (the scratch disks), `create_live_mounts` (the live, placeholder and toolkit mounts, timed in two pieces around the scratch disks and recorded once) and `create_environment` (the start's environment with its memory guard), each recorded only where its part ran; `network_served` (the wait until the run's egress worker serves its admission, only where the guest then mounts through it), `live_mount_acquire` (a start's mount servers, taken until each answers), `live_mount_guest` and `toolkit_mount_guest` (the guest's own mounts of them and of its toolkits, from the node's request to the answer) with their parts `live_mount_syscall` and `toolkit_mount_syscall` (what the guest's kernel took for the mounts, by the agent's clock), `live_mount_unmount` (its unmounts before a capture that keeps none) and `live_mount_release` (the end of the run's mount servers, each of which sends its store what it is owed); `scratch_unmount` and `scratch_mount` (the guest's unmounts before a capture, its mounts after a capture or a restore); `workload_hold` (the guest's stop of its workload and the write-back of the live mounts a capture keeps); `rootfs_device_order`, `memory_serving_start`; the node route's `api_create_dispatch`, `api_create_request`, `api_create_answer`; a placed create's `placed_create_dispatch` (the actor's turn to the worker's start, in a lane place) and `placed_create_settle` (the worker's end to the actor taking it); the actor's `placement_actor_wait` and `placement_actor_turn`, by command kind |
| `agentrun_node_store_bytes{store}` (`database`, `live_database`, `runs`, `block_workers`, `checkpoints`, `snapshots`); `agentrun_store_writer_wait_seconds{use}` and `agentrun_store_writer_hold_seconds{use}` (14 edges, 10 µs to 5 s, one `use` a kind of write); `agentrun_store_checkpoint_seconds` (12 edges, 100 µs to 10 s); `agentrun_store_wal_bytes` | The node store ([node/store.md](../node/store.md)) |
| `agentrun_memory_encode_*` | Encodes ([artifacts/encode.md](../artifacts/encode.md#metrics)) |
| `agentrun_condemnations_held`, `agentrun_condemnation_claims_total{holder}`, `agentrun_condemnation_holders_unreadable`, `agentrun_condemned_reads_refused_total`, `agentrun_condemned_object_touches_total` | Condemnations the node holds, what it claimed of them and by which holder, whether a record keeps it from answering (alert: it stops the origin's collection), and what touched their copies; a collector's rollout waits for the last to stay at zero ([artifacts/collection.md](../artifacts/collection.md#on-the-node)) |
| `agentrun_toolkit_images_lost_total{cause}` (`missing`, `damaged`) | Toolkit images a start, a resume, an export or a push needed that the origin holds no more, or holds with other bytes (alert): each start that names one is refused until the toolkit is built again ([node/toolkits-and-exports.md](../node/toolkits-and-exports.md#distribution)) |
| `agentrun_toolkit_fetch_seconds{outcome}` (`held`, `failed`), `agentrun_toolkit_fetched_bytes_total` | Fetches of toolkit images the node lacked, each until the image is checked and kept, and the bytes they brought: a start waits for them |
| `agentrun_hydration_fills`, `agentrun_hydration_waiting`, `agentrun_hydration_missing_bytes`, `agentrun_hydration_filled_bytes_total`, `agentrun_hydration_cached_bytes_total`, `agentrun_hydration_failed_total` | Hydration: fills running, jobs waiting, bytes missing, bytes filled, bytes found cached, fills failed ([node/remote-process.md](../node/remote-process.md#the-hydration-pass)) |
| `agentrun_hot_budget_bytes`, `agentrun_hot_entries`, `agentrun_hot_held_bytes`, `agentrun_hot_let_go_bytes_total`, `agentrun_hot_reclaimed_bytes_total`, `agentrun_hot_skipped_for_budget_total` | Hot data held ahead of starts ([node/remote-process.md](../node/remote-process.md#hot-data)) |
| `agentrun_startup_fill_checkpoints{state}` | Pushed startup checkpoints by state: `wanted`, `laying`, `held`, `ready`, `declined` ([node/remote-process.md](../node/remote-process.md#pushed-startup-checkpoints)) |
| `agentrun_flat_memory_leases`, `agentrun_flat_memory_decoding`, `agentrun_flat_memory_installed_total`, `agentrun_flat_memory_installed_bytes_total`, `agentrun_flat_memory_evicted_total`, `agentrun_flat_memory_evicted_bytes_total`, `agentrun_flat_memory_misses_total` | Flat memory images: leases held, decodes running, images installed and evicted, restores that found none ([node/memory/layers.md](../node/memory/layers.md#flat-memory-images)) |
| `agentrun_pager_*` | A pager's counters, where one serves: faults, pages served, zero pages, removed ranges, deferred installs, coalesced faults, pages playback installed ([node/memory/layers.md](../node/memory/layers.md#the-fault-loop)) |
| `agentrun_network_*`, `agentrun_net_up`, `agentrun_net_traffic_degraded` | The network as the control process sees it: `net_up` is 1 while the network process beats, 0 on a node that runs none; `net_traffic_degraded` is 1 while the mark epoch retires or the network process has not served for its grace |
| `agentrun_mount_*` | Mounts ([node/mounts.md](../node/mounts.md)): the ledger's sessions by phase and what reconciliation found of them; `acquires_total{outcome}` (`made` by its provider, `joined` where another sandbox holds the session, `failed`), `releases_total{outcome}` (`done`, `failed` and tried again, `quarantined`) and `room_refusals_total` (a sandbox refused because a provider had no room); `owed_changes`, `owed_bytes` and `owed_oldest_seconds`: what the node's mount servers have not sent their stores yet, read every 15 s (alert where the oldest passes 5 minutes: the store is down or refuses the credential, and the changes are on this node alone); `servers_restarted_total`, the servers started again under their guests (alert where it goes on rising: the mount server ends again and again, by its memory limit for one), and `servers_down`, those that do not serve (alert where it stays above 0) |
| `agentrun_disk_pressure` (0 normal, 1 elevated, 2 high, 3 critical), `agentrun_disk_used_ppm` (the fullest filesystem), `agentrun_disk_evicted_bytes_total`, `agentrun_handoff_exports_held` (checkpoints kept for a sandbox that moved, until it runs elsewhere), `agentrun_disk_archived_early_total`, `agentrun_disk_paused_deleted_total`, `agentrun_disk_paused_deleted_bytes_total` | Disk pressure and eviction ([node/disks/roots.md](../node/disks/roots.md)) |
| `agentrun_node_data_dir_used_bytes{dir}`, `agentrun_node_data_dir_templates{dir}`, `agentrun_node_base_copies_total` | Each data directory's use and homed templates, and bases copied across disks ([node/disks/roots.md](../node/disks/roots.md#data-directories)); `dir` is the data directory's index |

Further control process families, gauges (g), counters (c) and histograms (h):

| Group | Families |
|---|---|
| Admission | `create_refusals_total{code}` takes `capacity_unavailable`, `node_busy`, `node_fault`, `node_infeasible`, `node_draining`, `warm_ceiling`, `snapshot_not_ready`, `invalid_request`, `create_cancelled`, `request_deadline_exceeded`, `other`; `restores_waiting` counts fork children waiting in the gate |
| Fact streams | c `stream_dictionary_restarts_total{plane}` (`facts`, `placement`): a stream had given every tenant or warm key number and began its dictionaries again; c `node_roster_writes_total{visible}` (`true`, `false`): writes of sandbox rows by whether the roster shows them; only the first kind reaches a stream; h `stream_report_bytes{kind}` (`full`, `change`): the size of each state report before it is deflated. A full report over 2 MiB is a node near the frame bound: past it no stream of the node opens, and no create reaches it |
| Launch ledger and backings | g `launch_committed{dimension}` (non-zero dimensions only: what makes a refused create debuggable), `launch_plans`, `launch_remote_rootfs`, `launch_remote_backed`, `memory_backings`, `rootfs_backings`, `remote_up` |
| Launch release | c `launch_release_slow_exit_total` (30 s), `launch_release_settle_timeout_total` (5 s); g `launch_release_waiting`, `launch_release_oldest_wait_seconds` |
| Warm | g `warm_takes_in_flight_peak`, `warm_ready`, `warm_creating`, `warm_keys`; c `warm_takes_total`, `warm_take_failures_total`, `warm_stock_built_total`, `warm_probes_total`, `warm_probe_destroyed_total`, `warm_vmm_exits_total`, `warm_no_warm_total{reason}` (`no_stock`, `shape`, `source`, `held`, `network`, `ended`, `mounts`, `capacity`) |
| Jail stock | g `jail_stock{state}`, `jail_stock_target`; c `jail_stock_takes_total{taker,outcome}`, `jail_stock_create_wait_seconds_total`, `jail_stock_returns_total{outcome}`, `jail_stock_refill_failures_total` |
| Native network | g `native_admissions`, `native_admissions_retiring`, `native_admission_retiring_seconds` (the oldest retirement no egress worker confirmed), `native_admissions_unserved` (refused by their worker or with no place, and offered again), `native_worker_groups{state}` (`ready`; `silent`: its worker is not heard and it takes no new sandbox; `preparing`: of a version that has not taken over; `draining`: of an older version; `stopping`), `native_worker_version_blocked` (1: every process of `workers.max_processes` serves sandboxes, so a new version waits), `native_worker_places{state}` (`used`, `free`), `native_marks_remaining` (at most 1,024, or a sixteenth of a small range: live policy updates are refused, and creates once it is 0), `native_runs_without_network` (running sandboxes whose network did not open; the node tries again), `native_revocations_waiting` (sandboxes whose policy or tenant was revoked and whose network is still to be closed), `native_slot_releases_waiting` (slots of ended runs that wait for a release), `native_network_journal{phase}`, `native_network_journal_read_error`, `native_network_owned_active`, `native_network_ipam_slots{family,state}`, `native_slot_stock_ready`, `native_slot_stock_target`, `native_slot_stock_doomed`, `native_sweep_waiting`, `native_sweep_apart` (above 0 for hours: the kernel keeps an object of a retired slot, and the log names its zone), `native_conntrack_entries{table}` (`hub`: the guests' flows; `root`: the host's, with those the egress workers carry), `native_conntrack_maximum` (each table's; 0: no bound); c `native_admission_answers_total{outcome}`, `native_flows_refused_total{protocol}` (packets past a guest's rate of new flows: `tcp`, `datagrams`), `native_denied_dials_total` (packets of egress workers to denied destinations that the kernel dropped behind their verdict: with no change of the deny lists under running sandboxes, a fault of the worker to report), `native_networks_revoked_total` (networks closed because their policy or tenant was revoked), `native_conntrack_trimmed_total` (entries deleted because the hub's table was three quarters full), `native_refused_transactions_total{table}` (changes of the hub's or the host's rules that did not take: each holds up the changes after it, and the log names it); the probe's `network_probe_healthy{capability}`, `network_probe_generation`, `network_probe_observed_timestamp_seconds`, `network_probe_valid_until_timestamp_seconds`, `network_probe_runs_total`, `network_probe_success_total`; `network_epoch_retiring`, `network_policy_content_reads_total{source}` (`control_plane`: a document a restore needed; `catalog`: one a catalog synchronization fetched), `network_policy_syncs_refused_total` (answers that contradict themselves or what the node holds: it keeps its catalog), `network_release_failures_total`, `network_releases_pending` |
| Mounts | g `mount_sessions{phase}` (`releasing` above 0 for minutes: a release that keeps failing, which the log names; `quarantined` above 0: a session that needs an operator, its row and the log naming the reason, [node/mounts.md](../node/mounts.md#a-release-that-failed)), c `mount_reconciled_sessions_total{class}` (`healthy`, `adopted`, `freed`, `reacquired`, `degraded`, `releasing`, `unrecoverable`), `mount_reconciliation_failures_total`, g `mount_ledger_reconciled` |
| Pauses, archives, replicas | c `capture_steps_unfinished_total` (a guest's sync or drop of its page cache before a capture that did not end in time or had no answer), `own_pause_failures_total`, `archive_rearms_total`, `archive_wakes_total{by}` (`event`, `timer`, `missed`), `publication_stale_copies_total` (commits of a published root refused for copies a condemnation took; more than a few in a day while the collector enforces means it takes copies in use), `replica_rounds_total{outcome}` (`captured`, `idle`, `failed`, `committed`, `refused`), `replica_rounds_late_total` (rounds begun more than a period after they were due); `orphan_sweeps_incomplete_total` (sweeps that removed no unclaimed checkpoint because a claim or a directory did not read); g `orphan_sweep_age_seconds` (since the last one that read them all; above 86,400: alert on it, [runbooks.md](runbooks.md#unclaimed-checkpoints-are-not-removed)), `own_pause_waiting`, `replica_age_seconds` (the oldest replica of a guest that did something since; 0 where every one is current); h `handoff_phase_seconds{phase}` (`seal`, `encode`, `layout`, `commit`: the parts of a handoff's stop at its source; 1 ms to 60 s) |
| Usage by sandbox | c `sandbox_cpu_seconds_total`, `sandbox_io_read_bytes_total`, `sandbox_io_write_bytes_total`; g `sandbox_memory_bytes`, `sandbox_memory_peak_bytes`; each `{sandbox_id,tenant_id}`, of the VMM alone: a sandbox that gets a new one (a resume, a restore, a move) counts from zero again. A sandbox whose cgroup cannot be read has no series, a kernel before Linux 5.19 has no peak, and a node without `vmm.cgroup_io` has no I/O |
| Guest health | c `vmm_deaths_total{reason}` (`oom_killed`, `vmm_exited`), `agent_checks_total{outcome}` (`answered`, `missed`), `hook_runs_total{point,outcome}` (`ran`, `ignored`, `aborted`, `unanswered`); g `agents_unresponsive`, `runs_without_mounts` (running sandboxes whose guest lacks a live mount, a scratch disk or its exports after a capture or a revocation; the node tries again, so a count that stays above 0 names a store that does not answer or a guest that does not mount) |
| SDK daemon | h `envd_phase_seconds{phase,start}` (`defaults`, `launch`, `init`: the parts of a bring-up; `drain`, `outage`: of a replacement; `create`, `resume`, `warm`, `replacement`; 250 us to 30 s; a resume that finds its daemon in the restored memory has none of the first three), c `envd_routes_closed_total{reason}` (`exited`, `oom_killed`, `gone`, `not_up`), `envd_starts_total`, `envd_init_tries_total`, `envd_drains_late_total` (looks at a closed route whose owner had not said within 5 s that nothing is left on it); g `envd_routes_closed` (running sandboxes that have no SDK now), `envd_route_closed_oldest_seconds` (above 60: alert on it) |
| Captures | `capture_trim_bytes_total`, `capture_trims_unfinished_total`, `capture_trims_failed_total`; `pause_memory_reserved_bytes_total`, `pause_memory_written_bytes_total`, h `pause_memory_written_permille` (10, 50, 100, 250, 500, 750, 1,000) |
| Caches and holdings | `cache_bytes{cache}`, `cache_evicted_bytes_total`, `cache_held_entries`, `cache_held_bytes`; `sandbox_host_bytes`, `sandboxes_past_their_disk`, `template_targets{state}` |
| Diagnostics | `diagnostics_drains_total`, `diagnostics_drain_failures_total`, `diagnostics_samples_total`, `diagnostics_dropped_total`, `diagnostics_overwritten_total`, `diagnostics_stored_bytes` |
| Process | h `operation_duration_seconds{operation}` (12 operations, the phase edges), c `operation_unattributed_seconds{operation}`, `events_total{event}`, `http_requests_total{status_class}`, h `http_request_duration_seconds` (7 edges, 1 ms to 1 s); `log_events_dropped_total`, `capability_enabled{process,capability,choice}`, `durable_origin_fetched_bytes_total`, `metrics_export_timestamp_seconds` |
| VMM backends | `process_pool_available{jail}`, `process_pool_target{jail}`, `process_pool_refilling{jail}` (per partition: a node-wide sum would hide an empty isolated partition beside a stocked jailed one), `process_pool_claims_total{jail,outcome}` (`hit`, `miss`); `vmm_cpu_seconds_total` and `vmm_memory_bytes` (from the `vms/` group's `cpu.stat` and `memory.current`); `vmm_landlock_abi` (0 where no ruleset holds the VMMs); `vmm_cgroup_leaves_made_inline_total`, `vmm_cgroup_leaves_unremoved_total`; `vmm_restore_reads_total{advice}` (`random`, `normal`: how each restore read until its guest answered); `vmm_read_advice_failures_total` (VMMs that could not be told `normal` and read a page at a time for life); `vmm_slow_restore_steps_total{step,result}` |

`phase_duration_seconds` has 15 edges (100, 250, 500 µs; 1, 2.5, 5, 10, 25, 50, 100, 250 ms; 1, 2.5, 5, 10 s) over 8 shards.

## Network process

| Family | Meaning |
|---|---|
| `agentrun_net_routes`, `agentrun_net_control_connected` | Routes the process holds, and 1 while the control process's channel is attached |
| `agentrun_net_session_refusals_total{reason}` (`held`, `state`; and `limit`, `request`, `route`, `guest` for the refusals of the other checks) | New sessions refused by the route ([node/network/ingress.md](../node/network/ingress.md#the-route-table)) |
| `agentrun_net_session_route_waits_total{outcome}` (`moved`, `timed_out`) | New sessions that met a route on its way to running and waited ([node/network/ingress.md](../node/network/ingress.md#routes-on-their-way-to-running)) |
| `agentrun_net_forwarded_total{key}` (`first`, `second`) | Requests of the public ingress, by which key of the node's file had sealed their metadata. `second` grows as long as a proxy holds the older key ([security/keys-and-credentials.md](../security/keys-and-credentials.md#forwarded-metadata-key)) |
| `agentrun_net_connections_open`, `agentrun_net_connection_waits_total` | Data-plane connections open now, and the times that the listener took none because all its places were taken |
| `agentrun_net_sessions_open`, `agentrun_net_relay_bytes_total{direction}` (`up`, `down`) | Sessions open now, and the bytes relayed between clients and guests |
| `agentrun_net_connection_errors_total{reason}` (`no_error`, `enhance_your_calm`, `protocol`, `other`, `broken`) | Data-plane connections that ended with an error; each cut every stream on it |
| `agentrun_net_stalled_streams_total`, `agentrun_net_silent_exchanges_total` | Streams ended because too many of them stood still, and exchanges with a guest that ended because no byte moved for their bound |
| `agentrun_net_sdk_calls_total{outcome}` (`answered`, `refused_ticket`, `not_here`, `refused_call`, `closed`, `wake_failed`, `dial_failed`, `guest_failed`, `client_left`) | Calls to the port of the E2B SDK's daemon, by what became of them here. `closed` is a daemon that was starting for longer than the 2 s that a call waits; `answered` holds whatever status the daemon gave |
| `agentrun_net_sdk_call_seconds{part,woke}` (`owner`, `daemon`; `yes`, `no`) | The time of an answered call to its answer's head: `owner` until its first byte goes into the guest, `daemon` from there. A call that woke its sandbox is counted apart (`woke`). No body is timed: a command answers its head at once and runs as long as it runs |
| `agentrun_net_sdk_calls_open`, `agentrun_net_sdk_cuts_total` | Calls that hold a way to a daemon now, and those that the end of their sandbox's run, of their daemon or of their client cut |
| `agentrun_net_wakes_total{outcome}` (`resumed`, `refused`, `unanswered`), `agentrun_net_sdk_closes_total`, `agentrun_net_channel_refusals_total` | Wakes of paused sandboxes asked of the control process, drained closes of SDK routes acknowledged, and network channel connections refused or ended for a broken rule |
| Process | `events_total{event}` (`invalid_request_id`), `http_requests_total{status_class}` and `http_request_duration_seconds` of the data listener, counted and timed at the answer's head (a session's life is not a request's duration); `log_events_dropped_total` |

## Egress workers

Each worker answers for itself, on the socket beside its management socket; what the control process knows of all of them is
in its native network families. No label comes from a guest or names a tenant.

| Family | Meaning |
|---|---|
| `agentrun_egress_admissions`, `agentrun_egress_admissions_refused_total` | Admissions served, and those the worker refused: its answer names the reason, and the control process logs it |
| `agentrun_egress_export_images_lost_total` | Images of an admission's export table that the node did not hand over (alert): the files of their entries answer I/O errors, and the rest of the admission is served |
| `agentrun_egress_flows_total{kind,decision}`, `agentrun_egress_flows_open`, `agentrun_egress_denial_log_held_total` | Flows, sessions, requests and queries judged, by kind (`forward`: to the server of a live mount; `export`: to the worker's own server of toolkits and exports) and by what became of them (`allowed`, `denied`, or the limit that had no place); flows open now; refusals that the log's bound held back |
| `agentrun_egress_connects_total{outcome}` (`connected`, `refused`, `timed_out`, `unreachable`, `no_port`, `failed`) | TCP connects to destinations that were allowed. `no_port`: the host has no source port left to that destination |
| `agentrun_egress_export_call_seconds{procedure}` (`getattr`, `lookup`, `access`, `readlink`, `read`, `readdir`, `readdirplus`, `other`) | Each call of a guest to the server of its toolkits and exports, from the call whole to its reply ready; the count is the number of calls. `other`: a mount's calls, those about the file system as a whole, and refused ones |
| `agentrun_egress_export_wait_seconds` | The part of it that the call waited for a place to read: 2 for each sandbox, 4 for the worker |
| `agentrun_egress_relays_total{outcome}` (`whole`, `reset`, `stalled`, `cut`) | How the relays of TCP flows ended. `cut`: with their admission, or by a live update |
| `agentrun_egress_dns_queries_total{outcome}` (`answered`, `query_refused`, `answer_refused`, `answer_invalid`, `unanswered`, `no_server`) | Guests' DNS queries. `unanswered`: no server of the network answered in time; `no_server`: the node may ask none of them |
| `agentrun_egress_lookups_total{outcome}` (`cached`, `joined`, `resolved`, `failed`) | Names that HTTP and TLS flows claimed, by where their addresses came from |
| `agentrun_egress_udp_tuples`, `agentrun_egress_udp_ports_leased`, `agentrun_egress_udp_port_shortages_total`, `agentrun_egress_udp_receive_drops_total` | UDP tuples open or cooling, the host's ports they stand on, the times the host had none left for a worker, and the datagrams that the kernel dropped at a full queue |
| `agentrun_egress_audit_records_total{outcome}` (`written`, `queue_full`, `write_failed`) | Audit records. Any but `written` is lost: alert on it |

## Remote process

| Family | Meaning |
|---|---|
| `agentrun_remote_ublk_threads{kind}`, `agentrun_remote_ublk_busy_seconds_total{kind}` | Ring and pool threads, and their busy time |
| `agentrun_remote_ublk_reads_total{path}` (`ring`, `ring_then_pool`, `pool`, `ring_then_detached`, `detached`) | Where each read was served: on its ring thread, in the device I/O pool (after a try on the ring thread or without one), or handed off as a read that holds no thread (a memory device's read that must fetch) |
| `agentrun_remote_ublk_read_pool_wait_seconds` | A read's wait from its ring thread's hand-off to a pool thread's first poll (edges 50, 200, 1,000, 5,000, 20,000 µs) |
| `agentrun_remote_ublk_read_step_seconds_total{step}`, `agentrun_remote_ublk_read_steps_total{step}` (`ring`, `pool`, `back`, `commit`) | The time reads spent in each step and the reads that took it ([node/remote-process.md](../node/remote-process.md#metrics)) |
| `agentrun_remote_backing_opens_total`; `agentrun_remote_backing_open_room_micros_total`, `_wait_micros_total`, `_work_micros_total`, `_device_micros_total`, `_answer_micros_total` | Backing opens, and the microseconds they spent on the runtime before asking a place (the table's checks and an earlier entry's close), waiting for a place on the block-file pool, working on their thread (records directory, records, devices, descriptor), of that work founding or joining devices, and from the work's end to the answer's task running again ([node/remote-process.md](../node/remote-process.md#backings-and-their-records)) |
| `agentrun_remote_device_founds_total`, `agentrun_remote_device_found_micros_total`, `agentrun_remote_device_found_lock_micros_total`, `agentrun_remote_device_found_waits_total`, `agentrun_remote_device_found_wait_micros_total`, `agentrun_remote_device_found_place_trades_total` | Shared devices founded and the time spent founding them; opens' waits for their device key's founding lock; first opens that waited, holding no thread, for another open's founding of their device, and how long; foundings that gave their block-file place back for a founding place |
| `agentrun_remote_device_reads_waiting{kind}` (`memory`, `disk`, `image`) | Device reads handed off as tasks of the device reads' runtime and not yet answered: each waits on a fetch holding no thread ([node/remote-process.md](../node/remote-process.md#threads)) |
| `agentrun_remote_device_read_failures_total` | Device reads that failed, whichever path answered them (the ring thread, a read that waited, the device I/O pool); each answered the guest an I/O error, and the first and each one that doubles a backing's count is logged with its error chain |
| `agentrun_remote_device_ahead_devices`, `agentrun_remote_device_ahead_starts_total`, `agentrun_remote_device_ahead_start_failures_total`, `agentrun_remote_device_ahead_takes_total`, `agentrun_remote_device_ahead_misses_total`, `agentrun_remote_device_ahead_resize_micros_total`, `agentrun_remote_device_ahead_resize_failures_total` | Devices started ahead of demand: kept started now, started and failed to start, starts that took one and starts of a kept shape that found none, the microseconds taken devices spent resized to their start's size, and resizes that failed (each such device stopped, its start adding its own) |
| `agentrun_remote_held_manifests_refused_total` | Held-manifest entries the remote process could not read and did not hold ([node/remote-process.md](../node/remote-process.md#held-manifests)) |
| `agentrun_remote_disk_*`, `agentrun_remote_read_*_total{kind}`, `agentrun_remote_playback_*{kind}` | What served disks and served images answered, their brokers' reads and their playback: one serving unit for each serve of a device |
| Process | `backings`; `start_time_seconds` (a change means a restart, and counters restart); `proportional_set_bytes`; `serving_units`; `outstanding_requests`; `memory_image_bytes`, `memory_materialized_bytes`; `background_lag_seconds` (the background runtime's empty-task round trip every second, the larger of the last round trip and the wait outstanding); `unanswered_seconds` |
| Scheduler | `scheduler_in_flight{class}`, `scheduler_waiting{class}`, `scheduler_started_total{class}`, `scheduler_promoted_total`, `scheduler_queued_total`, `scheduler_budget`, `scheduler_demand_ceiling`, `scheduler_window_budget_bytes`, `scheduler_window_held_bytes`, `scheduler_write_behind_held_bytes{class}` (`guest`, `background`), `scheduler_floor{class}`, `scheduler_startup_floor_holds_total`, `scheduler_floor_changes_total{why}` (`raise`, `cut`), `origin_first_byte_seconds{quantile}`, `fetch_response_buffers`, `fetch_response_buffer_bytes{ended}` |
| Reads (each `_total`, by `kind`: `memory` a memory device's broker, `rootfs` a served disk's broker, which its images' devices read through too, `fill` a fill's or a file fetch's) | `read_faulted_bytes`, `background_bytes`, `fetched_bytes`, `local_reads`, `cache_hit_chunks`, `cache_miss_chunks`, `cache_corrupt_chunks`, `cache_read_errors`, `cache_write_failures`, `cache_writes_skipped`, `source_attempts`, `source_retries`, `source_failures`, `hedges`, `flights`, `single_flight_waits`, `readaheads`, `withdrawals`, `borrowed`, `assembled`, `assembled_bytes`, `handed_off`, `rejected_chunks`, `format_checksum_failures`, `format_checksum_unrecovered` |
| Memory | `memory_requests_total`, `memory_pages_served_total`, `memory_zero_pages_total`, `memory_prefetched_bytes_total`, `fault_loop_removed_ranges_total`, `fault_loop_deferred_installs_total`, `fault_loop_coalesced_faults_total` |
| Decoded cache | `decoded_cache_capacity_bytes`, `decoded_cache_held_bytes`, `decoded_cache_blocks`, `decoded_cache_idle_released_blocks_total`, `decoded_cache_idle_released_bytes_total` |
| Fills | `fill_objects_total`, `fill_bytes_total`, `fill_failures_total`; `fill_resumed_bytes_total` (what a stopped fill had written whole and the next one took up); `flattens_total` |
| Peers | `peer_dials_total`, `peer_dial_micros_total`, `peer_connection_reuses_total`, `peer_seeds_total`, `peer_seeded_reads_total`, `peer_fetched_bytes_total` (the part of `fetched_bytes_total` that peers sent); `peer_probe_held`, `peer_probe_refused`, `peer_probe_timeouts`; `peer_serve_requests`, `peer_serve_bytes`, `peer_serve_busy`, `peer_serve_busy_background`, `peer_serve_unauthorized`, `peer_serve_not_held`, `peer_serve_read_failures` |
| Devices | `started_disks`, `started_disk_takes_total{found}`, `started_disks_retired_total`, `started_disk_resizing`, `started_disk_resizes_total{outcome}`, `started_disks_ahead_total`, `started_disk_resize_seconds_total`; `started_memory_devices`, `started_memory_takes_total`, `started_memory_resizes_total`, `started_memory_ahead_total`, `started_memory_resize_seconds_total`; `device_stock_available{shape}`, `device_stock_target{shape}` (`memory`, `disk`, `other`; where the memory and disk shapes are one, `memory` carries both), `device_stock_hits_total`, `device_stock_misses_total`, `device_stock_refill_failures_total`; `ublk_host_devices`, `ublk_host_device_limit`, `ublk_devices_held`, `ublk_pool_queued_tasks`, `ublk_starts_total{queues}` (`5` for five or more), `ublk_start_enomem_retries_total`, `ublk_elevator_switches_total{outcome}` (`already`, `removed`, `unchanged`), `ublk_elevator_seconds_total{outcome}`, `ublk_start_scan_requests_total`, `ublk_scanned_starts_total` |

The remote process's families are named `agentrun_remote_<name>`; the control process reports `agentrun_remote_up`, the node
caches (`cache_*{cache}`, `sparse` or `hydration`) and the replica rounds.

## Control plane

| Family | Meaning |
|---|---|
| `agentrun_list_nodes_unreached_total`, `agentrun_list_anchors_unread_total` | Nodes a list did not reach, and lists that did not read the archived sandboxes: the only sign that an E2B list was partial. The log names the nodes |
| `agentrun_list_nodes_asked` | Nodes a page of a list asked. It follows the nodes that hold the tenant; near the number of nodes, the replica has no rosters (`agentrun_fact_streams`) |
| `agentrun_list_records_dropped_total` | Records a list left out because they do not read. Any is a defect |
| `agentrun_policy_snapshot_age_seconds` | Age of the tenant policy snapshot a replica serves from: how long ago the store last answered it or said that nothing is newer; a replica that booted from its boot snapshot starts at the file's age |
| `agentrun_node_table_age_seconds` | Age of the node table a replica routes by: how long ago its newest read of the whole registry was sent ([control-plane/api-servers.md](../control-plane/api-servers.md#the-node-table)) |
| `agentrun_nodes_unadmitted` | Registered nodes whose incarnation this replica's configuration does not admit. Above 0 for 10 minutes, a reload is missing or was refused: alert on it |
| `agentrun_api_node_feed_rows_total`, `agentrun_api_node_registry_reads_total{why}` (`first`, `periodic`, `refused`) | Rows the node watch answered, and reads of the whole registry |
| `agentrun_api_not_here_disagreements_total` | Questions of a public ingress whose answer would have been a node that had just told it that it does not hold the sandbox. The node's control process and network process disagree, and the log line names it: alert on growth |
| `agentrun_api_owner_unavailable_total{reason}` (`table_unread`, `table_behind`, `not_admitted`, `birth_node_silent`, `owner_not_in_table`, `owner_silent`, `anchor_unread`, `moving`) | Requests answered that their sandbox's owner is unavailable, by why. `moving`: a kill met another anchor three times |
| `agentrun_api_kill_tombstones_total{found}` (`run`, `pending`, `archive`) | Tombstones that kills and the ends nodes report wrote over an anchor, by what it said |
| `agentrun_api_kill_rounds_total{rounds}` (`one`, `two`, `three`, `spent`) | Kills of sandboxes with an anchor, by the anchors they had to act on. `spent` above a few an hour: sandboxes move faster than they can be killed |
| `agentrun_api_unknown_tags_total{answer}` (`absent`, `found`, `behind`) | Sandbox IDs whose tag no node of the table bears, by what came of them |
| `agentrun_directory_entries`, `agentrun_directory_owners` | Sandboxes the replica's own view of the directory holds, and the node incarnations they name ([control-plane/anchors.md](../control-plane/anchors.md#local-view)). The first follows the live sandboxes of the cell; one that only rises is a defect |
| `agentrun_directory_changes_total{result}` (`written`, `unchanged`, `conflict`, `refused`, `dropped`, `failed`) | Directory changes sent to Redis, by what came of them. A `failed` change waits again. `dropped` above 0: Redis did not answer for long, and other replicas ask nodes for those sandboxes: alert on it |
| `agentrun_directory_pending` | Directory changes that wait for Redis. Above 1,000 for a minute: alert on it |
| `agentrun_directory_oldest_pending_seconds` | How long the oldest of them has waited, as of the last change or try. Above 60 for a minute: alert on it |
| `agentrun_directory_hints_unusable_total{source}` (`local`, `shared`) | Directory entries passed over because they name a node that the replica's node table does not |
| `agentrun_derived_calls_total{call,result}` (`directory_read`, `directory_write`, `quota`, `deadlines`, `clock`, `announce`; `ok`, `error`, `silent`, `unsent`) | Calls to Redis, of API servers and the admin worker. `silent`: no answer within `redis.deadline_ms`, or the connection broke. `unsent`: Redis had been silent, so the call failed at once. Both together above 1% for 5 minutes: alert on it |
| `agentrun_derived_connected`, `agentrun_derived_connections_total` | Whether Redis answers (1), or calls to it fail at once (0); and the connections made, one for each that replaced a silent one |
| `agentrun_deadline_replaces_total{reason}` (`first`, `missing`, `unconfirmed`) | Whole deadline hashes the admin worker wrote ([control-plane/store.md](../control-plane/store.md#the-deadline-mirror)). `missing`: Redis lost data |
| `agentrun_fact_streams{state}` (`open`, `closed`) | The replica's fact streams, by whether the node has stated its roster on them. `closed` above 0 for a minute: the node refuses the stream or cannot be reached |
| `agentrun_roster_frames_total{outcome}` (`reset`, `applied`, `ignored`, `gap`, `digest_mismatch`) | Roster frames, by what they did. The last two end the stream; more than a few a day is a defect |
| `agentrun_directory_foreign_tag_total` | Sandboxes a node reported that another node created and nothing moved. Any is a defect or a hostile node: alert on it |
| `agentrun_resumes_joined_total` | Resumes of an archived sandbox that waited for one under way at the replica |
| `agentrun_resume_settle_total{action}` (`confirm`, `revert`, `pass_over`, `fence`, `wait`) | What resumes did with pending restores, each time they looked at one ([lifecycle/archive.md](../lifecycle/archive.md#settling-a-pending-restore)) |
| `agentrun_restore_targets_passed_over_total{evidence}` (`withdrawn`, `silent`) | Targets of a restore or of a move that were given up as lost. More than a few a day names nodes that die, or a way to them that breaks |
| `agentrun_roster_claims_total{answer}` (`vouched`, `refused`, `obsolete`, `conflict`) | Restored sandboxes a roster claimed, by whether the anchor names the node at that tenancy, says nothing of the run, says that the sandbox left it, or names another node at that tenancy (a defect: alert on any) |
| `agentrun_obsolete_runs_total{outcome}` (`discarded`, `already_ended`, `stale`, `failed`) | Runs that their sandboxes have left and a node was told to end ([lifecycle/archive.md](../lifecycle/archive.md#obsolete-runs)) |
| `agentrun_obsolete_runs` | Such runs that still wait for their nodes; one that does not fall names a node that cannot end them |
| `agentrun_snapshot_releases_total{result}` (`released`, `refused`, `unreached`, `unknown_node`, `dropped`) | Deleted snapshots whose node was told to drop their files ([artifacts/collection.md](../artifacts/collection.md#node-side-collection)); all but `released` leave them to the node's disk guard |
| `agentrun_create_defaults_fingerprint` | One number for the shape, TTL and network of a create that names none, and for the classes. The replicas of a cell must agree on it; replicas of two releases may differ while a roll-out lasts |
| `agentrun_policies_unpushed` | Configured tenants whose policy the store has neither taken nor refused yet |
| `agentrun_policies_stale` | Configured tenants whose file states an older credential epoch than the store holds; their tokens are refused on this replica |
| `agentrun_template_reads_total{source}` (`catalog`, `kept`, `store`) | Template versions read for creates, by where the read was answered: the catalog, an earlier answer of the store under the same generation, the store |
| `agentrun_create_seconds{served_from}` (`template`, `snapshot`, `warm`, `none`; histogram, 100 µs to 120 s) | The time from a create's arrival at the API server to its answer, by where its sandbox came from; `none` for one that failed |
| `agentrun_create_step_seconds{step}` (`resolve`, `prepare`, `take`, `quota`, `place`, `answer`; histogram) | Where that time went. The steps of a create add up to the whole; `place` is split further by `agentrun_placement_step_seconds` |
| `agentrun_archived_resume_seconds{result}` (`ready`, `moved`, `failed`; histogram, 100 µs to 120 s) | The time of the resume of an archived sandbox, or of the restore from its replica, by how it ended; `moved` where the sandbox was somewhere else by then. All who wait for the same sandbox are one resume |
| `agentrun_archived_resume_step_seconds{step}` (`plan`, `bring`, `assign`, `restore`, `settle`, `confirm`; histogram) | Where that time went; the steps add up to the whole. `plan` reads the archive and chooses a node, `bring` has a checkpoint that only nodes hold sent to that one, `assign` writes the node on the anchor, `restore` waits for the node, `settle` finds out what became of a restore that gave no answer or that another resume sent, and `confirm` waits for the store to confirm the run: 250 ms at most, so many there mean a slow store |
| `agentrun_creates_total{result}` (`created`, `invalid`, `denied`, `not_restorable`, `quota`, `queue_full`, `no_capacity`, `host_faults`, `guest_fault`, `ambiguous`, `deadline`, `cancelled`, `internal`) | Creates by how they ended; one whose caller left before the answer is `cancelled` |
| `agentrun_warm_takes_total{result}` (`running`, `frozen`, `offered`, `no_profile`, `uncovered`, `no_stock`, `refused`, `lost`, `unanswered`, `restart_failed`, `late`) | What warm stock did for each create that came as far as asking for it, counted once a create: the first three were served from stock. `lost`: the take failed at a node after it had picked a sandbox, which is gone. Stock that is paid for and not used shows as `uncovered` (no profile covers what the creates ask) or `no_stock` (too little is kept): less than half of all but `no_profile` served from stock for 10 minutes is worth a look |
| `agentrun_warm_refills_total{result}` (`built`, `failed`, `at_count`, `at_bound`) | Replacements of taken stock: built by this replica, left to the warm controller after a failure, not needed, or past 64 at once |
| `agentrun_template_announcements_total{event}` (`announced`, `lost`, `heard`) | Template generations the replica announced through Redis, those Redis did not take, and those of other replicas it heard that were higher than its own |
| `agentrun_api_nodes_admitted`, `agentrun_api_nodes_reported` | Nodes the registry admits, and those of them that stated what they hold since the replica started. The second far below the first long after a start: a node's fact connection fails |
| `agentrun_template_catalog_names`, `agentrun_template_catalog_bytes` | Registered names the replica's catalog holds, and their bytes as the store encodes them; the bounds are 200,000 names and 256 MiB |
| `agentrun_templates_uncovered` | Names with a ready startup checkpoint, some node class of the cell restoring none of them; counted every 60 s over the nodes that take creates. It rises on the day a node class joins the cell or changes its VMM: a read of the template names the class, and a startup build that names it makes the checkpoint |
| `agentrun_e2b_starts_total{from}` (`startup`, `unprepared`, `other_network`, `no_node`, `other_size`) | Creates through the E2B facade, by what they start from: a startup checkpoint, or the version's disk because none is ready, the ready ones are of another guest network, no node that takes creates restores one, or the create names another size than they have |
| `agentrun_operation_streams`, `agentrun_operation_streams_refused_total{scope}` (`tenant`, `replica`) | Event streams of operations a replica holds open, and those it refused by whose bound was met ([contracts/api/README.md](../contracts/api/README.md#synchronous-answers-and-operations)) |
| `agentrun_api_requests_total{route,code}` | Requests of tenants. `route` is the contract's name of the operation, with `e2b_` before one of the facade, and `unknown` where nothing is served. `code` is the public error code, `ok`, `client_left` where the client went away first, or `uncoded` for an error the server gave no code. A pair that never occurred is absent. Alert on any `internal`, and on `createSandbox` ending in other than `ok` for more than 5 % of 10 minutes |
| `agentrun_audit_events_dropped_total` | Lines that the audit file lost: the queue was full, or the disk took no write. Alert on any ([audit](../security/audit.md#changes)) |
| `agentrun_api_request_seconds{class}` (`read`, `list`, `verb`, `create`) | The time from a request's arrival to its answer's head, up to 600 s. Alert on a p99 of `read` above 250 ms for 10 minutes |
| `agentrun_api_connections`, `agentrun_api_connection_waits_total`, `agentrun_api_connections_refused_total` | Connections a replica holds, the times it was full when the next one could come, and those it closed because their client address has as many as it may ([control-plane/api-servers.md](../control-plane/api-servers.md#one-server-every-route)) |
| `agentrun_node_registrations_refused_total{why}` (`malformed`, `address`) | Registrations refused because an address does not read or because no node of the cell can be there; the log names the node and the field. Any is a wrong node file or a node that is not itself |
| `agentrun_api_platform_calls_without_certificate_total{role}` (`node`, `data_plane`, `warm_controller`, `migrator`, `operator`, `metrics_scraper`) | Calls of platform callers over TLS without a certificate of the cell, refused where `api.platform_certificates` is `required` ([security/isolation.md](../security/isolation.md#transport-between-processes)) |
| `agentrun_api_requests_crowded_out_total{scope}` (`tenant`, `replica`) | Requests refused because their tenant or the replica has as many open as it may |
| `agentrun_e2b_unknown_fields_total` | Requests through the E2B facade refused for a field the qualified SDK release does not send, which a later release may; the log names each of the first 32 such fields once |
| `agentrun_e2b_sdk_requests_total{lang,release}` (`python`, `js`, `other`; `before_2_51`, `from_2_51`, `other`) | Requests through the E2B facade by the SDK that their user agent names; from 2.51.0 on a create and a connect go to paths of their own. Read it before a change that a release would feel. The log shows each call that no route serves, at most ten a minute: its method, its path without what names a resource, and the SDK |
| `agentrun_e2b_connect_waits_total{state}` (`creating`, `pausing`, `archiving`) | Connects that met a sandbox in a transition and waited for it: the time is that of `agentrun_api_request_seconds` |
| `agentrun_e2b_unanswered_total` | Sandboxes that were ready when the client of their create had left: each is ended |
| `agentrun_api_rate_limit_requests_total{group,mode,decision}` | Rate limiter checks (`allowed`, `limited`) ([contracts/api/README.md](../contracts/api/README.md#rate-limits)) |
| `agentrun_api_replicas{source}` (`configured`, `observed`) | The API servers that a tenant's budgets are divided by; alert where `observed` is not `configured` for an hour ([control-plane/api-servers.md](../control-plane/api-servers.md#rate-limits)) |
| `agentrun_placement_node_evidence_total{kind}` (`fault`, `busy`, `success`), `agentrun_placement_degraded_nodes`, `agentrun_placement_tripped_nodes`, `agentrun_placement_fault_subjects` | The fault board; its census walks the shards only while the board is not empty ([control-plane/scheduling.md](../control-plane/scheduling.md#fault-scores-and-refusal-memory)) |
| `agentrun_placement_live_nodes_lowest`, `agentrun_placement_result_backlog_largest` | Read these two first: the fewest nodes the replica saw live and the most answers that waited for its engine, each since the last scrape |
| `agentrun_placement_fact_slot_oldest_milliseconds`, `agentrun_placement_state_resyncs_total{reason}` (`gap`, `digest`, `unknown_entry`) | The oldest node fact the engine has not applied; state resyncs |
| `agentrun_placement_dials_failed_total` | Dials that opened no placement channel. A node that is away adds one about every 30 s for each replica; the log names it, and why, once |
| `agentrun_placement_channels_ended_total{reason}` (`closed`, `transport`, `refused`, `no_full_report`) | Placement channels that ended. Each `refused` is a node whose inventory or frame breaks the contract: the log line of the channel names the node and the field, and no create reaches it until that is repaired |
| `agentrun_admin_fact_stream_gaps_total{reason}` (`base`, `digest`, `unknown_entry`), `agentrun_admin_fact_stream_ended_total{reason}` (`transport`, `ended`, `refused`, `roster_gap`, `roster_digest`, `no_full_report`, `silent`) | The admin worker's own streams of the same facts |
| `agentrun_placement_step_seconds{step}` (`queued`, `sent`, `accepted`), `agentrun_placement_turn_seconds{part}` (`results`, `commands`, `admission`, `other`) | The steps of a placement, without the node's start; the parts of an engine's turn ([control-plane/scheduling.md](../control-plane/scheduling.md)) |
| `agentrun_placement_rounds_total`, `agentrun_placement_grants_total`, `agentrun_placement_dispatch_errors_total`, `agentrun_placement_fairness_rebuilds_total` | Admission rounds and their grants; creates the engine could not queue or dispatch; sums of the fairness made again after an error |
| `agentrun_placement_nodes_assessed_total`, `agentrun_placement_walks_total{end}` (`found`, `exhausted`, `whole`) | The cost of choosing a node |
| `agentrun_placement_attempts_total{mechanism,result}` (`direct`, `offer`; `accepted`, `capacity`, `busy`, `stale`, `fault`, `refused`, `unknown`) | Attempts by what the node answered. A rising share of `unknown` comes before ambiguous creates |
| `agentrun_placement_tickets_total{end}`, `agentrun_placement_offers_total{end}` (`redeemed`, `declined`, `expired`, `cancelled`, `terminated`, `node_lost`) | Wait tickets and offers by how they ended |
| `agentrun_placement_wire_repaired_total{what}` (`busy_without_wait`, `wait_of_another_code`, `fixed_subject`) | Refusals of nodes that contradicted themselves, by what was read without. It stays 0: anything else is a node of another build, or a fault of one ([contracts/placement.md](../contracts/placement.md)) |
| `agentrun_placement_clock_skew_refusals_total` | Creates a node refused because their deadline had passed, while the replica's clock left them more than a second. It stays 0: the log line names the node whose clock runs ahead |
| `agentrun_placement_wait_events_lost_total` | Ticket waits asked anew because their queue of events was full. It stays 0 |
| `agentrun_placement_stock_builds_declined_total` | Builds of warm stock not sent because room was not plentiful. Steady growth with empty stock means the cell is short of room, not that the warm controller failed |
| `agentrun_placement_requeues_total{reason}`, `agentrun_placement_attempts_passed_over_total{reason}` (`node_lost`, `node_left`, `no_record`, `deadline`), `agentrun_placement_strays_total{reason}`, `agentrun_placement_undelivered_total` | Creates queued again; attempts an operation went on without (how often two sandboxes are possible); sandboxes nobody asked for any more; placed sandboxes whose caller was gone before its answer was complete |
| `agentrun_api_strays_total{end}` (`ended`, `not_held`, `gave_up`, `dropped`) | Sandboxes no caller has that this replica was to kill, by how that ended. `gave_up` and `dropped` run until their TTL: alert on them ([lifecycle/create.md](../lifecycle/create.md#strays)) |
| `agentrun_api_quota_charges_left_total` | Quota charges left to the reconcile: too many ended creates waited for what became of their attempts, or the derived state did not take the charges back |
| `agentrun_admin_passes_total{kind}`, `agentrun_admin_passes_lease_lost_total` (`fork`, `template_prepare`, `template_publish`, `toolkit_build`) | The admin worker's passes over coordinated operations: those started, and those that ended without their operation's lease. A row of the second means a store that does not answer renewals, or two workers that take operations from each other |
| `agentrun_admin_open_operations{kind}`, `agentrun_admin_oldest_open_operation_age_seconds{kind}` | The open operations that the worker coordinates, and the age of the oldest one, at the last whole sweep. An age above the kind's deadline plus a minute is a defect: every operation ends |
| `agentrun_admin_toolkit_build_seconds{outcome}` (`ready`, `failed`) | Toolkit builds, from the call that asked for one to its settlement; the count of `failed` is the number of failed builds, overdue ones among them |
| `agentrun_admin_operations_expired_total` | Operations that the round ended at their deadline: pauses and migrations that no node finished, and a minute later whatever a pass did not end |
| `agentrun_admin_rounds_total{loop}`, `agentrun_admin_round_seconds{loop}` (`tenure`, `reconcile`, `contacts`, `master`, `moves`, `warm`) | The rounds of the admin worker's loops, and how long each took ([control-plane/workers.md](../control-plane/workers.md#loops)) |
| `agentrun_admin_step_seconds{step}`, `agentrun_admin_steps_cut_total{step}`, `agentrun_admin_steps_failed_total{step}`, `agentrun_admin_step_last_success_timestamp_seconds{step}` (`contacts`, `deadlines`, `reap`, `settle`, `targets`, `quota`, `prune`, `retired`, `notices`, `replicas`, `handoffs`, `evacuations`) | The steps of the tenure holder's rounds: how long each took, those that ended with their time budget and go on in the next round, those that failed, and when each last did all of its work. The timestamp is 0 on a worker that never held the tenure. Alert where the newest over the replicas is older than ten minutes: that step has more to do than its budget, or cannot do it |
| `agentrun_admin_probes_total{outcome}` (`answered`, `unreachable`, `dial_answered`, `dial_silent`, `heard_elsewhere`, `not_asked`, `no_stream`), `agentrun_admin_reap_halts_total` | What the reap found of the nodes that were silent for `evict_after_secs`, once a round and node, and the rounds in which too many were silent at once to judge any. `unreachable`: its expired sandboxes are ended. `dial_silent`: nothing answered this worker, for the first round. `heard_elsewhere`: an API server hears it, so the path from the worker to it is broken. `not_asked`: too few API servers said whether they do, or no migrator token is set. `no_stream`: nothing could be dialled ([control-plane/workers.md](../control-plane/workers.md#lost-node-reap)) |
| `agentrun_admin_host_lost_total`, `agentrun_admin_retired_unsettled` | Sandboxes that ended with a host an operator retired, and the retired incarnations at which an anchor may still be active. One above 0 for an hour: a replica there is not restored ([control-plane/workers.md](../control-plane/workers.md#retired-hosts)) |
| `agentrun_admin_pending_restores`, `agentrun_admin_restores_in_doubt`, `agentrun_admin_open_notices`, `agentrun_admin_oldest_notice_age_seconds`, `agentrun_admin_replicas_waiting` | What the tenure holder's last whole look left open: restores no node confirmed, those of them past their lease, notices owed to nodes and the age of the oldest, sandboxes of lost nodes that wait for their replica. 0 on the others. A restore in doubt for an hour: its node could not end the VM of a failed restore, and the sandbox stays `restoring` until it can. The age grows while a node is away; `replicas_waiting` that does not fall means sandboxes nobody can restore |
| `agentrun_admin_recoveries_total`, `agentrun_admin_recoveries_refused_total{reason}` (`capacity`, `artifact`, `tenant`, `conflict`, `unanswered`, `other`) | Replica restores an API server took, and those refused. `capacity`: add nodes; `artifact`: the replica cannot be read, so that sandbox is lost unless its objects come back |
| `agentrun_admin_nodes_without_token` | Admitted nodes that the file of node tokens has no line for. Above 0: the worker reaches none of them, so they get no templates and no warm stock ([control-plane/workers.md](../control-plane/workers.md#settings)) |
| `agentrun_admin_nodes_without_stream`, `agentrun_admin_nodes_without_targets` | Admitted nodes whose fact stream does not speak, and those that did not take the current templates and toolkits: a create on one of the second may prepare its template again |
| `agentrun_admin_templates_not_pushed` | Template versions that starts restore and that no node is told of, because the set of 1,024 is full. The latest version of each distributed name is always in it ([control-plane/templates.md](../control-plane/templates.md#distribution)). Above 0: the first start of such a version on a node is slow; withdraw the distribution of names that nobody starts |
| `agentrun_admin_quota_reconciles_total`, `agentrun_admin_quota_rounds_failed_total{reason}` (`policies`, `facts`, `roster`, `store`, `redis`, `fence`, `time`) | The admin worker's quota rounds: those that wrote each tenant's counter, and those that were due and wrote none. `facts`: no admitted node's stream speaks; `roster`: a node named a sandbox for a tenant its ID does not. A row of failures longer than two quota intervals leaves the counters unbelieved, and `agentrun_api_quota_uncounted_total` starts to move |
| `agentrun_admin_secret_reloads_total{result}` (`taken`, `refused`) | The admin worker's secret files read again. `refused`: a file breaks the rule for secrets or two identities hold one secret; the worker goes on with what it had ([control-plane/workers.md](../control-plane/workers.md#settings)) |
| `agentrun_api_quota_uncounted_total` | Creates and forks that met a full quota counter past the time its count is believed: no admin worker reconciles |
| `agentrun_placement_foreign_answers_total`, `agentrun_api_node_answers_refused_total{verdict}` (`foreign`, `unfit`) | Nodes' answers that named a sandbox they were not asked for (zero in a sound cell: read the error log for the node), and sandboxes killed since their record was of no use ([lifecycle/create.md](../lifecycle/create.md#the-fence-between-a-nodes-answer-and-the-caller)) |
| `agentrun_placement_charges{phase}`, `agentrun_placement_operations{state}` | Local charges and operations held; both return to zero in a cell at rest |
| `agentrun_placement_pressure_shapes{state}` | Request shapes by their pressure |
| `agentrun_placement_takes_total{result}` (`taken`, `refused`, `unanswered`, `refunded`) | Takes of warm stock sent to a node, by what became of them there; one create may ask up to 3 nodes |
| `agentrun_control_store_policy_snapshots_total` | Policy snapshots built: one for each change of a policy, a profile or a template a profile names, however many poll |
| `agentrun_control_store_connections_total{transport}` | Connections to the store API, `tls` or `cleartext`: a permissive store whose `cleartext` stands still can take `tls` alone |
| `agentrun_control_store_connections`, `agentrun_control_store_connections_cut_total` | Connections to the store API that are open, and those closed because no request came in their first 10 s |
| `agentrun_control_store_calls_total{outcome}`, `agentrun_control_store_reruns_total{cause}` | The control store's calls by how they ended, and its transactions run again inside a call. Alert on any `invariant`: a row the store cannot read. `overloaded` and `timed_out` say the replica or the database is too small; so does `calls_waiting` above 100 for a minute |
| `agentrun_control_store_calls_running`, `agentrun_control_store_calls_waiting`, `agentrun_control_store_queue_seconds` | Calls that hold a call thread, calls that wait for one, and how long they waited |
| `agentrun_control_store_transaction_seconds{call}`, `agentrun_control_store_transaction_statements{call}` | How long the transactions of each route were open, and how many statements each sent: every statement is a round trip to the database |
| `agentrun_control_store_connections_open`, `agentrun_control_store_connections_idle` | The replica's connections to its database |
| `agentrun_control_store_unreadable_rows_total` | Stored rows a list left out, because they do not read or no transition writes them; the log names each. Any increase is a defect or a damaged database: run `agentrun-store-maintenance integrity` |
| `agentrun_control_store_feed_lag_seconds` | How long the feeds have answered no newer write: the age of the oldest open write transaction of the PostgreSQL server, looked at every 5 s. Alert above 15 s ([operations/runbooks.md](runbooks.md#the-stores-feeds-stand-still)) |
| `agentrun_control_store_backlog{backlog}`, `agentrun_control_store_oldest_notice_seconds` | What waits in the store, counted every 60 s: `open_operations`, `overdue_operations`, `pending_anchors`, `handoffs`, `notices`, `tombstones`, `released_artifacts`, `purged_artifacts`; and how long the oldest notice has been owed. Alert on `overdue_operations` that stays above zero: no admin worker ends them |
| `agentrun_control_store_role_requests_total{role,token}` | Requests admitted to a role, by which token of its file they showed (`first`, `second`, `later`): an old token goes once its line stands still |
| `agentrun_admin_warm_actions_total{action}` (`create`, `create_failure`, `renewal`, `source_move`, `trim`, `retire`) | What the warm controller did: `trim` ended stock above a count, `retire` stock that no profile names ([control-plane/workers.md](../control-plane/workers.md#warm-controller)) |
| `agentrun_admin_warm_create_failures_total{reason}` (`snapshot_not_ready`, `snapshot_not_restorable`, `quota_exhausted`, `capacity_unavailable`, `template_unavailable`, `not_ready`, `create_failed`) | The warm controller's creates that made nothing, renewals included, by why. `capacity_unavailable`: add nodes; `quota_exhausted`: the tenant's quota is below what its profiles ask for; which profile it was says its `last_failure` |
| `agentrun_admin_warm_target{tenant,profile}`, `agentrun_admin_warm_stock{tenant,profile,state}` (`ready`, `creating`), `agentrun_admin_warm_backoff_seconds{tenant,profile}` | What each warm profile asks for, what serves it, and the time until a create of it that failed is tried again, at the last round. `ready` below the target for longer than a few rounds: the stock is not filled. The tenure's holder alone has these series. A profile whose source names no key has no stock and no backoff, and none has while `agentrun_admin_warm_blind` is 1. The first 255 profiles by tenant and ID have series of their own; the others are one more under `tenant="other"`, `profile="other"`: the sums of their targets and stock, and the longest backoff ([control-plane/workers.md](../control-plane/workers.md#warm-controller)) |
| `agentrun_admin_warm_lists_truncated_total` | Lists of warm stock that did not name all of a key's: a node did not answer, or there is more than one list names |
| `agentrun_admin_warm_blind` | 1 while the warm controller makes and ends no stock because it hears no node, or too few of them |
| `agentrun_collector_tenure_held`, `agentrun_collector_mode`, `agentrun_collector_rounds_total`, `_candidates_total`, `_doomed_total`, `_deleted_total`, `_tenure_lost_total` | The collector ([artifacts/collection.md](../artifacts/collection.md)) |
| `agentrun_collector_condemnation_age_seconds`, `agentrun_collector_unanswered_nodes`, `agentrun_collector_last_purge_timestamp_seconds` | How long the condemnation that waits has waited (0: none waits), the admitted nodes that have not answered it, and the last purge. An [alert](runbooks.md#nothing-is-collected) goes with the first |
| `agentrun_collector_unreached_bytes`, `agentrun_collector_unknown_keys`, `agentrun_collector_listing_seconds` | What the last walk over the origin found that no record reaches, up to a round's bound; the keys it met that no upload writes or whose upload time the origin did not say, which no collection deletes; and the time it took |
| `agentrun_collector_lost_total`, `agentrun_collector_artifacts_with_lost_objects`, `agentrun_collector_compared_timestamp_seconds` | [Copies the origin lost](../artifacts/collection.md#copies-the-origin-lost): found by the comparison, the artifacts that may name one, and when the last whole comparison began. Above 0, either of the first two is a loss of data |

The API server also counts its node watch (batches, events, failures, recoveries, snapshot reloads) and its policy refresh
(successes, failures, recoveries) as log event counters.

## Public ingress

No family names a tenant, a sandbox or a node: those are in the log.

| Family | Meaning |
|---|---|
| `agentrun_ingress_refusals_total{code}` | Requests the ingress answered itself, by the [code](../control-plane/ingress.md#errors) |
| `agentrun_ingress_sdk_calls_total{outcome}` (`passed_on`, `refused_ticket`, `refused_call`, `no_owner`, `late_owner`, `full`) | Requests to the SDK origin by how they ended here. `passed_on` is an answer of an owner, a refusal included: `agentrun_net_sdk_calls_total` of the node says what became of it |
| `agentrun_ingress_phase_duration_seconds{phase}` (`verify`, `lookup`, `connect`, `head`) | The time to an answer's head: the ticket's check; the choice of an owner, a question to an API server included; the wait for a connection to it, near 0 where one was open; from there to the head, which is the request's body, the node and the guest. The last three count once for each owner tried |
| `agentrun_ingress_ticket_checks_total{result}` (`remembered`, `full`, `refused`) | Ticket checks; `remembered` had its signature checked before |
| `agentrun_ingress_lookups_total{source}` (`cache`, `tag`, `api`), `agentrun_ingress_forwards_total{outcome}` (`answered`, `upgraded`, `not_here`, `unreachable`, `failed`, `timed_out`, `skipped`) | Where owners were found, and how the sends to them ended |
| `agentrun_ingress_body_resend_refused_total` | Requests that could go to no other owner because their body had gone to one |
| `agentrun_ingress_api_calls_total{outcome}` (`ok`, `final`, `credential`, `unanswered`) | Calls to the API servers. `credential`: every server that answered refused the ingress's token |
| `agentrun_ingress_node_table_nodes`, `agentrun_ingress_node_table_refreshed_timestamp_seconds`, `agentrun_ingress_node_table_refresh_failures_total`, `agentrun_ingress_node_table_empty_total` | The node table: its nodes, when it was last read, reads that failed, and answers without a node that were not believed |
| `agentrun_ingress_routes_dropped_total`, `agentrun_ingress_withdrawn_tunnels_total`, `agentrun_ingress_peers_unreachable` | Kept routes and tunnels ended because their node left the table; nodes marked as not answering |
| `agentrun_ingress_relays`, `agentrun_ingress_relay_limit`, `agentrun_ingress_tunnels`, `agentrun_ingress_admission_refusals_total{bound}` | Places in use and in all, WebSockets, and requests refused a place |
| `agentrun_ingress_client_connections`, `agentrun_ingress_accept_waits_total`, `agentrun_ingress_crowded_connections_total`, `agentrun_ingress_shed_connections_total`, `agentrun_ingress_descriptors{kind}` (`open`, `limit`) | Clients' connections and what bounds them |
| `agentrun_ingress_relays_cut_total{side}` (`owner`, `client`, `stop`) | Answers that ended after their head and before their end, and WebSockets the ingress ended. The client of an `owner` cut has a broken body under a status of 200 |
| `agentrun_ingress_streams_cut_total{reason}`, `agentrun_ingress_stalled_streams_total`, `agentrun_ingress_silent_connections_total` | Streams that the end of their shared connection cut; readers and connections ended because nothing moved |
| `agentrun_ingress_reloads_total{result}` (`ok`, `refused`) | Reloads of the configuration and its secrets |

What to ask when requests fail, in the order of the [failures](../control-plane/ingress.md#failures):

| Failure | Query |
|---|---|
| No API server answers | `rate(agentrun_ingress_api_calls_total{outcome="unanswered"}[5m]) > 0`, with `rate(agentrun_ingress_refusals_total{code="owner_unavailable"}[5m])` for the requests it costs |
| An API server refuses the token | `rate(agentrun_ingress_api_calls_total{outcome="credential"}[5m]) > 0` |
| An API server is slow | `histogram_quantile(0.99, sum by (le) (rate(agentrun_ingress_phase_duration_seconds_bucket{phase="lookup"}[5m])))` |
| No node table, or an old one | `agentrun_ingress_node_table_nodes == 0`; `time() - agentrun_ingress_node_table_refreshed_timestamp_seconds > 120` |
| The kept table file cannot be read or written | The log only |
| An owner node is down | `agentrun_ingress_peers_unreachable > 0`, `rate(agentrun_ingress_forwards_total{outcome="unreachable"}[5m])` |
| An owner takes requests and does not answer | `rate(agentrun_ingress_forwards_total{outcome="timed_out"}[5m])`; a slow guest first shows in the phase `head` |
| An owner restarts its network process | `rate(agentrun_ingress_forwards_total{outcome=~"unreachable\|failed"}[1m])` and `rate(agentrun_ingress_relays_cut_total{side="owner"}[1m])` rise together and end |
| Places run out | `agentrun_ingress_relays / agentrun_ingress_relay_limit > 0.8`, `rate(agentrun_ingress_admission_refusals_total[5m])` |

The ingress writes one line for each request at its answer's head: status, code, method, the form of its route, sandbox, port,
milliseconds and request ID, never the path or the query. Its own 5xx and `429` are warnings, at most ten a second for each code
and then one line with the count of the others; every other line is `debug`.

## Desktop gateway

| Family | Meaning |
|---|---|
| `agentrun_desktop_gateway_negotiations`, `agentrun_desktop_gateway_sessions`, `agentrun_desktop_gateway_sessions_limit` | Sockets without an accepted ticket; sessions, and the most there may be |
| `agentrun_desktop_gateway_negotiation_seconds{step}` (`first_frame`, `owner`, `x224`, `tls`, `total`) | What a desktop's start waits for; `owner` holds the wake of a paused sandbox |
| `agentrun_desktop_gateway_session_seconds` | How long sessions lasted |
| `agentrun_desktop_gateway_refusals_total{reason}`, `agentrun_desktop_gateway_relay_ends_total{cause}` | Sockets refused and sessions ended, by the [reason](../control-plane/desktop-gateway.md#refusals) and the [cause](../control-plane/desktop-gateway.md#close-codes) |
| `agentrun_desktop_gateway_relay_bytes_total{direction}` | Bytes of the desktop's stream |
| `agentrun_desktop_gateway_reloads_total{result}` (`ok`, `refused`) | Reads of the owner endpoints after a change or a `SIGHUP` |

## Operator

| Family | Meaning |
|---|---|
| `agentrun_operator_reconciles_total{resource,result}` (`sandbox`, `batch`; `settled`, `changing`, `refused`, `unknown`, `ended`, `failed`) | Reconciles by how they ended. `failed` is a write to Kubernetes that failed, a copy that was out of date among them |
| `agentrun_operator_api_calls_total{route,code}`, `agentrun_operator_api_call_seconds{route}` (10 edges, 10 ms to 120 s) | Calls to the public API by route (`create`, `list`, `get`, `pause`, `resume`, `kill`) and public code; `absent` is `not_found` and `gone`, `no_answer` a call without one |
| `agentrun_operator_resources{resource,ready}` (`true`, `false`, `unknown`, `unset`) | Resources by their `Ready` condition, counted every 5 s. `unknown` that stays names a node that does not answer: withdraw it |
| `agentrun_operator_duplicates_removed_total` | Sandboxes ended because another held their resource's place. Any is a create that was sent twice: a defect |
| `agentrun_operator_secrets_current` | 0 while the token or the certificate authority on disk is refused and the old ones stay in use |

## Small listeners

The metrics listener of each process, the control store's port for probes and the listener of the desktop gateway have one server, with bounds.

| Family | Meaning |
|---|---|
| `agentrun_http_connections`, `agentrun_http_connection_waits_total` | Open connections, and those that waited for a place |
| `agentrun_http_connections_cut_total{reason}` (`head`, `idle`, `stuck`) | Connections ended by the server: a request head that did not end, no request, nothing moving in an open one |

## Transport identity

Each process with a certificate ([security/keys-and-credentials.md](../security/keys-and-credentials.md#transport)) exports these.

| Family | Meaning |
|---|---|
| `agentrun_tls_certificate_not_after_timestamp_seconds` | The end of the certificate in use, in Unix seconds, the soonest where a process has more than one; 0 for none. After it no peer accepts the process: alert at a quarter of the certificate's life |
| `agentrun_tls_handshakes_total{result}` (`full`, `resumed`, `failed`, `hello_timeout`, `timeout`, `crowded`) | Connections of the process's listeners that ended their handshake or did not. `hello_timeout` sent no first message in time; `crowded` were too many of one address |
| `agentrun_tls_waiting` | Connections accepted whose handshake has not ended |
| `agentrun_tls_retired_total` | Connections of the process's clients that reached their hour and take no new request |
| `agentrun_tls_renewals_total{result}` (`renewed`, `unchanged`, `refused`) | Reads of the certificate's files after a change or a `SIGHUP`. `refused` left the old certificate in use, and a log line says why |

## Memory

The node's memory is the sum of bounded terms ([architecture/budgets.md](../architecture/budgets.md)); each term has a gauge:

| Gauge | Term |
|---|---|
| `agentrun_remote_decoded_cache_bytes` | The remote process's decoded block cache |
| `agentrun_remote_fetch_document_budget_held_bytes` | Documents in flight |
| `agentrun_remote_scheduler_write_behind_held_bytes{class}`, `agentrun_remote_scheduler_window_held_bytes` | Write-behind rooms and the window budget |
| `agentrun_remote_piece_pool_bytes` | Response pieces kept |
| `agentrun_host_memory_available_bytes`, `agentrun_host_memory_reserved_bytes` | The sampler's reading and the start reservations |
| `agentrun_vmm_memory_bytes` | The VMM leaves, from the `vms/` group's `memory.current` |

## Logs

| Rule | Detail |
|---|---|
| Structured | One line per event, compact text by default, JSON where `AGENTRUN_LOG_FORMAT=json` (or `pretty`): time, level, process, target, message, and the request, operation, sandbox and execution IDs where they exist |
| Configuration | The filter is the first of `RUST_LOG` and `AGENTRUN_LOG`, else `agentrun=info,warn`; an empty or invalid filter named explicitly fails the start. ANSI is on where standard error is a terminal (`AGENTRUN_LOG_ANSI` overrides; never for JSON); `AGENTRUN_LOG_LOCATION` (off), `AGENTRUN_LOG_TARGET` (on), `AGENTRUN_LOG_THREADS` (off) take 1/true/yes/on or 0/false/no/off, anything else failing the start. The first line is `logging initialized` with the service, version, pid, filter, format and switches |
| Request IDs | An inbound ID that parses as a UUID is kept; otherwise a UUIDv7 is minted and `events_total{event="invalid_request_id"}` counts it. The ID follows the request through a task-local to every nested client call; background work mints its own |
| Repeated failures | A failure tracker logs the first failure, then a reminder every period with the count, and on success the count of the incident that recovered |
| No secrets | No credential, environment value, header, payload or query string of the ingress |
| Hot paths log nothing | A relay loop, a read path and a fault path log only at an error or an end |
| `perf=debug` | Each create and restore logs one line of its timed parts (connect, handshake, agent marks, phases), so a burst can be split without a profiler |
| Rate | A repeated error logs once per interval with a count |
| Writer | A process writes its log to standard error through one `tracing` subscriber. The processes whose guests set how fast they log (the network process) and every egress worker use the lossy writer: events go through a queue of 8,192 to a writer thread (`log-writer`, which batches what it drains and flushes when the queue is empty), so the thread that logs never waits for the journal; the writer thread starts once the process has [restricted itself](../security/isolation.md#the-rulesets-of-the-node-processes), and the few lines before it go straight to standard error; an event that finds the queue full is dropped and counted in `agentrun_log_events_dropped_total`, which every process exports, at zero where nothing drops |

## The metrics library

Every process uses one library. A family is a `static` with a constant descriptor, so an invalid name or bad bucket edges fail
the build. Labels are closed enums, and a labelled family is an array indexed by them: no lookup, no lock. A counter or gauge
update is one relaxed atomic; a histogram is two, with no count field (`_count` is the sum of its buckets). A padded cell sits on
a cache line of its own; a sharded cell keeps one copy a thread, summed at a scrape (8 shards for phases and operations, 16 for
HTTP); only additive series may be sharded, and the build refuses a sharded gauge. One sorting encoder writes the classic text
format; a name conflict is counted, not written. Evidence (sandbox-lab): one HTTP request 19.8 ns at 1 and at 16 threads against
1,690 ns at 16 before; a third-party histogram was rejected at 2,254 against 14 ns at 16 threads (M-355).

**Every service process** exports `events_total{event}` (a closed set of events, each exported at zero from the start so a rate is
never absent), `http_requests_total{status_class}`, `http_request_duration_seconds` and `log_events_dropped_total`; the request
series are those of the process's serving listener (the control listener of a node, the public listener of the ingress, the data
listener of the network process), and a process that relays counts and times a request at its answer's head, an owner's or a
guest's relayed answer included. **Operation
timing**: phases are closed sets; a timeline emits `phase_duration_seconds{phase}`, `operation_duration_seconds{operation}`
(`vmm_create`, `vmm_restore`, `vmm_kill`, `vmm_checkpoint`, `volume_refill`, `native_network_attach`, `native_network_release`,
`rootfs_cut`, `checkpoint_resolve`, `closure_settle`, `sandbox_restore`, `publication_encode`) and
`operation_unattributed_seconds{operation}` (the total less the phases recorded) when it drops, so a failed operation reports too;
a lap costs one clock read, a measured phase two, and a nested phase is recorded without adding to the attributed time.

**Export.** `[metrics]`: `exit_snapshot` (`true`) writes the registry once at exit to `exit_file` (`<run_dir>/metrics/exit.prom` by
default); `[metrics.periodic]` writes it every `interval_secs` (at least 10) to its `file`, off unless named. Both paths are
absolute and differ.

## Rules

1. A counter only grows while its process runs; a reading is a change between two readings.

2. A gauge that a scrape reads is computed from state the process already holds; no scrape takes a store lock, and only the five usage families read a file per sandbox (a VMM's cgroup), on a blocking thread of the reads lane.

3. An update is one relaxed atomic; a series every worker thread updates is sharded, one copy a thread summed at a scrape, so it does not slow with the thread count ([The metrics library](#the-metrics-library)).
