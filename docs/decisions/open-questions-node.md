# Open questions: the node

| Field | Value |
|---|---|
| Status | Register. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The gaps the node's lifecycle verbs, disks, memory folds, mounts, network policy updates, startup builds and acceptance harnesses met, with the reading each took |
| Owner area | decisions |
| Depends on | [decisions/open-questions.md](open-questions.md), [decisions/register.md](register.md) |

A part of [open-questions.md](open-questions.md). Each entry is a gap or a conflict that an implementation step met in this design; **Meanwhile** or **Reading taken** names what the implementation does until the owning page decides it.

## Found while building the macOS acceptance harness

### Where a cell-level acceptance test lives

[implementation/test-strategy.md](../implementation/test-strategy.md#levels) runs integration and acceptance on Linux/KVM hosts,
and [architecture/workspace.md](../architecture/workspace.md#tests) puts integration tests in a crate's `tests/`. The node's
processes are composed by `agentrun-daemon`, but no crate composes a cell: a control-plane crate may not reach the node
(rule 8), and the daemon may not name the CLI (rule 11). **Meanwhile**: the harness that runs the acceptance scenarios on a
macOS or Linux host without KVM is an integration test of `agentrun-bench` (`tests/acceptance`, its own runner): a tools
crate may depend on any crate, and only `agentrun-bench` may depend on another tools crate. It composes the daemon's
processes, the control store, the API servers, the admin worker and the SDK in one process, runs the CLI as its built
binary, and writes a scoreboard of every scenario. A check that needs a Linux/KVM host is reported with its reason, never
run against a mock that tests nothing of ours. A host that sleeps (a Mac, or the VM a Mac runs) pauses a run and moves its wall clock on at the wake, so every
wall-clock deadline passes at once: **Reading taken**: a watcher compares the wall clock with the monotonic clock
(which a sleep does not move) every 0.5 s and counts each step of the wall clock past 2 s; the scoreboard records the
steps for the run and for each scenario and marks a run with any as one whose timings and deadlines are void
(`clock_jumped`). A drift is no step: the development VM's wall clock runs about 2 % ahead of its monotonic clock, which a
comparison of the run's two ends would mark on every run. On macOS the runner holds `caffeinate -dims` for its own life. A run in
the Mac's VM keeps the Mac awake only from the Mac's side (`caffeinate -dims limactl shell …`).

### Kill points without a debugger

[implementation/fault-injection.md](../implementation/fault-injection.md#kill-points) stops a debug build at a named boundary
with a debugger and sends `SIGKILL`; the simulated backend's VMs live in the process that runs it, so a killed process takes
its guests with it. **Meanwhile**: on a host without KVM the harness stops the driver's operations at their entry and
return (boundaries the breakpoint means names) through the simulated host's breakpoints, then crashes the control process in
the same OS process: its engine halts where it stands, the stopped thread never runs again, and a new control process over
the same directories and simulated host takes inventory. The boundaries between two commits that no driver call or guest
request marks (`P4`, the encode's `E1` to `E4`) stay for the debugger harness on Linux.

### The simulated guest's workload

[vmm/README.md](../vmm/README.md#the-simulated-backend) gives the simulated backend "a deterministic regular exec"; its guest
answers readiness, the seed and the node's lifecycle requests, and refuses exec, files and PTY sessions as `unsupported`.
**Meanwhile**: the simulated host takes a workload that serves each agent-port connection in place of its built-in agent,
through a relay that carries bytes only while the guest's vCPUs run; the harness serves the agent core there over a
platform of host processes, so exec, transfers and PTY sessions cross the SDK, owner ingress, tickets and the relay as on a
real node. The built-in exec stays to be written.

### One simulated host per system directory

A `SimHost` outlives each backend over it, as a host outlives its control process, but the daemon built a new host at each
start of the control process, so a control process restarted in the same OS process found no VM. **Meanwhile**: the
daemon's simulated backend takes the process-wide host of its system directory (`SimHost::shared`); a development node
runs one control process per OS process, so nothing else changes.

### A macOS guest's second pointer

[guest/macos.md](../guest/macos.md) gives a macOS launch a tablet and a mouse, and the pointer requests of
[guest/desktop-services.md](../guest/desktop-services.md#screen-and-pointer) include wheel turns, which only the mouse
(relative axes and a wheel) carries; the node stages, moves and rewrites one pointer socket. **Meanwhile**: the VMM serves
`input` entries of both kinds and the driver's model names both, but a create and a restore describe the tablet alone,
until the pointer service lends the mouse's socket beside the tablet's.

## Found while building the node's lifecycle verbs

### What the binding digest of a native admission names

[node/network/enforcement.md](../node/network/enforcement.md#admissions-and-marks) gives an admission's `policy_digest` as the effective
digest, while the node's interfaces named a start's binding by the semantic digest of its selection alone, which no policy source can map
back to content and which does not change with the inspection profile, the DNS servers or the deny set. **Meanwhile**: a native start binds
its network in the node's policy catalog: the pins resolve to content the tenant's scope still binds (the ceiling and inline content
intersect as restrictions), the composition is checked against the profile, and the binding is kept under its effective digest
(`bindings/<digest>.json` beside the catalog's contents), which the native network's policy source resolves for the hub's interception and
the egress workers. A standalone node binds the inline document alone. A native node opens the catalog whether or not a cell fills it.

### A lifecycle patch and the running deadline

[contracts/api/sandboxes.md](../contracts/api/sandboxes.md#patch-kill-and-delete) says a lifecycle patch of a running sandbox restarts
nothing, without saying whether a new TTL moves the deadline it runs to. **Meanwhile**: a patch replaces the row's labels and lifecycle in
one write with its operation and leaves the running deadline where it is; the new TTL counts from the next start, touch or resume. A
standalone node's default TTL stands where the patched policy names none, as at create.

### The journal of an environment update and an application restart

[lifecycle/README.md](../lifecycle/README.md#rules-every-transition-keeps) journals a mutation before its first side effect, and
[guest/linux-agent.md](../guest/linux-agent.md#environment) makes the agent the fence of a delivery: it refuses another run's epoch and a
lower revision, an equal revision needs equal values, and it keeps a replacement's outcome under its key. **Meanwhile**: an update and a
restart are committed with their operation once the agent answered; a retry of one whose commit was lost meets the agent's answer again, so
recovery has nothing to finish. The row keeps the environment's epoch, revision and names, never its values; a patch that removes names
reads the guest's map and replaces it. A restored run's environment section is dropped (a reseed renews the epoch) and the next read asks
the guest. An update's reader group is delivered to the agent, which keeps it for the file from that revision on, and the status answers
the group the agent states. `envd_applied` says whether the SDK daemon holds the revision; while a daemon starts or is replaced the status
says `envd_pending` instead, since the daemon takes the whole map before its route opens.

### The operation of the resize after a sized resume

[lifecycle/resize.md](../lifecycle/resize.md#a-resume-that-names-a-size) derives it as `v8(resume operation ‖ "resume-resize")` without
fixing the bytes of `‖`. **Meanwhile**: `v8(H("agentrun-resume-resize", resume operation))` with the shared hash, its digest that of the
resize route over `{vcpus, mem_mib}`. A standalone node is its own API server and resizes after the restore; a node control resume checks
the size and leaves the resize to the API server.

### A pause's `reuse`

`NodePauseRequest.reuse` is a hint that a snapshot will be restored many times, never a promise. **Meanwhile**: the node accepts it and
keeps nothing of it: it prices a clone of the checkpoint at its first restore either way.

### Guest diagnostics and the memory guard at a start

[contracts/node-control.md](../contracts/node-control.md#bodies) carries `diagnostics` and `memory_guard` on a start. **Meanwhile**: a
memory guard is sent to the ready guest (`SetMemoryGuard`), and a start that turns diagnostics off asks for nothing; one that turns them on
is refused `unsupported_combination`, since the node runs no recorder (no drain, no store of samples) yet.

### An artifact's release while something holds it

`POST /internal/v1/artifacts/{id}:release` drops the node's row of an artifact nothing will consume here again. **Meanwhile**: a release
of an artifact a live row stands on, an archive owes or a publication runs on is refused, since the caller's notice raced a consumer; one
the node does not hold answers `dropped: false`.

### `artifact_unavailable` on a create

[contracts/errors.md](../contracts/errors.md#the-nodes-answers-on-the-wire) maps a create's host fault to `capacity_unavailable` and an
artifact that cannot be read now to `artifact_unavailable`, while the node answered both as capacity. **Meanwhile**: a create answers
`artifact_unavailable` as it is; a remote process or a backing that failed stays a create's host fault (`capacity_unavailable`).

### A boot over a served root

[node/disks/roots.md](../node/disks/roots.md) serves a boot whose template's disk the node does not hold from a device under the
guest's local writer, keeps every boot there where `remote_block.serve_held_images` is on, and
[node/disks/README.md](../node/disks/README.md) names the setting. **Meanwhile**: a restore over a published closure is served so, and
no boot is. Both settings, `serve_held_images` and `serve_overlay_startup_builds`, are read from the node file and used by nothing; a
boot always lays its delta over a file the node holds, so a template whose disk is not held is pulled before its first boot. **What it
takes**, in order: the remote process reads the objects of a template the node file configures (a `complete-local` origin, since
today it reads the hydration and publication stores, peers and the durable origin); the template's record keeps its disk's chain
document and where its objects are; the launch planner is told the realizations it may take and reserves their devices; the boot's
layout opens the backing, stands the writer over the device and records the served closure; and startup builds, the settle of a
served disk, publication and adoption take a boot's served root as they take a restore's.

### A sentry start of a node-configured template

[sentry/integration.md](../sentry/integration.md#the-node) checks the backend, the guest and the tools pairing at create. **Meanwhile**: a
node-configured template checks its start's sentry options and the pairing at registration and keeps the rewritten boot line and the sentry
flag in the held template, and a boot checks the pairing again against the kit of the running process; a restore is not checked.

### Network slots of a simulated node

Every create of a cell asks for one native network slot (`native` is the only egress mode), and a node sells slots only
with its native network, which needs Linux (TAP queues, nf_tables, network namespaces); a managed node on the simulated
backend therefore could take no create of its cell. **Meanwhile**: a node on the simulated backend sells its configured
slots (`admission.max_network_slots`) with no native plane, as the backend takes a jail's TAP queues structurally: the
cell's placement and the node's ledger count them, and no guest gets a network. A real backend sells slots only with
its native network, as before.

## Found while running the acceptance scenarios on the simulated backend

### A second kill of an ended sandbox

[lifecycle/delete-expiry.md](../lifecycle/delete-expiry.md#kill) has a node answer a kill of an `ended` row `not_held`
and says a second kill under another key "answers `404` or `410` from the row or the anchor";
[contracts/api/sandboxes.md](../contracts/api/sandboxes.md) and `specs/openapi/public.yaml` say a repeat of
`DELETE /v1/sandboxes/{id}` answers the final record. **Reading taken**: the node's engine and its control verb keep
`not_held` (resolution reads the row or the anchor); a standalone node's public API, which is the resolver there, answers
the ended row's final record with `200`, and a read of the ended sandbox answers `410 gone` while the row exists.

### A kill whose VMM outlives its `SIGKILL`

The driver's `kill` answers `still_running` when the process outlives `SIGKILL` for the kill exit bound
([vmm/README.md](../vmm/README.md)), while a node's kill commits `ended` once the VMM has its signal
([lifecycle/delete-expiry.md](../lifecycle/delete-expiry.md#kill), V21). **Reading taken** (amended on issue 0124): the
node's kill sends the signal with `end` (a signal that cannot be sent is the "kill that cannot stop the VM") and **waits
for no exit**: it looks once, and a VMM not yet exited ends the run logically: the commit keeps its CPU and memory charged
to the VMM, and its exit releases the launch and the handle. The node keeps the instant beside the handle of each VMM that
outlives its `SIGKILL`, and an exit that comes more than the kill exit bound (2 s) after the signal is logged (`a killed
VMM exited long after its SIGKILL`). The kill had waited up to 2 s for the exit, and a killed VMM's exit waits in the host
kernel for the end of its KVM VM, which every VMM's end takes in turn: the wait bounded a burst's kills.

### The step budget of the shed before a pause

The pre-pause reclaim runs each step within `reclaim.step_budget_ms` (500) ([node/memory/README.md](../node/memory/README.md));
the agent wire bounds `step_budget_ms` to 60,000. The node had sent a capture hook's bound (600 s), which the agent's
schema check refuses. **Reading taken**: the node sends `reclaim.step_budget_ms`, clamped to the wire's 1 to 60,000, and
bounds the exchange by the steps' budgets. `reclaim.steps` is not yet read: the node sends `sync`, and `drop_caches`
where the pause asks.

## Found while reviewing the local copy-on-write path

### The depth of a chain headed by a sealed writer

[node/disks/format.md](../node/disks/format.md#validation) refuses "a chain deeper than `MAX_LAYERS - 1` sealed files above the base",
while its chain index holds `count` up to 32 ("a full chain is 32 sealed files once its writer is sealed") and
[node/disks/chains.md](../node/disks/chains.md#depth-limit) lets a writer stand on 31 sealed deltas. Read literally for every chain, a pause
of a guest at the depth limit seals its writer into a chain of 32 and then refuses to hold, fold or index it. **Reading taken**: the
validation bounds a *writer's* chain (at most 31 sealed files below a writer); a chain headed by a sealed file holds at most 32. Nothing
stands a writer on a chain of 32: a cut is refused before it, and a hold of 32 folds to `hold_most`.

### The rounds of a multi-queue drive update

[node/disks/operations.md](../node/disks/operations.md#multi-queue-drives) has each engine join an update and "leave the update before its next
request", and says nothing of an engine that serves no request before the next update, nor of a round a VMM abandons when one queue
refuses. A Firecracker drive hands each update to every worker and never asks the idle ones to leave, so its second update of an idle
drive was refused, and a round abandoned part-way left the gate refusing every later round. **Reading taken**: the gate counts joins of
one *round*; the round that applies closes itself (its joined count returns to zero), an engine that left a round before it applied takes
its join back, and an engine that joins while still holding a join of an earlier round leaves that one first. Nothing applies half joined
(the joined count must reach the attached count within one round), and no flag outlives a round. A switch whose child is the writer the
drive serves (what a queue computes from the writer it served before the last update) is that writer's seal.

### Allocation a failed change leaves

[node/disks/operations.md](../node/disks/operations.md#zero-and-discard) marks the engine after a failed zero so every later zero punches,
because allocation under a block that reads as zero would come back as data in a rebuilt map. A data write that fails after part of it
reached the payload (`ENOSPC` on its second segment, an error after a partial block's first edge) leaves the same: allocation under a block
whose owner it did not change, which a later zero did not punch, so the zeroed range read the failed write's bytes after the next reopen
or the node's seal. An unseal kept the sealed map but not the payload under it, so a sealed `zero` over allocation became `data` once the
writer was rebuilt. **Reading taken**: a failed data write marks the engine as a failed zero does (a switch clears the mark: the child is
new); an unseal (by the engine or the node) first punches the allocation of every block its map does not call `data`, so the writer's
rebuild reads as the sealed file did. The punch is idempotent and changes nothing a reader of the sealed file sees, so an unseal that dies
part-way leaves either file whole.

### A fold's blocks of zeros

[node/disks/chains.md](../node/disks/chains.md#fold) has a fold copy each block once from its newest owner. **Reading taken**, for density:
a `data` block whose bytes are all zero (a guest that wrote zeros rather than discarding) stays a hole in the fold under a `data` map byte,
which a sealed file reads as zero; and a map page every folded delta inherits whole is passed over without reading its blocks.

## Found while building the pause of the disks alone and the memory folds

### What a checkpoint of the disks alone holds, and its boot fingerprint

[lifecycle/pause-resume.md](../lifecycle/pause-resume.md#local-resume) has the node check "the checkpoint's boot fingerprint against its
own boot of the template" and calls a checkpoint sealed on disk when "the manifest exists and decodes", but a pause of the disks alone has
no VMM to write a manifest, and no page defines the fingerprint. **Reading taken**: the node writes the manifest itself,
`disk-checkpoint.json` (mode 0400) in the checkpoint directory: the VM's description at the pause (from the driver, else the VM's owner
manifest), the template reference, and the fingerprint, a SHA-256 of the template's kernel, command line, guest runtime, agent wire and
network profile. It is written once the guest is paused and its writers are sealed, and before the VM is ended, so a manifest
that decodes always stands beside whole disks: recovery retains and records it, then ends an adopted VM, as it does for a memory checkpoint. A resume whose fingerprint differs from the node's boot of
the template now is refused `artifact_unavailable` and the row stays paused. The disks' bases are linked as `drive-<i>.img` and the
sealed writers held as a memory pause's are; nothing of memory is written.

### A guest whose agent does not freeze before a pause of its disks

Step 10 of a local pause has a filesystem-only pause freeze the guest's filesystems, and its failure column rolls the pause back. No
guest agent of this round answers `quiesce_guest` yet (the Linux agent answers `unsupported`), so read strictly every such pause would be
refused, an expiry's included, which retries without end. **Reading taken**, for availability: the node asks for the freeze; where the
agent does not freeze, it thaws (in case part froze), asks the guest to sync (the reclaim's `sync` step, as a memory pause's shed does),
logs it, and takes the disks as a power cut after the sync leaves them. A freeze that succeeds is thawed only where the VM runs on (a
failed end); a VM that ends frozen needs no thaw. **Since**: the Linux agent answers `quiesce_guest` and `thaw_guest` (each writable
block filesystem once per device, outermost first; a failed freeze thaws what it took and answers an error; a failed thaw stays
tracked; a restore's seed thaws what a capture froze, so it answers `thaws_at_reseed: true`), checked on an aarch64 Firecracker guest:
a write to the frozen root's disk waits until the thaw. The sync fallback stays for an agent that does not freeze.

### What a cold boot restarts

The local resume of a checkpoint of the disks alone "starts the application from the row's boot record", and the agent's environment page
has "a disk-only boot applies the boot record again", but the row's `boot` section is written by nothing and the row keeps the
environment's names, never its values. **Reading taken**: the boot record holds the environment's values (they stay on the node, as the
guest's map does) and the template's application start. A create writes it: the map it delivered where it knows the guest's whole map
(a boot's, or what a restore replaced its map with; none for a restore that delivered none or a take), and the start a boot launches. A
pause of the disks alone reads the guest's map again before it commits `pausing` (a guest that does not answer keeps the record), and
the checkpoint's `disk-checkpoint.json` carries the record, so a cold boot elsewhere applies it. A cold boot, once the agent answers,
delivers the map as its run's first revision under the new epoch (committed with `running`), then launches the application and waits
for its readiness; a failure ends the VM and the row stays paused. A cold boot asked to restart an application is `invalid` where the
record holds none, and is the boot's own launch otherwise. A boot elsewhere (an archived resume, a create from the checkpoint) follows
the same order: the network, the mounts and the toolkits first, then the record's map with the variables its start names over it, as
one revision, then the hooks and the application.

### The limits of a cold boot that names vCPUs

[lifecycle/resize.md](../lifecycle/resize.md#a-resume-that-names-a-size) has a cold boot's vCPU change "need limits (400), which replace the
row's"; the row keeps no limits and the node's resume carries none. **Reading taken**: the cold boot keeps the limits of the VM the
checkpoint recorded; the API server's re-derived limits reach the VM by the ordinary resize after, which finds the size already reached.
An archive of a pause of the disks alone publishes the checkpoint as it lies (its node manifest, `disk-checkpoint.json`, is the
closure's manifest; the disks go as a memory pause's do) and commits `resume_mode: cold_boot`; its archived resume, on any node, boots it
where the node resolves the template with the same boot fingerprint (else `artifact_unavailable`, not applied), applying the boot record
the manifest carries.

### The run plan's given-back pages and a chain over a part

The run plan of [node/memory/capture.md](../node/memory/capture.md#the-run-plan) hands spans of given-back pages over base data back to
the base first, and copies a merge's pages from a part's device. The VMMs report no given-back ranges to the node yet, and the node's
engine reads no part device. **Meanwhile**: the plan classifies each page as the writer's, a lower layer's (data or zero) or the base's
(data or hole), merges the cheapest pair first (lower pages, zeros and the gap's base pages and holes are its cost; two zero spans over a
gap with no base data merge for nothing), and fills the writer's spans through the engine (a read through the chain, a write; a discard
for each covered zero) before the writer is sealed; a chain that stands on a remote or filled part is sealed as the VMM wrote it. The
table counts a layer's zero pages between its data in the layer's run, and zero runs apart only by holes of the base as one, as the
derivation's rules say. The base's data is sought once per base file (keyed by its device, inode, length and change time, at most
256 kept) and reused by every later seal over it. **Still open**: the Firecracker driver records the given-back ranges in its
checkpoint manifest (`discarded`), but step 3's hand-back of given-back spans over base data to the base would have the table map the base
under a lower layer that owns those pages, which no ownership map expresses and the table, a function of the maps, cannot derive: the
hand-back needs either a writer mark that reads through to the base or a table that is not the maps' function. Until that is decided
the plan does not take given-back ranges. *(Since, reading taken: the plan classifies each page by its owner below the writer, so a
page given back "over base data" is one no lower layer owns and the base holds data at; one a lower layer owns with data is given
back over a layer, and one that already reads as zero below stays as it is. The hand-back of step 3 is then the writer not marking
those pages: the table, still a function of the maps, maps the base there, and no lower layer is mapped under. The plan takes the
Firecracker driver's given-back ranges (the capture's `given_back`, the manifest's `discarded`), marks each over data owned zero,
and, above the cap, leaves the smallest spans made only of pages given back over base data unmarked first, at most count − cap of
them, before any merge.)* A chain over a remote part stays unplanned on this build: its merge's pages are read from the
part's device, which only the remote process serves (Linux). *(Since: the engine reads a part's blocks from its device, so the
plan runs over a part wherever each part's device is linked beside the chain, and its merge copies the part's pages from the
device; a chain over a part with no device beside it is sealed as the VMM wrote it. See
[A remote part mapped from its device](#a-remote-part-mapped-from-its-device).)*

### Where a running guest's memory fold waits

[node/memory/layers.md](../node/memory/layers.md#memory-chain-folds) has "one worker of the driver" fold a restored chain of `FOLD_AT` local
layers into `memory.fold.<name>` while the guest runs. **Reading taken**: the local assembly (which lays the chain out) runs that worker,
one thread started at the first fold, queued in restore order; the fold is written in `merging/` and renamed to `memory.fold.<head>` in
the VM's directory, changing no name the VMM was lent. The next capture renames it onto the head's name and removes the other folded
names before it plans and seals the writer, so the hold links the fold in place of the layers. A capture that comes before the fold ends
seals over the layers; the late fold is left in the directory, which goes with the VM.

## Found while building diagnostics, the application at boot and toolkit builds

### Where the diagnostics store's statements live

[node/store.md](../node/store.md#the-diagnostics-store) keeps `diagnostics.sqlite` apart from the node stores, while
[architecture/crates.md](../architecture/crates.md) confines SQL to the stores' backend modules. **Reading taken**: the diagnostics
store is a module of `agentrun-node-store` (its statements in the backend module, its one writer thread beside them), opened by the
engine at its start; the engine's drain, its offers and the range read are the engine's. A store that does not open leaves the node
recording nothing: a drain and a read then answer `unsupported_combination`, and every other path runs on.

### What a drain asks of a guest the node cannot tell runs a sentry

[guest/linux-agent.md](../guest/linux-agent.md#diagnostics) asks the sentry's report with each drain of a sentry guest. **Reading
taken**: the row's `diagnostics` section records whether the boot's template runs the sentry, and only then does a drain ask for
`sentry`; a restore records no sentry (its checkpoint names none), so a restored sentry guest's reports are not drained. A batch the
writer's full queue drops leaves its offer unconfirmed; the offers of runs no longer drained are forgotten at the next listing.

### Who checks an application's readiness at a boot

[lifecycle/create.md](../lifecycle/create.md#node-side-create-by-boot) has step 18 start the template's application and wait for its readiness
check, and the agent's wire has a launch answer `running` "whose readiness the node owns", without saying how the node checks. **Reading
taken**: the node runs the start's probe itself, every `period_ms` within the readiness timeout and the attempt's deadline: a `tcp` probe
is a forward to the guest's port, an `http` probe a `GET` over such a forward that answers 2xx, an `exec` probe an execution through the
agent that exits 0. An unanswered probe is tried again; a probe that does not pass in time fails the start as a guest fault. The start's
`env` is delivered as the sandbox's environment beneath the create's own (the agent launches the application with it); a node-configured
template whose start names an `argv` must name its readiness (registration refuses one without), and warm stock starts the application
under no environment, which a take's restart replaces.

### The Linux agent's application beside the core's processes

[guest/linux-agent.md](../guest/linux-agent.md#the-application-and-its-replacement) keeps the application under the reserved name
`template-start` of the agent's executions. **Meanwhile**: the Linux agent launches it on its birth threads outside the core's process
table, so an execute naming `template-start` is not refused, the metrics' `supervised` list does not name it, and its output is read
and dropped; its restart policy runs (10 s doubling to 300 s, reset by a run of 600 s) and so does its liveness, under the same holds
as a named execution's. A reseed after a restore keeps the environment's epoch.

### A toolkit build's fetch, formats and stored copy

[node/toolkits-and-exports.md](../node/toolkits-and-exports.md#build) fetches the source "through a resolver that answers no denied
address" without naming the denied set, and stores the image "in the durable origin under its digest". **Reading taken**: a build
refuses a host off its allow list (the endpoint's too), and a host that resolves to any loopback, link-local (the instance metadata
address included), unspecified, multicast or broadcast address, checked before the origin client resolves it again; no redirect is
followed; an S3 source is read path-style at its endpoint and signed with SigV4 where it carries a key. The image is stored as a new
physical copy, `objects/sha256:<hex>.<copy>`, whose key the build answers as `origin`; at most 2 builds run at once (a third answers
`capacity_unavailable`, retryable) and an ended build's result is kept an hour (the `zip` and `directory` sources: below). **Meanwhile**: the child runs with a bounded heap and enters no network namespace nor account the node names.

### Which publications encode their memory

[artifacts/encode.md](../artifacts/encode.md#what-is-encoded-and-when) encodes a standalone memory image as a seed at publication, and a
layered checkpoint's memory as one generation over its lineage, which the control process encodes into the publication store.
**Reading taken**: a publication's order whose memory plan nobody settled asks the backend whether the checkpoint holds every page in its
own memory file; where it does (a Firecracker checkpoint of the `image` form, whose regions the driver derives from its description and
lay back to back to the file's size), the memory is encoded as a seed under `snapshot.memory_object_compression`. **Meanwhile**: the
memory of a `diff` or `layered` checkpoint is still published as a blob of the closure; the control process's encode of a lineage into
the publication store is not built.

## Found while finishing the disks-alone pause, the archive commit and the reverted handoff

### The fallback of an expiry whose hook aborts

[lifecycle/pause-resume.md](../lifecycle/pause-resume.md#a-nodes-own-pause) has `on_expiry_abort: filesystem_only` take a disk-only pause
that runs no hook, and the row records no hook declaration. **Reading taken**: the guest's `run_hook` answer carries the hook's
`on_expiry_abort`, so the node reads it from the abort itself; the fallback is the own pause `expiry-disk-pause` at the same anchor, with
a hook bound of zero (a capture given no time for its hook runs none), carrying the row's archive as the expiry's pause would; a fallback
that fails kills the sandbox with `end_reason: hook_aborted`.

### When an archive call is sent again

[lifecycle/archive.md](../lifecycle/archive.md#archive-stages-on-the-node) sends a commit again after 2 s, doubling. A call whose answer is
dropped runs to the cell client's timeout, so counted from the call's start the wait had passed and the commit went out again at the
next pass. **Reading taken**: the wait counts from the failure.

### A reverted handoff target

[lifecycle/migration.md](../lifecycle/migration.md) reverts a target that fails after the commit, and
[lifecycle/archive.md](../lifecycle/archive.md#settling-a-pending-restore) fences a target that knows no restore. **Reading taken**: the
`advance` fences a target that knows no restore past its lease and acts on the fence's answer (`running` confirms; `fenced` or `failed`
reverts), and after reverting an admitted target asks it to discard the attempt's run (`discard-superseded-run` with the exact instance,
tenancy and execution), best effort: the reverted owner on the anchor is the positive evidence. A node's fence counts a paused row at
the tenancy (a paused handoff's target) as restored. The node's discard follows the six steps of the obsolete-run check; a repeat of a
discard that ended the run answers `discarded` from its internal kill's record.

## Found while building the live network policy update

### Where a transfer goes

[contracts/node-channels.md](../contracts/node-channels.md#the-network-channel) lists `PolicyTransfer` among the network channel's messages
and [node/network/README.md](../node/network/README.md#process-split) gives admissions to the egress workers alone. **Reading taken**: a
transfer goes on the feed of the worker group that serves the admission (its replacement placed in the same group at `PREPARE`) and waits
for that connection's `PolicyTransferAck` of the operation, replacement and phase until the update's deadline; a connection that ends fails
every transfer waiting on it. The network process (owner ingress) is never sent one and still answers one as serving no admission. A node
whose admissions no worker serves (no native network) refuses an update `unsupported_combination` before any side effect.

### A transfer that fails before its commit

[node/network/enforcement.md](../node/network/enforcement.md#live-policy-updates) has "a failed transfer" close both marks. **Reading
taken**, for availability: an update the kernel did not commit (a refused stage, a worker that does not prepare, a commit whose evidence
reads back uncommitted) is abandoned: the worker is sent `CLOSE`, the replacement's mark is cut in both gates, and the
evidence is written again stating the binding that stands, which keeps its revision; the update fails `network_unavailable`, retryable,
and the binding reads `applied` with the failure. Only a failure after the commit (a publication the worker does not acknowledge, or a
commit whose evidence does not read) closes both marks; a later update of a closed binding is a repair, a fresh admission under its digest.

### The fields a live update leaves open

**Reading taken**: the run fence of the evidence is the SHA-256 of `<sandbox ID>:<execution ID>`; an update to the digest that stands moves the revision alone, with no kernel change; at most 32 updates prepare at
once on a node, one past them refused `capacity_unavailable`, retryable; the update's kill points are `NP1` (staged), `NP2` (committed,
before the replacement is recorded) and `NP3` (published, before the outcome). A restart settles an update it finds in flight by the
kernel's evidence: a commit of its operation and replacement mark is applied, a close of its operation stays closed, anything else is
abandoned and journaled not applied. A standalone node's `PUT` names a selection alone: its update keeps the inspection profile and the
DNS servers of the binding that stands, and the cell's API server sends the owner the run's own egress mode, required capabilities,
adapter profile and inspection with the selection pinned as a create's. The canonical request digest of the public `PUT` takes the
operation name `sandboxes.network_policy.update`, which [contracts/identity.md](../contracts/identity.md#canonical-request-digest) lacks.

### The sockets a transfer retags

`PREPARE` "retags proven surviving sockets". **Reading taken**: every flow registers its guest-side socket at its accept, and its
upstream socket once it connects, with what it proved: the node's own server (a live mount's forward, the export server), its
destination, or its destination and the name a TLS hello verified. The worker holds a duplicate descriptor of each (two descriptors a
proxied flow beside the six of its budget). At `PREPARE` each proven flow is judged again under the replacement's policy, the deny set
first, with no lookup; one that passes has each socket given the replacement's mark (`SO_MARK`), so it passes the gates once the commit
opens that mark; any other flow is cut, among them every flow still being recognized, every HTTP flow (judged request by request, its
upstream reconnects under the replacement) and every DNS flow. A `CLOSE` of a transfer the worker never published gives each retagged
socket its previous mark back; after a publication the replacement shares the registry and the export table follows its key (the
previous key names both). Between `PREPARE` and the commit a retagged socket carries a mark not yet open, so its packets wait for TCP's
retransmission.

## Found while building exports, toolkit mounts and live mounts in a guest

### The export server's reader of an image

[architecture/crates.md](../architecture/crates.md#the-crate-table) names `ErofsImage` in `agentrun-layer-codec` and gives the egress
worker layer-codec, while the reader lives in `agentrun-image-builder`, which a process crate does not link. **Reading taken**: the
egress worker carries its own reader of the plain layout a toolkit image has (4,096-byte blocks, flat plain or flat inline data, no
compression, chunks or devices), with positioned reads of the image's descriptor; a node ID is the inode number a handle carries. The
worker keeps an image while a table names it, forgets it when no table does, and trusts the control process's check of its digest.

### Listing positions and the parent of an image's root

[node/toolkits-and-exports.md](../node/toolkits-and-exports.md#export-server) gives an image's entry "the cookie of the position, in the
directory's data, of the entry after it". **Reading taken**: an entry's position is the byte offset of its 12-byte record in the
directory's data (its block's start plus 12 for each record before it); the last entry's cookie is the directory's size, and a `.`
the directory omits is listed at its size with the cookie size + 1. The `..` of an image's root is its tree's root (file ID 1). A
`READ` lets the owner read whatever its mode, root read anything and execute what anyone may; `ACCESS` never grants a write.

### What the node tells a guest of its servers

The agent's NFS requests name the server's address, and no engine path knew the guest's gateway. **Reading taken**: the network plane
answers the node's gateway (the second address of the guest subnet, one for every slot) and each guest target carries it. A live mount
is the server's `/`; its remount generation crosses the wire as the tenancy in the high 32 bits over the execution generation, each held
to its half. A writable toolkit mount's upper is under `/run/agentrun-storage/root/toolkit-uppers/<toolkit>` where the root's disk is
mounted there, else under `/var/lib/agentrun/toolkit-uppers/<toolkit>` on the root itself (a whole disk).

### An export call's commit and its retry

**Reading taken**: an export holds its image first, then commits the row (kill point `X1` after it), then adds the entry to the
worker's table (an `ExportAdd` that waits for its `ExportAdded`, each image handed over first), then has the guest mount the tree and
look the name up. The call writes no journal: the same toolkit and name again answers the exports as they are after bringing the table
and the guest to the row again, so a retry finishes a call a crash or a worker cut. A restart restates each open admission with its
row's table, an export recorded after the admission opened included; a reconnect of a worker's feed restates the plane's, which the
call extended. A take of warm stock holds the images before any stock moves, opens a fresh admission with the table (stock's own
admission carries none) and has the guest mount the toolkits after its live mounts. **Meanwhile**: a restore on another node does not
carry toolkit mounts or exports (its specification's are not admitted). *(Since: a restore of a specification (an archived resume, a move's
target) takes its toolkit mounts, export path and exports at their indexes; a restore of a published snapshot through
`NodeRestoreSnapshot*` still carries none, since those starts name no toolkit field on the wire.)* *(Since, reading taken: no wire
field carries them, since the page has a create from a checkpoint take the checkpoint's toolkits and the API server holds none of
them: the node's checkpoint record keeps the captured run's toolkit mounts, export path and exports, the publication writes them as
the root's `toolkits`, and a restore that fetches the publication keeps them in the fetched closure's record. A create from a
checkpoint whose start names none takes the checkpoint's, holds each image and serves the same indexes; a start that names its own
(a restore of a specification) keeps them.)*

### An overlay over an NFS lower on the test host

The Ubuntu 7.0 kernel of the build VM refuses an overlay's copy-up from an NFS lower (`EOPNOTSUPP`), so on that host a write to a file
of a writable toolkit mount fails while a new file succeeds. The pinned guest kernel copies up from the export server's tree: in a
Firecracker guest a writable toolkit mount took a changed file and a new one, the tree's file unchanged. **Meanwhile**: a toolkit's
upper on a host kernel is not a supported layout; nothing runs a toolkit mount outside a guest.

## Found while building the live mount provider

### The crate of the mount server

[architecture/crates.md](../architecture/crates.md#the-crate-table) names no crate for the verification provider's daemon, whose
writable NFSv3 server and S3 client are a data path that `agentrun-mounts` (no SQL, no VM, no store client) should not own.
**Reading taken**: `agentrun-mount-server` (`crates/runtime/mount-server`) holds the daemon, its control protocol and manifests, the
NFSv3 and MOUNT programs over a session's volume, the S3 side (through `agentrun-origin`) and the node's blocking client;
`agentrun-daemon` composes the provider (`ServerProviders`, one client and so one daemon for every configured provider) and runs the
daemon as `agentrund mount-server`. Its fake S3 store and NFS client are behind the `test-support` feature.

### A live mount's store, credential and namespace

The pages give a provider `endpoint`, `region`, `product` and `cache_max_bytes`, and a mount a `volume` and `subpath`, but not how they
map onto a store or what the credential file holds. **Reading taken**: the volume is the bucket, the subpath a prefix in it
(`<subpath>/`); `product = "aws"` addresses the bucket by virtual host, any other by path; an absent region signs `us-east-1`. The
credential file is `key=value` (or `key: value`) lines naming `access_key_id` and `secret_access_key` (an `aws_` prefix taken too); a
mount with no credential is refused at its start. A listing takes in what other writers changed (a key that appeared or went, a file
with another entity tag, its cached bytes dropped) and never touches what the server owes the store; a directory is a marker object
(`dir/`) or implied by the keys under it, and an implied one that loses its last entry is given a marker so it stays. An object that
says nothing of its mode or owner is a file of 0666, a directory 0777, owned by root. Hard links and devices are refused, and a rename
stores each file under its new key and then deletes the old one, since the store has no rename. When directories are listed, what the
objects say and who copies the bytes of a rename: [found while making a live mount cheap and
faithful](open-questions-mounts.md#found-while-making-a-live-mount-cheap-and-faithful).

### When a live mount's writes reach the store

"A write reaches the server before the guest is answered" and "each uploads what it holds and stops" leave open when a write reaches the
store while the server runs. **Reading taken**: a `WRITE` answers `FILE_SYNC` once the bytes are in the session's cache and its journal
says that the store is owed them (a whole-file cache under the daemon's directory, never synced: a write outlives the daemon at once
and the host only once it is in the store, and a cache of an earlier boot is set aside, never sent); a file is uploaded
once quiet for 2 s or 60 s after its first write, and every owed file, delete and marker at the stop, which answers only once the store
has them all. An upload names the version it replaces: where another writer stored one meanwhile, that stays and this one is stored
beside it. A stop whose upload fails keeps the server unserving with its volume and credential in memory, so the plane's next release
sends it again; a daemon that dies leaves the cache's journal, which the session's next start (the reconciliation's reacquire, or a
resume's acquire, both of which carry the credential) adopts and uploads. Clean files leave the cache least recently used first past
`cache_max_bytes`; an owed file, and the file a call works on, never does: where only those are left, a write waits.

### The guest's unmounts around a capture

[node/mounts.md](../node/mounts.md#pause-and-resume) has the agent unmount each live mount strictly before egress closes under
`detach_on_pause`, and the scratch disks' table names the captures that drop the disks, but no engine path sent either. **Reading
taken**: before a pause's admission closes, the guest unmounts (`unmount_nfs`) each live mount under `detach_on_pause` and, where the
capture may leave this memory or this node (an archived pause, a move, a pause of the disks alone), each scratch disk (`unmount_block`,
in name order); a snapshot (any snapshot may be a fork's source) unmounts both, keeps the live mounts' servers, and has the guest mount
both again after the capture. A busy mount refuses the capture as `not_capturable` (`live_fs_busy`, with the holders the guest named)
with the guest running on, after mounting again what was unmounted; a capture that fails after the unmounts sets the live mounts up
again (their servers stand until a capture ended the run), reopens the admission with their forwards and has the guest
mount them and the parked disks again, under keys of the operation so a later attempt is not answered from an earlier one. What
the guest does not get then is owed to it, and tried again until it has it.
**Meanwhile**: a restore of a capture that dropped the disks lays out their checkpointed drives as before and sends no `mount_block`, so
its guest keeps the parked paths until the disks are mounted again; the devices a capture's unmount named are held in memory alone.
*(Since, reading taken: the seal of a capture that drops the disks (a pause that archives, moves or takes the disks alone, and every
snapshot, since any may be a fork's source) holds no chain of a scratch drive and links the drive's shared base into the checkpoint
as its image, so every restore of it lays a fresh writer over the base: the guest finds an empty disk with the declared root again.
A restore of the run's own checkpoint (a resume, a cold boot of the disks alone) has the guest mount each scratch disk from the
restored VM's drive with its fresh root before the live mounts, computed from the declarations and the restored layout, not from
memory; a disk the capture kept the agent answers as mounted.)* *(Since, reading taken: the eligibility table's "a checkpoint
whose device mounts differ fails the compatibility check" and the scratch disks' "after a capture that drops the disk, the guest finds
an empty disk with the declared root again" together say how a disk follows its sandbox: on the checkpoint's drive, fresh over the
base the seal linked into it, not as a mount the start adds. So a restore's scratch disks are carried by its source, as a template's
mounts are by its version: those its start names (an archived resume or a move's target names its record's), else those its
checkpoint's capture dropped, which the checkpoint record now names (a fork's child, a create from the checkpoint). They must be
exactly the checkpoint's scratch drives, in name order and of their sizes, or the restore is refused as `unsupported` before any side
effect; a request may not add another. The node builds no base, delta or ledger row for a carried disk (the drive carries it), keeps it
among the sandbox's mounts (and in the row's mounts section, which a restarted process reads back) so the run's captures drop it,
and has the guest mount each from the restored drive after readiness, before the live mounts. An archive's commit now releases the
ended sandbox's mounts, as an ended run does. A recovery that seals a capture again reads whether it drops the disks from its journal
(a pause's archive, move or disks-alone request; every snapshot drops them). **Still open**: a publication's root carries no scratch
disk, so a fork's child or a create from a published snapshot on another node, which names none, restores the drive and leaves the
path parked on its read-only `tmpfs`; should the root carry the dropped declarations as it carries the toolkits?)*

### Live filesystems in a boot and at a capture

**Reading taken**: a boot joins each live filesystem's virtio-fs device to its specification after the template's, and the readiness
barrier has the agent mount each by its tag (`mount_filesystems`, `coldplug`, waiting up to 10 s for the device) before the scratch
disks; any other start still refuses one before any side effect. **Meanwhile**: the checkpoint of a VM with live filesystems (detach each
device, wait until the guest reports it absent, reattach after) is in `agentrun-mounts` but no engine path drives it, so a sandbox with
a live filesystem is not captured (`not_capturable`, `live_fs_checkpoint`). *(Since, reading taken: a capture drives it after the live
mounts' unmounts and before the scratch disks': the guest unmounts each filesystem strictly (`unmount_filesystems`), the driver
detaches its device, whose detach returns once the VMM no longer lists it (which it drops once the guest gave it up), so the guest
reports nothing more; a run that goes on (a snapshot, a refusal, a failed pause) has each device attached again, its socket lent
from the exporter's path, and the guest mount it again (`mount_filesystems`, `restore_reconcile`). A restore of the run's own
checkpoint attaches each device to the restored VM, which holds none, and has the guest mount it. `live_fs_checkpoint` now refuses
only a DAX window or a backend without hotplug and vhost-user (Firecracker). A detach whose rollback fails is `indeterminate`: the
capture fails with that disposition and quarantines the sandbox with its VM held, as a capture in doubt does; the rollback lends each
socket from the exporter's path as an attach does (it lent none before, so a rollback of a detached device always failed). **Still
open**: whether the exporter's daemon outlives a paused VM's disconnect is the exporter's.)*

## Found while building the startup checkpoint build on the node

### What a startup build's disposition carries

`templates:prepare-startup` answers `202` and the worker reads the build's outcome from `operations/{id}/disposition`, which has no
field of its own for a startup build. **Reading taken**: the node answers the sealed checkpoint as `fork_source_sealed` (the capture
is a fork source with no children): the build sandbox, its execution, `continuation: continued`, and the staged artifact's descriptor;
the worker's reading of a seal takes `fork_source_sealed` or `pause_sealed` alike. The capture and the build sandbox's end journal
operations derived from the build's, so a node that restarts has no disposition for the build, as the page says. The node keeps at
most 4 builds at once (a fifth is refused `capacity_unavailable`, retryable), and answers an ended build from memory for an hour.

### The parts of a startup build the node does not run yet

- **Images as pmem.** Built where the node decided `lower_dax`: a template's VM (node-configured or registered) attaches its
  decoded images as read-only pmem devices the guest mounts with DAX, else as read-only drives, and a startup build boots them the
  same way. The hydration fill before a build over a VMM that maps no served device, and `build_fill_stall_secs`, are not written:
  no build is in that case, as below. **Reading taken** on `hydrate: false`: the node
  decides how a build maps its images from three facts: it lays an overlay root's images out as pmem and its VMM attaches pmem; it
  holds every image decoded; its VMM maps a served device as pmem. A build that would fill its images first (pmem, not every image
  decoded, no served device as pmem) refuses `hydrate: false` as `unsupported` before it starts. This node's pull decodes every
  image before the VM boots, so no build is in that case today: `hydrate: false` is accepted and fills nothing.
- **The backend's shed.** Built: the driver has a shed call. Firecracker runs one free page hinting run (start with
  `acknowledge_on_stop`, the status read every 5 ms until it reads done, a stop past the bound); a guest whose balloon hints
  nothing, or a restored guest, refuses it (`not_applied`). Cloud Hypervisor waits until the leaf's anonymous memory (`memory.stat`
  `anon`) stays within 2 MiB of a window's first reading for 5 s, read every 50 ms; a VM without free page reporting refuses it.
  The simulated backend accepts and records it. **Reading taken**: the shed runs only where `template.startup_reclaim.steps` names
  steps, after the stop answered, within `hinting_bound_ms` for both backends. The page does not say what a shed that fails does
  to the build. A shed that ends short (`not_applied`: refused, stopped at its bound, or a wait that did not hold) is logged and
  the build captures anyway, as a failed trim is: the checkpoint is larger, not wrong. A shed whose end the driver did not see
  (`indeterminate`, such as a stop the VMM did not answer) fails the build, as the guest could still hold the pages it hinted.
  Firecracker's stop acknowledges the run, so the guest takes its hinted pages back before the capture. **Measured since** on
  Firecracker (nested aarch64 KVM, a 512 MiB guest that wrote 64 MiB to its disk): with `drop_caches` and `compact_memory` and
  the shed, the base held 51 MiB of data against 109 MiB with no steps. Both files still allocated about 120 MB: a booted guest's
  capture takes its pages from KVM's dirty log, which still names each page the shed gave back, and the VMM wrote them as zeros.
  **Reading taken**: a capture into an image asks the VMM to leave each page that reads as zero a hole (the base is a new file,
  so its holes read as zero); a diff's or a layer's hole means the page beneath, so those write every page they name. Measured
  then: the shed build's base allocated 53 MiB, its data.
- **The recorder.** Built. **Reading taken** on the condition of the record step: the build's memory is an Image the VMM writes,
  so where the node's remote process serves memory devices and the checkpoint's memory is one image, the node encodes the image
  into a seed chain in its own publication store right after the capture, whose objects the remote process reads whole: that is
  the chain the record step names. The recorder (role `build`, its ID derived from the build's operation) restores the
  checkpoint over the device of that chain with no playback, under the build's network binding. Its admission is the node's
  (a slot, a place of the starts lane, the node's memory) and no cell ledger charge, since the build's own sandbox has ended and
  the cell charged the build. The device's founder records the page runs of every read, in first-read order, each page once,
  at most 16,384 runs. The restored guest answers its agent before its services touched their memory, so the node first runs the
  template's readiness check again, within its own timeout, and then the commands of its `prime`; a check that does not pass and a
  command that fails end the record. The node reads the record
  every 250 ms from then on until it settles (growth of at most 1/64 over 2 s, or 30 s). The runs become the prefetch list of a chain document of their own over the seed's objects, which the
  node keeps by the artifact; the publication takes that chain as the checkpoint's sealed chain where the store still holds it
  whole, else encodes the image again with no order. A recording that fails is logged and costs only the order. Only a build the
  cell asked records: a node-configured template's startup checkpoint is never published. Measured on Firecracker (nested
  aarch64 KVM, a 512 MiB envd guest): the record settled at 249 to 256 runs of about 5,700 pages (22 MiB) in 9 to 18 s.
- **The disk's record of first reads.** Built. A served root's device records the blocks its guest reads, in first-read order,
  each block once, in the disk's logical blocks (never below 4 KiB), at most 4,096 ranges; a flush of the root kind publishes it
  beside the memory device's record. **Reading taken** on a startup checkpoint: its writable disk carries no recorded order. The
  recorder restores the checkpoint over the checkpoint's own disks, as any restore does, and nothing records them; the
  publication encodes a drive the build kept locally with no prefetch list, so a hot fill of its disk chain has nothing to warm.
  The overlay's writable disk holds the upper and work directories and next to nothing else: the restored guest finds what it
  read of it in the captured page cache, and reads its files from the root's images (mapped directly, or attached as drives of
  their own). Measured on bare-metal x86_64 KVM, Firecracker and Cloud Hypervisor alike: a recorder's restore over the drive
  served whole, with no hold above the device, read none of its blocks, while its memory record held 21 to 22 runs of about
  19,000 pages; on nested aarch64 KVM it read 42 ranges, metadata of an upper whose two layers held 16,896 bytes. Serving the
  drive cost every recorded build an encode of the drive and one more device for a record empty by construction. A reclaim step
  that drops the guest's caches before the capture would make the drive record something, but every restore would then read it
  back. A build that boots over a served root (the node holds no realization of the template's disk, or
  `remote_block.serve_overlay_startup_builds` is on; no boot is served yet,
  [above](#a-boot-over-a-served-root)) keeps its served drive with its hold above it, and its capture carries the
  boot's record as any cut does (below). Nothing records the images' first reads
  ([open-questions.md](open-questions.md#first-reads-of-overlay-images)). **Reading taken** on a cut: the seal of a capture of a
  run over exactly one served drive flushes the root's record and keeps it in the checkpoint's hold beside the deltas
  (`drive-<i>.reads.json`); the publication's plan over the served chain names it, and the encode writes it as the manifest's
  prefetch, widened to whole logical blocks, clipped to the disk, at most 4,096 ranges, in place of the parent's hint. A run
  over no served drive or more than one, a flush that fails, or a record of no block keeps the parent's hint.
- **The settling loop.** Built. A background pass, after each pass of the loop that builds flat memory images (every 5 s),
  lays out the served disks of fetched closures once every layer of the disk is whole in a store of the node (the
  publication stores and the hydration store's directories). It puts the layers above the base image into one sealed delta
  in the closure's hold and links `drive-<i>.img` last. It then keeps the disks' served entries in the closure's settled
  record (`served.settled`), and rewrites `served.json` without them, removing the file where it serves nothing more. The
  next restore opens the laid-out disk with no device. Each lay-out is charged to the maintenance ledger as background work,
  its decoded layers above the base as output. A refused charge is tried at the next pass; a failed lay-out waits 30 s. A
  pushed startup checkpoint whose closure the node does not hold yet has it fetched first, once its layers are whole:
  served roots alone allowed, as its restore would, with a 60 s budget. Pushed checkpoints go first, those whose
  distribution asks a flat disk before the others, then the closures restores noted, in the order they were noted. A
  restore of a held closure notes it again where nothing knows it, so a restarted node relearns its closures as restores
  take them. **Reading taken** on what is noted: the design notes a served restore of a closure whose origin the node
  reads with its own credentials; every restore that fetches a closure with served disks is noted here, a grant's closure
  included. A settle reads only what the node already holds whole and asks the origin nothing, so no grant is presented
  again, and a laid-out disk serves the node's next restores locally. Only a fetched closure is laid out: one the node
  built keeps its disks as its capture laid them out, a served one with its hold above the device. **Reading taken** on
  the lock: the design names the disk output's own lock; the settle takes the closure's lock instead. A restore's fetch of
  the same closure takes that lock too, so a fetch and a lay-out of one closure never overlap. A restore that waits for
  the lock past its budget is refused as retryable; a settle that finds it taken tries again at the next pass. A start that
  read `served.json` before a settle rewrote it opens the device bare: a held chain is laid out over a device only where it
  stands on a device descriptor, which a settle's chain, over the image, never does. A held checkpoint whose disk is laid
  out is ready once its memory form is, reports `flat_disk`, and makes no disk hydration job. The API asks `flat_disk` by
  default at `disk` and `full`. **Reading taken** on eviction: the design places laid-out disks a distribution asked
  after everything else. The disk guard's last step, after every object of the hydration store, takes laid-out disks
  back toward `capacity.disk.evict_to` where the filesystem of the holds is above `capacity.disk.evict_above`. It finds
  them by their settled records, which a restart keeps. It takes first the closures no pushed checkpoint names, then the
  pushed checkpoints', those whose distribution asks a flat disk last, each rank the earliest laid out first. A closure
  taken back names its disks in `served.json` again first; then its hold lets the delta go; then its `drive-<i>.img`
  becomes a hole of the disk's size, as a fetch leaves it; and the settled record goes last. A start that read the record
  before the eviction finds no chain where it finds the hole, and fails rather than read zeros. A run keeps its own links to
  the image and the delta. A held checkpoint taken back is no longer ready. The ledger admits a lay-out only while the
  filesystem stays at or under `evict_above` with it. The guard takes back only above that mark, and only toward
  `evict_to`. So an eviction and the settle that lays the disk out again once there is room never undo each other in
  turn.
- **Playback.** Built for memory devices: a device a restore founds plays back the plan its spec names over the chain (the
  recorded order, the newest generation's data, or the first where it holds runs, cut at the spec's budget); a recorder's device
  and one a replacement takes back play nothing back. **Reading taken**: the prefault reads the plan through the block device
  once the device is up, buffered 1 MiB reads at most `remote.prefault_threads` (8) of one device at once and under the
  device's half of its tags, and 32 of the node, each waited on in arrival order, so the guest's faults find the pages in the
  device's page cache. The restore does not wait for it: a restore settles when its guest is ready, not when its prefault ends,
  and a prefault that fails ends with a warning, the guest faulting in what it did not read.
- **The role `build`.** Built: a row carries `role` (`build`, or none for a tenant's sandbox), set on the build sandbox of a
  registered template's build and of a node-configured one. **Reading taken**: the inventory ends each row of role `build` instead
  of recovering it, whatever its state, before the node serves. Its VMM is adopted and ended with the run, which releases its
  admission, network and mounts. Each operation in flight on it fails `not_applied`, since a seal the restart interrupted is not
  recorded. The row is then dropped, as a build drops the row of the sandbox it ended. The end records no reason, as a build's own
  end of its sandbox records none; the wire's end reasons name none for it. A VMM the node cannot end, more than one VMM, or a
  VMM the row names that no trustworthy claim owns quarantines the row, as for any row. An ended `build` row left by a build whose
  row delete failed is dropped. The recorder carries the role too.
- **The request's class and memory compression.** The node does not check that it is of the class the request names (the API server
  picked it by class); the publication encodes the memory with the node's `snapshot.memory_object_compression`.

### The cell's side of startup checkpoints

- **Which node builds.** The request's `class` is a sandbox class (the build's workload class), not a node class: the build's node
  class is the class of the node the API server picks, and the artifact the build seals states it (the request to the node names
  no class). **Reading taken**: the API server takes each node's class (restore format and current CPU template) from its node
  table, and its liveness, free memory, origins and holdings from the placement worker's view of the node facts. It joins them by
  node and incarnation. Among the nodes of a class the version may take that the view shows placeable, reading the version's
  origin, with the build's memory free, it takes the one nearest the template's bytes, then with the most free memory. Nearest is
  the holding of the registered template under its artifact ID, ranked as placement ranks a create's template: realized, then
  complete, then registered, then not held. A replica whose placement step reads no facts (no transport identity) keeps the
  earlier rule: the node that sells the most memory among those that sell the build's memory. The facts carry no runtime, so a
  node is not checked for the version's runtime; it refuses a build it cannot boot. A version that holds 8 classes builds only on a
  node of one of them, else `invalid_request`; no node with a class, or none the facts show usable, is `capacity_unavailable`.
- **The build's start.** The build boots the version under its owner with the cell's default network, lifecycle and the create
  ceiling as its budget; the firmware's one shape a runtime may name is not checked. The operation records no sandbox (the build
  sandbox is not a tenant's sandbox) and completes at `artifact_ready`.
- **A startup restore's version.** The latest version is read first, from the catalog; only when it has no ready checkpoint does
  the API server list the versions the caller may read (at most 64 pages of 100) for the highest one that has. A missing checkpoint
  under the create's guest network shape is `snapshot_not_ready`; no node of the table of any ready class is
  `snapshot_not_restorable`. The class count is of the table's nodes, not of live placeable ones of the policy's virtualization
  kind, and placement then takes a node of the class (CPU template and restore format family).

### The cell's side of toolkits and exports

- **The build's node.** **Reading taken**: a node that can build and store an image states `build.toolkit`, and the build's
  operation ID chooses among those; the node that sells the most memory got every build before. The plan names the node, so a
  replay finds the one the first request picked, and the admin worker another once that one left the cell.
- **The key and the replay.** The request's identity holds no source key (`access_key_id`, `secret_access_key`,
  `session_token`) and no query or fragment of the URL or the endpoint. A caller's retry under the same key sends the build again,
  and the node answers the build its operation started. **Reading taken** (the security review of the stored credential): so that
  the admin worker drives a build whose send failed, or never left its API server, as it drives every other long operation, the
  operation keeps the source key sealed for its life. Its plan keeps the build (`toolkit_build`): the request as sent, with no key
  and no query or fragment, and, where the API servers hold toolkit seal keys (`[toolkits] seal_key_file`; the admin worker's
  `--toolkit-seal-key-file`), the whole source sealed: AES-256-GCM under the first key, a random 96-bit nonce, the associated
  data binding it to the operation, the toolkit and the tenant (a sealed source copied into another record does not open), the
  key named by the first 8 bytes of its SHA-256 so a rotation opens what the older key sealed. The store drops the sealed source
  in the transaction that ends the operation, whatever ends it. A pass of the worker that finds the plan's node (still admitted)
  keeping no result of the build opens the source and sends the build as recorded, until the build's deadline, past which the
  build fails; a send that gets no answer or a retryable refusal is asked again next pass, a final one fails the build. Where the
  plan keeps the sealed source, the API server answers `202` to a send of its own that gets no answer or a retryable refusal (the
  worker repeats it) and answers a final refusal. Without seal keys nothing is sealed and the build behaves as before: only the
  caller's retry sends it, and a node that keeps no result 30 s past the start fails it. The build's deadline is the plan's
  acceptance (`accepted_at`, by the API server's clock) plus 300 s, written into the recorded build, so a replay and a resend name
  the same one; an operation recorded without its build keeps its creation plus 300 s. Exposure: only a seal key's holders read
  the key at rest, the API servers (which read it in the clear from the request anyway) and the admin worker; the store, its other
  roles, its backups and its feeds hold ciphertext, and the public view of an operation shows no plan. A seal key stolen with a
  dump of the store reads the keys of the builds running at the dump, each for at most 300 s; ended operations keep none (a
  database's older row versions, until it is vacuumed, keep ciphertext). A seal key is one identity: no token any process presents may equal it. Rotation: add
  the new key behind the old one on the worker, put it first on the API servers (a reload), and drop the old one once 300 s have
  passed. Rejected: deriving the seal key from the build node's control token, which needs no new secret but lets one secret
  serve two purposes and strands every sealed source at that token's rotation; sealing to the node, which the node does not
  open.
- **Defaults.** `extract` is `true` where the request does not name it (an archive is unpacked; a `file` ignores it); `owner` is
  `0:0`; the host check compares the URL's (and the endpoint's) host, without user or port, to the allow list, case aside. A host
  not on the list is `invalid_request`.
- **A create's checks.** The path check covers the toolkit mounts, the export path and the live mounts; the version's mount
  slots are checked by the node only. A create from a snapshot that names toolkit mounts or an export path is
  `unsupported_combination`; a startup restore takes them (the checkpoint carries none). A take of warm stock carries them.
- **Exports.** The API server resolves the toolkit (ready, the caller's) and relays the export to the owner; the key is checked
  as a digest only: the node answers the same toolkit and name with the exports as they are, so a replay needs no journal.

## Found while building the persistent root-disk checkpoint and the maintenance loop

### The chain a captured root stands on

[node/disks/chains.md](../node/disks/chains.md#the-persistent-root-disk-checkpoint) links a device base's descriptor into
the capture's hold, encodes the held chain over it, and makes the head's objects the lowers outside the capture's referenced
(template) set. A descriptor names only the assembly digest of the chain the device serves, and the design keeps no map from
that digest to a chain document. **Reading taken**:

- **The map.** The node keeps `chain-documents/` in its data directory: one file per assembly digest holding the chain
  document's canonical bytes. An entry is written once (staged, renamed, not synced) and checked on read (it decodes and is of
  that assembly). It is written where the node is told a chain whose layers the durable origin holds: a pull that decodes a
  chain into the decoded store, and a restore that stands a disk on a device the remote process serves. A template registered
  from a local directory is not recorded, since the origin does not hold its layers. A lost entry costs a capture its
  reference, never its correctness. A pull also records, by origin, the copy of each layer (`<assembly>.copies`), without which no
  other node could read a layer that a publication only names. A served restore's descriptor names the assembly digest of the chain, as the design says;
  the code named the document's digest before.
- **The capture.** The root's base is resolved before the guest is touched. A file base is told where its canonical path is a
  decoded-store realization (`decoded/sha256-<hex>.img`) whose assembly the map holds at the chain's size. A device base is
  told where the map holds its descriptor's assembly; otherwise, or where the device's size is not the chain's, the capture is
  refused (`unsupported`) before the guest is touched. The hold of a told base keeps the chain document (`<base>.chain`) and,
  for a device, its device record, which is no lease; it keeps no link of the base. The export never reads a told base, so the
  remote process can reclaim the device, and a template's base takes no hard link per capture. Any other file base is linked or
  copied into the hold as before and encoded as the chain's first layer.
- **The export.** A told base is encoded over its chain document. The head's document lists the chain's lowers by name, then
  the sandbox's own layers. The head owns, and the node uploads, only the sandbox's layers and the document. The held document
  is checked against the assembly the cut's row recorded.
- **The row.** The held base of a `rootfs_cuts` row gains a `chain` variant (the held document's name and the assembly); rows
  of the `file` variant decode as before.
- **A template publication over a served root** is no longer refused. Its pin keeps a device base as the design's pin does: a
  link of the descriptor, which is the lease, and a symlink to the device node under the descriptor's alias, which the encode
  reads. Where the decoded store holds the realization of the descriptor's assembly at the device's size, the pin retains that
  file as a file base instead, and the encode reads local disk rather than the remote process. The frozen cut over a served
  root on Firecracker and Cloud Hypervisor is not yet run on real hardware (issue 0017).

### Smaller readings of the root-disk checkpoint

- The chain's room is not checked before the freeze when the node cannot walk the root's current writer. The driver's cut
  then refuses before it changes the disk, and the guest is resumed and thawed. A frozen guest is the cost, not a broken
  chain.
- The guest is not trimmed before the lock: the frozen cut owns no trim step yet.
- A capture whose sandbox left the captured execution before its export can never install its head. It is released and
  recorded `abandoned` with that reason, rather than retried forever as a capacity miss.
- `rootfs_heads` revision 1 replaces a head of a lower execution by comparing execution IDs (UUIDv7, so time-ordered).
- The backing's read record does not become the manifest's prefetch yet: the parent's hint stays (an image base has none).
- Exports and compactions are background jobs of the maintenance ledger, and run one at a time on the maintenance thread. An
  export holds its deltas' allocated bytes as staging and again as output, since the encoder stages a layer before it commits
  it. A compaction holds twice its window's decoded size as staging, once as output, and the window's objects as pins. Each
  gives its staging back once its encode ends and its output once its head is installed. A job the ledger has no room for waits
  for the next pass: an export counts as `waiting`, a compaction as `deferred`. Retirement skips a pass while any job holds a
  charge, since a running job may read an object that no row names yet.
- The maintenance ledger keys what jobs hold by the filesystem of each job's directory, so jobs on another filesystem take
  none of a job's room. A pin counts on the filesystem of the job that pinned it first. A filesystem that cannot be measured
  admits every job. Since `used` is `size - available`, the rule that the available bytes cover `held` binds only when
  `evict_above` is 1.0. A background job is refused at once and its owner's next pass tries again, so no release wakes it.
- The ledger's one foreground job is a root-disk cut whose base lies on another filesystem than its hold, so the hold copies the
  base: its allocated bytes are the output. A base that is linked writes nothing and takes no charge, so a full disk never
  refuses a cut that adds no byte. The cut waits up to 30 s for room. That wait comes after the freeze, and a refused cut is
  abandoned and answered `capacity_unavailable`, which is retryable. The publication's own cut of a sandbox's disk takes no
  charge yet.
- Retirement removes only assigned-name objects that no head names and no unfinished cut still owns. A content-named object
  may be another publication's, so its candidate row is dropped and the object stays.
- A delta the guest wrote nothing to (a cut with no writes since the last one) encodes to a layer with no mapping, which the
  chain format refuses. A publication now leaves such a delta out of the chain.
- A publication past its depth ceiling folds its tail in the disk encoder. The publication store must hold every folded
  layer whole. A tail that reaches an inherited layer the node does not hold is still refused as too large. A running
  handoff's round does not yet prepare the fold with a slot reserved for the stop.

## Found while lifting the small refusals of takes, restores and environment updates

### A take's recording and protection

[contracts/node-control.md](../contracts/node-control.md) gives a take `diagnostics`, `memory_guard` and
`replica_period_secs`. **Reading taken**: a take with a memory guard tells the guest after the owed
`after_restore` hook and before an application restart; its replica period and its recording bind on the `running` commit, so the
replica rounds and the diagnostics drain pick the run up as they do a create's. A row keeps no class, so a taken run's recording names
`latency_sensitive`.

### An archived restore that restarts the application

[lifecycle/archive.md](../lifecycle/archive.md) admits `restart_application: true` with a guest profile that allows a template start.
**Reading taken**: the node asks no profile ahead; the agent of a profile with no template start refuses the replacement, which fails
the restore `start_failed` as a replacement that is not ready does. The application is replaced under the environment the restored memory
holds, and the answer's `application_start` is `started`. A restore with `activation: pause` and `restart_application` is `invalid`: it
runs no application to replace. The restore's recording is the request's `diagnostics`, else the restore spec's. The API server sends
the stored resume's flag with each attempt and waits for the restart's bound.

## Found while running the remaining acceptance vectors on the simulated backend

### A write probe that meets a held lock

The sweep's write probe of a degraded store met the database lock that another writer held, and counted the timeout as a filesystem
failure. It then degraded a healthy store, and that refused the failure commit of a pause whose seal could not be prepared.
**Reading taken**: a probe that meets a held lock says nothing about the filesystem. It answers busy and changes no mode, and the next
sweep probes again. Only an I/O or space failure degrades the store.

### A seal failure under a store that refuses its commit

When a pause's checkpoint cannot be retained or recorded, the guest runs on
([lifecycle/pause-resume.md](../lifecycle/pause-resume.md)). Where the store refuses the shard commit that follows the end of the VMM, the
row stays `pausing` with its checkpoint whole, held and recorded. **Meanwhile**: as built. A restart commits the row, and nothing the
guest wrote is lost. A design answer would say whether the running node also tries that commit again once the store takes writes.

### A create a restart ended in `creating`

A placement query for a create whose attempt a control-process restart ended in `creating` answered `create_cancelled`, as a
caller's cancel does. **Reading taken**: the answer follows the cancel record the restart wrote. A restart's cancel answers `failed`
(`host_fault`, `cancelled`), an end of unknown outcome answers `failed` (`ambiguous`), and only a caller's cancel answers
`create_cancelled`.

### The seal's layout and a closure that changes after it

[artifacts/publication.md](../artifacts/publication.md) checks the laid-out closure against "the seal's layout", but the node listed the
checkpoint directory when the job was ensured. A file that grew after the seal was therefore taken as sealed. Its encode then failed the
memory plan's own check and blocked the job for an operator. **Reading taken**: the checkpoint record keeps the closure's files and
lengths at the seal, and the encode order carries them. A closure that changed since then fails `terminal`. A record written before
the seal kept its layout is read as the directory lies.

### A held capture refused by its rounds' record

V12 (d) refuses the capture whose rounds' record names another checkpoint. **Reading taken**: this refusal is a seal failure like any
other. The checkpoint is taken back, the guest runs on where its pages and disks can be given back, and the migration does not commit.

### Flat memory images

The catalog of flat memory images ([node/memory/layers.md](../node/memory/layers.md#catalog)) is built: its reconcile, offers, leases,
installs and the disk guard's eviction of idle images. V04 and V07 run on the simulated backend. The build
([node/memory/layers.md](../node/memory/layers.md#build)) is built too: the link of a checkpoint's own image, the decode (the build a push asks
for included), the driver's read-ahead of `read_first`, and restores over an image of a prefix of their chain with the filled
part of the newer generations ([Filled parts](../node/memory/layers.md#filled-parts) is otherwise not built: nothing fills a
part of a remote part's descriptor, and no settling loop chooses one). *(Since: a restore maps a remote part, and the build
fills the part a restore maps from its device; see
[A remote part mapped from its device](#a-remote-part-mapped-from-its-device).)*
**Readings taken**, each for the restore's speed and the node's density where the design leaves the choice:

- A generation is named by its objects (`owned`, `zero`, and `data` and its index where it has them). An entry lists its chain's
generations so, and an image serves a chain whose generations start with its own.
- An image ID is a UUIDv7, its 32 lowercase hex digits the directory's name. A build stages under `flat-memory/staging/`, which the
reconcile never touches. A removal renames the directory to `<image id>.gone` under the catalog's lock and deletes it after, so a
lease never meets a half-removed image. The next reconcile removes a name a crash left between the two steps.
- The reconcile runs in the inventory phase, after the adoption of the executions that survived and before the node serves. An
adopted execution's lease counts as a holder.
- A restore plans a flat image where an offered image holds its checkpoint's whole chain, or where it holds a prefix and the node
holds the filled part of the newer generations. The prefix form needs layered memory, so a backend without it plans only whole
chains and the build decodes whole chains for it. A restore of a prefix links the image as its base and the part beside it,
derives the run table of the two in the VM's directory, and stands its next capture's writer over the part. Such a restore maps
one page cache of the image with every other chain over it.
- A filled part is `<chain>-<first>-<last>.m.cow` in `memory-parts/` of the first data directory, its chain's 64 hex digits
first; a build makes it in `memory-parts/staging/` and renames it in whole, so a name in the store is a complete, sealed part.
The run links it as `part.<chain>.<first>-<last>.m.cow`, the name a remote part's descriptor takes, since a chain reads the two
alike. The store holds one part of each (chain, first, last): a second build of it keeps the first.
- The build fills a part instead of decoding the whole chain whenever an image of a prefix is offered and the node lays parts: it
writes only the newer generations' pages, where a whole decode would write every page again. Its charge of the maintenance
ledger is the newer generations' data bytes. A part a build left unfinished goes at the build's first pass, with the staged
images.
- A part's lease is held with its image's, for the VM's life, so neither goes while a VMM maps it. A restore whose image or part
is gone at the lease fails the start retryable, as before. A restart takes an image's lease again from the run's link name but
takes no part's lease: the part a VM's directory links has a second name, which the guard never evicts, so an adopted VMM's part
stays without a lease.
- The disk guard evicts idle filled parts after the idle images of the same filesystem, the least recently modified first, and
never one a lease holds or another name links. A part is a serving form, as an image is: its removal invalidates nothing.
- `into` of a flatten (which no design page details) is read as: the node makes the empty writer and names the chain it expects,
and the remote process fills the generations `onto` names into the writer's payload, marks the pages they own data or zero in its
map, and seals it naming the part. It refuses a layer of another chain, of another size, one that is not an empty writer, and a
part of generations that are not consecutive.
- A local resume and a create from a checkpoint plan first, then describe the checkpoint, then take the lease just before the launch
admission. A lease that finds its image gone fails the start `artifact_unavailable` (retryable), with the operation `not_applied`.
- The run links the image into its VM's chain directory as `flat-memory-<image id>`, and stands on that link as on an image. The
launch keeps the lease until the VMM exits; it gives the lease back after the run's layout, so an image no longer offered goes with
its last run. A restart takes the lease again for an adopted VMM from that link's name.
- The disk guard measures each filesystem that holds a catalog once a sweep and evicts above `evict_above` toward `evict_to`, of
flat images only. Unasked images go first, then those whose chain the last push asks `flat_memory` of; within each, the least
recently leased goes first. The simulated host's filesystems are a model a scenario fills: a developer's full disk never evicts a
test's images.
- A push's templates at the `full` level name the startup checkpoints the build wants, by the memory chain of each. Those of a
template that asks `flat_memory` come first, then the push's other startup checkpoints, then the restored chains. "That this node
laid out" is read as "whose objects the node holds whole": in its publication stores, or in the remote process's hydration
stores, which name objects the same way. A decode waits until then. A push replaces the set the one before named, and a failed
build's wait is kept. The set lives in memory, so a restarted node waits for the next push. A pushed chain is decoded as the
node's own tenant.
- A checkpoint's own image is linked when its publication's encode makes a chain of it, a seed of one generation. This holds for
any checkpoint that creates restore from (a snapshot, a fork with `publish`, a template), not only a startup checkpoint, because
the link copies no byte and frees no byte while the checkpoint lives. An archive or a replica round is never linked, because one
restore consumes it. The link takes the write bits off the checkpoint's sealed file. The VMM backends now keep a file that has no
write bit without one when they share it with the VMMs' group: 0440, where 0640 was. Without that, a mapped image would read as
incomplete at the next reconcile. The build's first pass of a catalog's life links whatever a crash left unlinked. A node that has
no remote process links too.
- The build decodes the chain of a checkpoint that a create restored with no image, since such a checkpoint is a base that later
creates restore again. The most recently restored chain goes first. A resume's checkpoint is never decoded whole, because the resume
consumes it. A node that has no remote process decodes nothing.
- The build runs on a loop of its own every 5 s, one decode at a time. A decode is a background job of the maintenance ledger on
the filesystem of the catalog's first root. Its output is the image's data bytes, held until the image is installed, and it pins
its chain's objects. A running decode is cancelled when its filesystem rises above `evict_above` or
keeps less than 4 MiB available. A cancelled decode settles as a failed one and is tried again after 5 minutes. A decode that found
a corrupt object is tried again after 6 hours. The reconcile never touches the staging directory. The build's first pass of a
catalog's life removes whatever a previous life left staged there.
- The VMM backend builds no snapshot around the image. A restore lays out the checkpoint's own directory and maps the image as its
memory, so an image directory holds only the image and its entry. The control process seals the image (no write bit) before it
writes the entry, whoever decoded it.
- A restore of a chain the node holds whole maps local files and records no first reads, so the build waits for no recording.
`read_first` comes from the chain document's recorded first reads (its `prefetch`).
- The node reads a chain's document and objects from its publication store under the artifact root, where an encode writes them,
and from the published store that a fetch fills.
- Three metrics the design's list lacks are kept: `agentrun_flat_memory_build_failures_total` (builds that failed, a cancelled
decode included), `agentrun_maintenance_ledger_refused_total` (jobs the maintenance ledger refused) and
`agentrun_flat_memory_decoding` (the decodes running, which the design's list names). A filled part's build counts as a decode
of its chain in all three.
- The driver of each real backend reads `read_first` ahead. Its `burst_restores_at` gates the reads, and a value of 0 turns the
read-ahead off as it turns the read advice off. The simulated backend reads nothing ahead.
- A startup checkpoint whose build recorded its first reads is published over the recorded chain, a seed the node encoded from
the checkpoint's own image with the order as its `prefetch`. That chain is the image's as much as an encode's is, so its image is
linked the same way, with the recorded order as its `read_first`; no other sealed chain is (a diff over rounds or a layer over a
served chain is not the image whole). A restore looks a checkpoint's image up by the chain its record names, which a checkpoint
the node built and published never names, so the link served no restore of the checkpoint itself. **Reading taken**: a
checkpoint whose publication made a chain of its own image is that chain to its restores, so the node that built a startup
checkpoint maps its linked image and reads its recorded first reads ahead. An archive or a replica round is never such a
checkpoint. The driver logs each read-ahead it asks.

## Found while restoring a published snapshot on another node

### The backings an execution of the node holds

[node/remote-process.md](../node/remote-process.md) has each keeper pass close "backings that no execution of the node holds",
the closes a crash or a lost answer left, but does not say when an execution holds a backing. The keeper took a running row at the
backing's generation. A restore over the remote process's devices resumes its VM before its row runs (its `after_restore` hook and
its hello come after), so a pass in that window closed the memory and root devices under the running VM: on real Firecracker the
kernel failed every later request of the device and the vCPU stopped with `EFAULT` about a second after the resume. **Reading
taken**: an execution holds a backing from the layout that opened it until its VMM exits or its start unwinds, whatever its row's
state; a row that runs at the backing's generation also holds it, which keeps the backings of a run a restart adopted (the process
that opened them is gone). Every other backing the remote process lists is closed, as before.

### The template files a registered checkpoint lies over

[artifacts/remote-reads.md](../artifacts/remote-reads.md#a-restores-files) has a restore lay out "a tools image it lacks", and a
publication root's `rootfs_chain` leaves out the registered template's layers, but neither page says how a node that never held
the template comes to hold them. A checkpoint names the tools image and the decoded images where the node that captured it held
them, so a restore elsewhere opened the capturing node's tools pool, and Firecracker refused the load (`Permission denied` on
the tools drive; a missing file on another host). **Reading taken**: a registered restore (of a snapshot or a startup
checkpoint) on a node that lacks the checkpoint resolves the publication, then pulls the template by the `registered`
reference the start carries, as a boot does (its images decoded, the tools image it pins pooled), within the start's budget.
The restore points each overlay image at this node's decoded store by name and the tools drive at this node's pool by digest,
where the node holds a file of that size; a file it does not hold is left as named. The root's `tools` stays unfilled: the
version pins the tools image the guest booted from. Taken whole, this reading put a full pull and decode of every image on
the restore's path, which [node/disks/roots.md](../node/disks/roots.md#lower-images) keeps off it: a restore of a published
snapshot maps an image the node has not decoded from the remote process's shared read-only device of that image. **Reading
narrowed**: where the node serves roots, the start allows `served` and the VMM maps the node's image transport over a served
device, the restore holds only the tools image the template pins before it starts, names each image's chain and the copies
of its layers in the closure it stands on, and the hydration loop pulls the template later (within a background pull's
budget, joined by any other start of the template); later starts map the decoded files. Elsewhere the pull lands first, as
read above.

## Found while reading a guest's reclaim on real Firecracker

### The class and limits a node's record answers

The public record requires `class` and `limits`, and a create names both, but the sandbox record of
[node/store.md](../node/store.md#sandboxes-shard) keeps neither: the node's VM description holds the class as its priority, and
nothing a record read takes. So a standalone node answered every sandbox `latency_sensitive` and unlimited, a best-effort one
whose guest ran best-effort's reclaim age among them. **Reading taken**: the record keeps the create's `class` and `limits`, which
the node's record answers; a row that names none (one written before) answers `latency_sensitive` and unlimited, as before. A
take keeps its stock's.

## Found while laying out pushed startup checkpoints on real Firecracker

### The class of a pushed checkpoint, and the planes that lay it out

[node/remote-process.md](../node/remote-process.md#pushed-startup-checkpoints) takes a checkpoint as the node's own where "the
checkpoint's CPU template equals the node's and the node's restore format reads the checkpoint's", while the cell places a
restore on any node that presents the checkpoint's CPU template among its qualified ones and reads its family at the same or a
newer revision ([control-plane/templates.md](../control-plane/templates.md#startup-checkpoints)). **Reading taken**: the node
uses the cell's rule, so it lays out exactly the checkpoints the cell would place restores of on it. The remote memory plane is a
node whose starts serve a remote memory backend, and the remote disk plane one that offers the `served` root realization. The
lay-out reads the root and the chain documents for the node's own tenant, as a restore of a `ready` descriptor would, with no
grant.

### What a pushed checkpoint's hydration fills

The level table names memory, disk and hot jobs. **Reading taken**: this node builds the memory jobs (the head job and, at
`full`, the whole chain from generation 0) and the disk jobs (the head job at every level, the whole chain at `disk` and
`full`), and a pass derives the pushed checkpoints' jobs and the running chains' (below); the hot jobs and the jobs of startup
builds and template targets are not built yet. A chain's two jobs share its bitmaps and frame
indexes, and the remote process answers an object another job fills as *busy*, which sends the job to its 30 s retry: a pass
starts a chain's whole job only once its head job has ended. A job names only the objects neither the publication store nor
the hydration store holds whole, so the whole job after a head job fills only the data.

The design keys a memory head job (`memory-head-<chain>`) but not a disk one. **Reading taken**: a disk head job is keyed
`rootfs-head-<document>`, beside the whole chain's `rootfs-<document>`; one pass runs at most one job of a chain, so the head
job's extents are warmed before the whole chain is filled. The head job lists each layer whose bootstrap extents the document
does not carry inline, with those extents. Its fill warms them into the sparse cache and leaves nothing whole in the store, so
the store cannot tell the pass it is done. The pass therefore keeps a finished head job's key as held for 15 minutes, the
time the design gives a head. Once the whole chain is in the store, the head job's objects are held whole and it lists
nothing. A served root stands on one chain, so the head job names no underlying image, and no `overlay_metadata` image is
held whole. A lay-out takes its disk chains from the same descriptors a restore of the checkpoint serves, since the root's
served record names only the memory chain.

### The objects a decode needs

[node/memory/layers.md](../node/memory/layers.md) decodes "a chain whose objects the node holds whole", and a memory job lists
"never the VMM state". The build counted the state among the objects it waited for, so a chain filled by hydration was never
decoded. **Reading taken**: the build waits for the objects a decode reads (each generation's bitmaps, frame index and data),
and pins those; the VMM state is not one.

### The image a restore of a served closure maps

A restore looks its flat image up by the chain its checkpoint's record names, and the record of a published closure fetched for
a restore names none: its `served.json` names the memory chain. So a node that decoded the chain still restored over the memory
device. **Reading taken**: a served closure's memory chain is the checkpoint's chain where its record names none; a restore
that maps a flat image of it opens no memory device, as the image is its memory whole. Its disks are still served.

### A running chain's job, and the settings that govern it

[node/remote-process.md](../node/remote-process.md#fills-and-hydration) derives a job per running chain "unless
`hydration.automatic = false`" and admits fills while "fewer than `hydration.max_fills` (8) run", while
[operations/configuration.md](../operations/configuration.md) listed neither key. **Reading taken**: both are keys of
`[hydration]`, `automatic` true and `max_fills` 8 by default, now in the configuration table. A running chain is the chain a
run's memory device serves, as its closure's `served.json` names it, and its job is read for the run's tenant, as the device
reads it; a pushed checkpoint's whole job of the same chain, read for the node's own tenant, shares the key and the fill, and the
running guest's comes first. A run that maps a flat image of its chain has no device and makes no job. A pass keeps each
running chain's decoded document between passes, by document and source, so a guest's run decodes it once.

A running guest's disk chain makes its job the same way: each root device a run stands on names its disk's chain in the
closure's `served.json`, and the job (`rootfs-<document>`, read for the run's tenant) lists the chain's layers in chain order. A
served root's device stands on the chain alone, with no held flat base and no underlying image, so the job skips no layer and
adds no image's layers; those parts of the design wait for template targets' jobs.


### What the hydration metrics count

[operations/metrics.md](../operations/metrics.md) names the hydration totals by a few words each ("bytes filled, bytes found
cached, fills failed") and the pushed checkpoints by state. **Reading taken**: *bytes filled* counts what a fill brought in,
the objects filled whole and the bytes it fetched to warm extents. *Bytes found cached* counts the objects a fill found its store
already held whole. A *failed fill* is one the pass retries in 30 s: an object failed or was busy, no outcome came, or the
fill's thread did not start. *Fills running*, *jobs waiting* and *bytes missing* are the node's own, summed over its engines
where a process runs several (each engine adds what changed since its last report). A held checkpoint is never counted *ready*
until a node reports its flat forms settled.

### The hydration store's budget, standings and sweep

[operations/configuration.md](../operations/configuration.md) bounds the store by `hydration.max_bytes`, "beyond objects a
running guest reads", while [node/remote-process.md](../node/remote-process.md#the-hydration-pass) admits a job where
"committed plus its missing bytes fit the store's budget". **Reading taken**: a running guest's objects count against
neither. The committed bytes and a job's missing bytes leave out every object a running guest reads, so a guest's own
chains fill however full the budget is, and the sweep counts only the objects no running guest reads. A job of extents warms
the sparse cache and commits nothing to the store.

A pass replaces the standings it found. An object is *kept* where a derived job names it or a running guest reads it (also
where hydration is not automatic). It is *redundant* where it belongs to a held checkpoint's memory chain decoded here, and
*ordinary* otherwise. Before the first pass every object is kept. The sweep runs on the hydration thread each minute. It gives
up redundant, then ordinary objects, least recently used first by the later of the file's access and modification times,
and never one a maintenance job pins. The disk guard gives up redundant hydrated objects before flat memory images, and
ordinary ones after filled parts. The sparse cache's chunks, which the design orders between the two, are the remote
process's.

### The distribution owner of pushed templates, and a held target's jobs

[node/remote-process.md](../node/remote-process.md#pushed-templates) keeps a target's state where it is named again "with the
same content". **Reading taken**: the content is the template's artifact, manifest digest and origin, so a level change or a
new startup checkpoint keeps it. A pull may run for at most 10 minutes. The design wakes the owner at a lay-out's end and when
the remote process serves again, and has a busy pull's place holder wake it. The owner has no hook into a create's pull or the
remote process's return. Instead, it looks at a wanted target again each second, the wait a busy refusal advises, and at a
failed one at its retry, at most 5 minutes after the failure.

The pass derives "each held template target" a head job or its whole images, but "a template whose images are all decoded here
makes no job". **Reading taken**: a `disk` or `full` target is pulled whole, so its images are decoded here and it makes no
job. A `head` or `hot` target is held at its head: its images' chains told, its tools files held, its record kept apart where
no start resolves it, nothing decoded; it makes its head job, and a restore of its checkpoints maps the images from served
devices and pulls it whole in the background. Where such a restore would wait for the pull, the target is pulled whole ahead
of its creates. A boot of a template held at its head pulls it whole first: the levels say what a node holds ahead of its
starts ([control-plane/templates.md](../control-plane/templates.md#distribution)), and only `disk` and `full` name the disk
whole. Holding whole a `head` or `hot` template with no startup checkpoint of the node's class, so that its boots need not
wait, would hold every template whole on every node: a first registration pushes `hot` before any checkpoint exists, and
nothing gives a whole hold back. An earlier reading pulled every target whole, which held every pushed template's images
decoded on every node whatever its level asked.

### What a hot fill warms, and how the ledger measures its entries

[node/remote-process.md](../node/remote-process.md#hot-data) has a hot fill warm "the blocks of its disk chain that its read
record names, and the pages a restore of its memory chain plays back", each cut at its cap, and the ledger lose an
entry "that holds less than half of what it brought in". **Readings taken**:

- **The plan.** A memory job's plan is a restore's `recorded_or_newest` plan: the manifest's prefetch list, else the newest
  generation's data runs. A disk job's plan is the job's hint, else the chain's own prefetch list. The cap counts the plan's
  own bytes (pages or blocks), not the object bytes that hold them, and truncates the last piece.
- **The outcome.** `held_bytes` counts the bytes of the warmed ranges the cache held before the warm, and `fetched_bytes`
  counts the bytes the warm fetched. A request of a warm ends only once each run it fetched is written to the cache, so the
  outcome never names a range that is still in flight, also where the warm was cancelled or a request of it failed.
- **Loss.** What an entry "brought in" is the bytes of its ranges after its last fill. A finished hot job counts as held for an
  hour, so the next fill measures what the cache still holds: when that fill finds less than half held, the entry is lost. A
  lost entry leaves the ledger without a withdrawal: the cache's own eviction already took most of it.
- **Idleness.** "Its template has not started" counts a start on this node of the template (a boot or a startup restore) or
  of the checkpoint itself. Where neither has started since the control process's first pass, the span counts from that pass,
  so a restart keeps the node's hot data for `hydration.hot_idle_days`.
- **Room.** A key the ledger does not hold is allowed only when the ledger's bytes plus the job's cap fit
  `hydration.hot_budget_bytes`. Each pass that leaves a hot job waiting for room counts one in
  `agentrun_hot_skipped_for_budget_total`.
- **Withdrawal.** An entry let go withdraws only the chunks no kept entry names.

The template holdings' `hot` flag is not built here: the holdings state no readiness flag at all yet (issue 0044).

### A held checkpoint's readiness, the queue's places and hot starts

[node/remote-process.md](../node/remote-process.md#pushed-startup-checkpoints) has a held checkpoint *ready* "when each flat form
its ask names is settled: a flat disk where it has no disk chain or its lay-out is not due, a flat memory where it has no
memory chain or the chain is decoded here". [The hydration pass](../node/remote-process.md#the-hydration-pass) keeps the
queue's places and spaces passes "while starts are hot (a start of the jail stock is running...)". **Readings taken**:

- **The ask.** A flat disk counts only at `disk` and `full`, and a flat memory image only at `full`, as the distribution
  defines them. A checkpoint whose ask names no form it heeds is ready as soon as it is held.
- **The flat disk.** No settling loop lays a pushed disk out yet (issue 0046), so no lay-out ever stops being due. The disk
  form is settled only where the checkpoint has no disk chain to lay out, as for one this node built.
- **The count.** The lay-out's set counts its laid-out checkpoints as held. Hydration then moves each ready one from held to
  ready, again whenever the held set changes and at each pass. The two states always add up to the laid-out set.
- **The queue.** A job that was waiting at the end of a pass (for a fill place, its chain's other fill, its retry, the
  disk, the hot ledger or the store's budget) keeps its place at the next pass. A job that started, completed or is no longer
  derived leaves the queue. The jobs of a sandbox that started are its running memory chain's job and its served disks'
  jobs, in the order the sandboxes started. No build waits on a fill yet, so nothing is sorted ahead for a build.
- **Hot starts.** "A start of the jail stock" is read as any create on the node, from its lock to its answer. Starts stay hot
  until 100 ms after the last create ends. While starts are hot, a pass begins no sooner than 250 ms after the previous one
  began, and takes every sandbox that started meanwhile.

### Peer discovery's inventory, interests and held manifests

[artifacts/remote-reads.md](../artifacts/remote-reads.md#peer-discovery) has the remote process state a provider inventory and
its interests as node-local records, and the control process carry the one in its facts and post the other.
[node/remote-process.md](../node/remote-process.md#held-manifests) has the control process learn, keep and tell the manifests
the node holds. **Readings taken**:

- **The inventory.** The remote process names a held manifest where any object of its entry is a file in the hydration
  store, the publication store or the directory peer imports install into. It names at most 1,024, in digest order, and
  marks the list truncated past that. The room it states is the provider's admission: the reads it admits less those it
  holds, the buffer bytes less those held, and whether it drains. The record's generation is the process's start in Unix
  milliseconds, and its sequence counts the records written. **Reading taken** (issue 0047) on chain documents, roots and
  bindings: the inventory names the chain documents and publication roots the provider serves by their digests. Those are
  the files of its document directories (the publication store's objects and the hydration store) that hash to their
  names and decode as a disk or memory chain document, and the files of the publication store's roots that hash to their
  names and decode as a root. Each list holds at most 1,024, in digest order, and the truncated mark covers all three
  lists. Every root binds its artifact to the manifest it carries; where two roots of one artifact differ, the first in
  digest order binds it. The roots are looked for with the manifests, every second. The documents are looked for every
  10 s, since their directories hold every object too. A file named by its content is read once while it stays, and its
  verdict is kept. The control plane
  indexes the three lists. It answers an interest of a root or of a document from that list, and it hints no provider for a
  manifest interest that names an artifact where the provider's root binds that artifact to another manifest.
- **Sampling.** The remote process samples its inventory every second and writes it on the stated cadence: 200 ms after a
  change, at most every 2 s, and every 30 s with no change.
- **Fills read peers.** A hydration fill and a hot fill read through a broker per manifest their objects are read under,
  for the job's tenant, as a backing's broker does. A fill therefore reads the holders discovery names, and its first read
  of a manifest with no holder known is an interest. A fill is a background read: it leads with the origin, and with a
  known holder only under `remote_read.background_peer_first`. That key reached no broker before; it now reaches every
  fill's broker and every backing's broker.
- **Interests.** An interest is a manifest a read found no holder for, with the blob and the tenant of that first read, at
  most 64. A tenant is required for any interest that is not a blob document's, so an interest read for no tenant is kept
  but not posted. An interest the hints answer with a holder is no longer posted. **Reading taken** (issue 0049) on
  roots, documents and artifacts. A read of a publication root (`ReadRoot`) and of a chain document a content name names
  (`FetchDocument`) asks the origin, in one request, and a hinted holder at once; the first answer that hashes to the
  name is the read's. A second holder is asked once the first failed, each for at most 5 s. A root is then checked
  against the artifact and manifest it must bind. A read that finds no holder hinted notes an interest of its kind. A root's names the artifact and the
  tenant of the read, and its blob is `roots/<digest>`. A document's names neither, and its blob is the document's object
  name. One read of a key in flight is shared by every reader, so a holder is asked once for it. A backing and a fill name
  the artifact they read for, so their interests and their range reads name it. A backing's is the checkpoint its served
  closure is of, which the closure's record keeps from its fetch. A fill's is the held checkpoint its job fills for. A
  running chain's fill names none, since one chain may stand under several checkpoints.
- **Posting.** The control process posts the interests with the first page of its members request, every 2 s, so a change
  waits at most one tick. It writes the hints of the interests answered with a holder, and rewrites them only when they
  change. The remote process reloads them on a wake of the run directory and on its records' tick. On Linux the wake is
  an inotify watch, answering only a write or a rename of one of the three records the control process writes there.
  Elsewhere, or where the watch cannot be made, the tick alone reloads them.
- **The facts.** The control process states the inventory while its record is valid, under the node's peer endpoint. It
  states the whole section at the first report and at each change. A record that is missing, stale or unreadable, or a node
  with no peer endpoint, states the section empty, which withdraws the node's hints.
- **Learning.** The control process learns an entry when:
  - a publication step answers `sent` or `held`: the manifest, every content-named copy the root binds, and the manifest's
    canonical bytes;
  - a published checkpoint is laid out here: the manifest and every content-named object its root references;
  - a template is registered: the root manifest's canonical bytes;
  - a handoff import installs its objects: the manifest and the objects installed.

  At the first telling after a start it learns every published row again, readied or not. **Reading taken** (issue 0047)
  on laid-out closures and imports: a fetch keeps the entry it learned in the closure's directory (`held.entry`), so the
  entry goes with the closure. An import keeps its own under the published directory's `held/`, one file per manifest,
  beside the objects it installed. The first telling after a start learns those again too.
- **Forgetting.** **Reading taken** (issue 0051): an object deleted for good leaves every entry that names it, and an
  entry left with none goes. A step carries the objects as `deleted`; the remote process drops the entries they empty on
  the same deletion, so `forgotten` carries only entries dropped whole: the manifest of a publication whose files were
  reclaimed (below), which the node no longer holds whatever objects other entries keep. A learn of an object whose
  deletion is not yet told, or of a manifest whose drop is not yet told, states the index whole, since a step's learned
  entries apply before its drops and deletions. Each deletion forgets only objects no other served store (the
  publication store, the store imports install into, a hydration directory) still holds.
- **Custody of a peer import.** **Reading taken** (issue 0051), where "Explicit peer imports" leaves it open:
  - The row is journaled `importing` before the import is asked, with no names; once the import answers, `importing` with
    the names the install is about to link (`objects/<name>` of its objects and chain documents, `roots/<digest>` of its
    root), only those the publication store does not hold yet; and `held` once installed. The import is answered only
    once `held` is journaled. The holder incarnation is the node and its instance, as the import names it.
  - Adoption: a sweep releases `adopted` a `held` row whose checkpoint has an artifact row on the node, before its 600 s
    bound, and a stale `importing` or `cancelling` row it cancels likewise. An adopted release keeps the files.
  - A `deleted` or `abandoned` release takes a linked name only while it is still one inode with the attempt's file, and
    not one a publication's copies, a handoff's kept root or a rootfs head names. A name another import in custody holds
    as the same inode passes to that import's row. A release that would take names waits while an encoder holds the
    publication store or a maintenance job runs. Objects no hydration directory holds go for good: they leave the import's kept entry and
    the held index.
  - A release clears the attempt's directory but for the cancel marker, which stays with the released row; the row is
    dropped after `lifecycle.terminal_retention_secs`, with what is left of the attempt.
- **The owners of the publication store.** **Reading taken** (issue 0051), where "Node-side collection" names the owner
  list: the node gathers it as paths under the store (`objects/<name>`, `roots/<digest>`), one list for every reclaim of
  the store and for the release of an import's custody. It names each publication record's copies and the roots it keeps
  (a handoff's export record included, but a record whose files were reclaimed), each rootfs head's objects and the lower
  layers its document references, the served closure of each artifact row (the objects its grants name, and each chain
  document it serves with the objects that document names), the names each import in custody linked, and each import's
  kept entry. An unfinished cut's objects are kept by their candidate record. A publication that owes work is named
  with the chains its encode reads and the objects its encode committed; what an encoder has not committed yet the
  activity lock covers. A gathering waits while a maintenance job runs, whose output no row names yet, and stops at a
  record that does not read. The names hold in both stores the node writes: the publication store (`<artifact root>/published`) and the
  store imports install into (`<data>/published`).
- **Reclaiming the publication store.** **Reading taken** (issue 0051):
  - The activity lock is taken by every disk encoder across its encode and its commit: a publication's encode, a round's
    root encode, a cut's export and a compaction. Each reclaim of the store holds it exclusive: the retirement, a handoff
    export's reclaim, a landed publication's eviction and an ended publication's reclaim. An encoder that finds it held
    waits for its next pass; a publication's encode and a round's wait up to 10 s for it first (then the step fails
    retryably). A reclaim that finds it held waits for its next pass, and takes it only where something is due.
  - The retirement runs in the maintenance pass and in each lifecycle sweep. An entry of the encode cache is kept for a
    reuse for an hour; past it, the object it names is recorded as a candidate (where it is not one) and the entry goes.
    A candidate older than `lifecycle.orphan_age_guard_secs` that no owner names leaves the store, whatever its name.
    So an unnamed object leaves an hour and the guard after its encode, and the cache keeps its whole hour of reuse.
    `.disk-folds` names no cache the node writes; nothing ages it.
  - A publication's files are reclaimed as one: the objects its copies and its encoded record name and the root it keeps,
    where no other owner names them, then its laid-out closure and the store's records of it. Its manifest leaves the
    held index whole, and its record is marked reclaimed: no gathering names it and no start learns it again.
  - A handoff's export record is the job row: a `held` outcome carries every copy its root binds. It is reclaimed by the
    artifact's release, by the handoff's rollback and by the sweep of exports whose artifact has no row. A release
    refuses only a publication that still owes work, and leaves an export it cannot reclaim now to that sweep.
  - A landed publication is a job `ready` at the origin that is no handoff's export. The disk guard evicts landed
    publications after laid-out closures, the one that ended first first, while the publication store's filesystem is
    above `evict_above`, until it is back at `evict_to`. A job that ended (`ready`, `failed` or `cancelled`) has its
    files reclaimed by the sweep from half of `lifecycle.terminal_retention_secs` on, so one held back has the rest of
    its retention before the row goes.
- **Telling.** The keepers' pass, once a second, tells the remote process it finds serving. A process it has not told gets
  the index whole; a told one gets one step of the entries learned or grown since. A telling that fails, or whose answer is
  not the position sent, states the index whole again, so an answer lost after the step applied cannot lose a later step. A
  failed telling waits 100 ms, doubling to 30 s, and is asked again at the first pass after the wait.
- **Logs.** A provider logs, at its first served range, each consumer it serves, for at most 4,096 consumers. A remote
  process logs each reload that applies hints.

### A template's holdings flags

[control-plane/facts.md](../control-plane/facts.md) names each flag of a template holding. The node computes them from what
it holds, and reads them so:

- **The root's images.** A registered template's root and each image of its overlay stand on files of the decoded store,
  named by their assembly. The root names its own chain document and each image's by that assembly, from the chain
  documents the node was told. A root standing on any file outside the decoded store has no remote root.
- **`encoded`.** Every layer of every image's chain is whole in a store of the remote plane: the publication stores and the
  hydration store. A pull decodes a chain from layers it fetches into staging and keeps no layer, so a pulled template is
  realized, not encoded.
- **`head`.** A start reads the root's first bytes without the origin: every image is encoded, every image carries its
  bootstrap inline, or every image is realized. The design names the root's head job, and no head job of a template root
  exists. A realized root is counted, since a start of it reads its flat files whole; without it, a node that holds a pulled
  template decoded would report no level at all.
- **`hot`.** The root's head is held, and the push names the template at `hot` or `full` with startup checkpoints of the
  node's class, each of them laid out here and warmed:
  - at `hot`, every hot entry the checkpoint wants (a memory chain decoded here wants none) is in the ledger;
  - at `full`, which warms no hot entry, each of its chains was found whole by the last hydration pass, or its memory is
    decoded here.

  A template pushed at `head` or `disk`, or with no checkpoint of the node's class, is not hot. Every wanted entry is held
  of an empty set, so the vacuous reading would make every template whose head is held hot. That would rank a node holding
  only the head with one holding the hot data. One case is excepted: a template pushed at `full` with no checkpoint of the
  node's class is hot once its root is whole (encoded or realized). `full` asks the disk and the memory whole, and such a
  node lacks nothing of either, so without the exception no node would ever hold `full` of a template that has no startup
  checkpoint ([control-plane/templates.md](../control-plane/templates.md#distribution)); a root that is whole never ranks a
  head-only holder with it. The push names every template to the holdings, those with no checkpoint of the class too.
- **`flat_disk` and `flat_memory`.** Every startup checkpoint of the node's class that the push names for the template is
  laid out here with that form settled: no disk chain left to lay out, or no memory chain or a memory chain decoded here.
  The flag is false where the push names no such checkpoint, or one of them is wanted, laying or declined.
- **Cost.** A read lists the records again when their directory changes, or after 30 s. It computes the flags again at
  most every 5 s, under the fact report's lock. What never changes of a root (each image's assembly, its layers and its
  bootstrap) is kept once every image's chain document is known. The revision rises only when a computation changes the
  set.

## Found while mapping a remote part from its device

### A remote part mapped from its device

[node/memory/README.md](../node/memory/README.md#sources-of-a-restore) plans a chain whose newest generations are a remote part,
and [node/memory/layers.md](../node/memory/layers.md#parts) gives the part a descriptor and a device. The node builds both.
**Readings taken**, each for the restore's speed and the node's density where the design leaves the choice:

- **Names.** The part's device node is linked as `memory.part.<i>.dev` (`i` counts the chain's parts from the newest, 0
  first) in the VM's chain directory, beside the descriptor and `memory.device`, not in the run directory: the engine
  opens a part's device beside the chain it walks. The descriptor is `part.<chain>.<first>-<last>.m.cow` there, the name a
  filled copy takes, so a copy replaces the descriptor and its device in one place.
- **The descriptor.** The member serving a part device writes the descriptor (`part.m.cow` in the backing's directory, as
  `PresentedMemoryDevice` says). The node writes it again for each restore with its parent set to the base the run stands
  it on (`memory.base`: a file, or the descriptor of a device), so one descriptor serves every base. The descriptor's
  digest, first and last must name the part asked.
- **Packing.** A part device lays the part's maximal owned ranges, data or zero, that hold at least one data block one
  after another from its first byte. The engine reads a part's block at its packed offset, and the run table maps it so.
- **A part over no base.** `MemoryDeviceSpec.part` with no `base` asks the part device to present the generations below
  the part too, as the whole device of those generations. That device has the key a template's own device has, so one
  pushed here is shared. `PresentedMemoryDevice.base` names its node. No wire field is added. The run binds that device
  with the part's chain digest as its content. No chain document of exactly those generations need exist, and a held
  chain's descriptor names only its part's chain; the part's first generation bounds what the device holds.
- **The rows.** A node plans part rows only where it lays parts and serves remote closures:
  - A fetched closure whose chain's oldest generations are an offered image here maps the image, then the newer
    generations' filled copy, or their part device where no copy is held.
  - A fetched closure with no such image, whose chain starts with the memory chain of a startup checkpoint pushed here,
    maps the template's generations from the device the part device presents below it. A decoded template is an offered
    image, so that row's mapped form is the first.
  - A held chain over a part over its own base maps the part's filled copy, or its device over the base.
  - A held chain over a part whose base was a device maps an image of exactly the generations below the part in the
    device's place, with the filled copy or the part device over it. Where no such image is offered, it maps the base
    device the part device presents.
- **Leases.** The part device and the device presented below it are one memory backing of the run, which the run holds
  and closes as one. A device-bound base (a template's) needs a block device: binding it refuses on a node without one.
- **A pause.** A pause over a part copies the merge's pages from the part's device. A publication of a checkpoint over a
  part encodes only the layers above the descriptor, as one generation over the part's chain, and is refused where the
  part is not that chain's newest generations.
- **The settling loop's choice.** Each restore that maps a part from its device with no filled copy held tells the build
  the part's chain. Create, resume and warm all do; so does a create of a fetched closure planned over a device. The want
  stays until a build fills the copy. A paused guest's part is therefore wanted from the restore it paused after, and
  its next resume maps the copy. The build fills the part over the image of the generations below where one is offered,
  and decodes the whole chain otherwise. A failed build is tried again after 5 minutes.

## Found while creating a scratch disk through the public route

### A create's `live_fs` and its mounts

[contracts/api/sandboxes.md](../contracts/api/sandboxes.md) named `live_fs` exactly when `mounts` is, and
[node/mounts.md](../node/mounts.md) refuses `live_fs` without a provider's mount, so a create of a scratch disk alone was
refused both ways. **Reading taken:** the mounts page's rule. `live_fs` is named exactly when some mount's
`source.kind` is `provider`; a scratch disk or a filesystem device alone names none, as a capture policy means nothing
for them. The public schema's description, the node's public route and the API server's create check the same rule
before any side effect, and only a provider's mounts ask placement for room.

## Found while stopping the remote process

### When a silent remote process is hung, and what its withdrawal refuses

The acceptance text bounds a create's wait on a stopped remote process at 8 s, and
[node/remote-process.md](../node/remote-process.md) calls the process hung after 10 missed beats (5 s). **Reading
taken:** the 5 s bound is the mechanism, and the 8 s one is the bound by which a create no longer waits. The control
process watches the remote process; each beat (500 ms) records its phase, its devices and how long its shared state
left a probe unanswered. The process is hung after 10 missed beats, or once a probe stays unanswered 5 s while beats
flow with no gap over two beats (the first beats after a stop carry its age, which is no stall); it is down while its
watch is ended and no dial reaches it. While hung or down, its backings are withdrawn: every exchange of the starts with
it is refused at once and retryably, and a restore of a held served closure is refused before anything is admitted, so
placement chooses another node. The watch itself is always dialed. `agentrun_remote_up` is 1 only while it serves.

## Found while mounting a host directory in a jailed Cloud Hypervisor guest

### A filesystem device of a jailed Cloud Hypervisor VMM

[node/mounts.md](../node/mounts.md) exports a host directory through a virtiofsd the node owns, and a Cloud Hypervisor
VMM runs jailed under an account of its own. Four questions were left open. **Readings taken:**

- **The name.** A daemon's socket, manifest and log are named `exp-<16 hex>` from the first digits of the session's
  digest. The whole session ID would put the path past the 107 bytes a Unix socket holds. The manifest keeps the whole
  ID, so files another session holds are never stopped or taken. A socket path past 107 bytes is refused before a
  daemon starts, as infeasible on this node so that another node may serve it, and the node warns at its start when
  its run directory makes every such path too long.
- **Lending.** The device connects by path, so the socket is lent rather than passed as a descriptor. Its group becomes
  the VMM account's and its mode `0660` for the calls that connect: create and boot, a restore's device adds, and a hot
  plug. Each socket is given back as it was once the call answers. A node that is not user 0 runs its VMMs as itself
  and lends nothing.
- **One connection per daemon.** A virtiofsd serves a single connection and ends with it. Before a restore adds its
  devices, and before a capture attaches them again, the node starts again each of the sandbox's own exporter daemons
  that ended, at the same socket. It never does so under a live device, and never for an external socket, which
  belongs to its owner. The node attaches a device that a restore already added once: the same tag on the same
  socket adds nothing, and the same tag on another socket is refused.
- **Memory.** A vhost-user device maps guest memory shared. A guest with a filesystem therefore restores its memory by
  a copy of an image and never over layers or a memory device, so its captures write memory whole. A copy of the
  checkpoint's own memory file is staged with its state and shared with the VMMs' group, because a linked image keeps
  its owner's mode and the jailed VMM could not open it.

## Found while pairing the jailed process stock with slots

### How a jailed partition's process is paired with its slot

[node/network/topology.md](../node/network/topology.md#build-adopt-and-release) has a create claim a pooled slot with its
pooled VMM process, and [vmm/README.md](../vmm/README.md#process-pool) keeps a jailed partition where native networking
keeps a jail stock; neither says how the two are paired. A Firecracker VMM takes its TAP queue only as a descriptor it
inherits at its spawn, so an isolated pooled process can never serve a start with a NIC, and every such start spawned its
VMM inline. **Reading taken** (issue 0180):

- **The pairing.** The jailed partitions' refill takes a ready slot from the slot stock and spawns the process holding the
  slot's queue at descriptor 3, in the node's empty namespace like any VMM. Such a take moves no target of the slot stock,
  whose refill then builds its own target again: the pooled jails sit beside the stock, as the transit pool already counts
  them. With no ready slot the partition backs off 50 ms and looks again; nothing counts as a failure. A Firecracker node
  stocks jailed partitions only where native networking is on.
- **The claim.** A start whose VM has a NIC (a restore, a cold boot, a disk resume) first claims a stocked process of its
  jailed shape, before its lend, taken as any process a start takes; the network takes that process's slot as the run's,
  and the start's lend finds it. A run that holds a slot already refuses it, and the process goes back with its slot; the
  start then lends and spawns as before. A claim that finds no process counts the partition's miss once and raises its
  target.
- **The return.** A pooled process that ends with no VM (a failed build, an idle end, a start that gave it back) gives its
  slot back to the stock as it was where no run took it. Where a run took it, the slot is the run's and goes back with the
  run.
- **The stop.** A slot's TAP has one queue, which the kernel attaches to one open file at a time, so the next process
  cannot attach to a TAP a leftover VMM process still holds. The stop records the slots first, those of pooled processes
  as stocked, then ends the VMM stock, and the next start finds every recorded TAP free.

### Taking a held slot over at a restart

[node/network/topology.md](../node/network/topology.md#restart) attaches to the TAP of each stocked slot again at a
restart; it said a slot whose VMM outlived the restart holds no queue of the new process, its recycle attaching first.
The takeover attached to every recorded slot, held ones too, and a TAP's one queue is attached to one open file at a
time: the attach to a held slot whose adopted VMM still ran was refused, the slot dropped and its TAP left in the hub.
Attaching later costs as much: the adopted VMM's exit closed the last copy of the queue and detached it, and the
recycle attached it again, each under `rtnl`, while an attach before that exit was refused. A release also counted its
slot's VMM exited at once, though a kill does not wait for the exit: a slot could be recycled and lent to another
sandbox's VMM while the killed one still held a copy of its queue. **Reading taken**:

- **No attach at the takeover.** A held slot's TAP is found by its name, with nothing attached; a stocked slot's queue,
  which closed with the stopping process, is attached to again.
- **The queue taken back.** As sandbox-lab does, the engine takes a copy of each TAP queue back from every VMM it
  adopts, through the VMM's pidfd: Firecracker's at the descriptor numbers its manifest records, Cloud Hypervisor's,
  which reached it over its API socket, among its descriptors linked to the TUN device. The run's slot, where it holds
  no queue yet, keeps the first copy the kernel reports attached to its own TAP and closes the others: the VMM's exit
  then detaches nothing, the run's next lend lends the copy, and the slot's recycle attaches nothing. Beyond
  sandbox-lab, which takes the lowest TUN descriptor as the queue, a copy of another TAP is never kept.
- **Attached at the first need.** A held slot with no copy taken back (a VMM with no pidfd, a take that failed, no copy
  of its own TAP) attaches its queue at its run's next lend or at its recycle, an attach refused while the adopted VMM
  still holds the queue; one with no queue attached is destroyed by its TAP's index.
- **The wait for the exit.** A released slot is ready once every VMM that holds its queue exited. The engine tells
  the network each VMM it launched or adopted, before it watches that VMM's exit, and each one's exit, both by the VMM
  and its run, so an exit counts only against its own run's slot, whatever the order of the exits of two runs of one
  sandbox; a launch told twice counts once, and a launch of another run or of a sandbox that holds no slot counts for
  nothing. A lend whose start launched no VMM holds nothing back. A slot whose exit is never told waits the stock's
  5 s and is destroyed, as a slot whose retirement is never confirmed is.
- **Never stocked.** A held slot no run takes again is destroyed, never stocked, since a VMM may still hold its queue.
