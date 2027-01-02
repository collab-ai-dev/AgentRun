# Templates, tools releases and warm profiles

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The control plane's side of templates: names, registration, versions and holds, mount slots, startup checkpoints per node class, which version and checkpoint a start uses, distribution levels, tools releases and pins, the template catalog and its read chain, read-back of a write, warm profiles, building and retiring warm stock, and the take-first create path |
| Owner area | control-plane |
| Depends on | [contracts/api/templates.md](../contracts/api/templates.md), [control-plane/store.md](store.md), [node/warm-stock.md](../node/warm-stock.md), [guest/boot-contract.md](../guest/boot-contract.md#tools-drive) |

## Names

| Spelling | Meaning | Resolved by |
|---|---|---|
| `owner/name`, `owner/name@N` | A registered template version | The API server, through the catalog and the read chain |
| A bare `name` | A template a node's own configuration names (standalone and development nodes) | The node; the control plane reads nothing |

A bare name has no version, no access rule and no warm stock.

## Registration

`PUT /v1/templates/{owner}/{name}` records a template whose bytes an operator's tool already uploaded to a durable origin.

1. Refuse an `owner` that is not the caller (`403`); check the name (1 to 128 of `[a-z0-9._-]`, starting with a letter or digit).

2. Refuse a backend that does not boot the guest's runtime (Firecracker boots no firmware), and `published` together with `grants`.

3. Check the images together: the inline manifest against `manifest_digest`, the disk chain document against the blob the manifest names,
the root's role (an overlay's upper or a whole disk), the 4,096-byte blocks of an overlay's filesystem, which are those of its drive, the manifest of every layer and metadata image the document names and no other, and
one copy of every object those manifests name and of no other. The guest runtime and the size of the root disk are read from the
document, never taken from the caller: a version never changes, so what is wrong here would fail every create of it.

4. Check the `start`: argv; readiness period 100 to 60,000 ms, timeout 1 to 1,800 s, probe target; `dev_shm_mib` 1 to 1,048,576;
a liveness needs a restart of `on_failure` or `always`, a period of 1,000 to 600,000 ms, a timeout of 100 ms to the period, 1 to
100 failures, an initial delay of at most an hour; hooks follow their points' rules (a `before_checkpoint` is sync, at most
600 s; an `after_restore` at most 60 s); 1 to 32 `prime` commands of 100 to 600,000 ms each and at most 600,000 ms together; `disk_atime` `relatime` or absent (the node's default, `noatime`); `sentry_options`
(seven options, [contracts/api/templates.md](../contracts/api/templates.md#templates)) only with `sentry: true`, and
`indirect_branch_barrier` only with `cpu_mitigations` (`invalid_request` otherwise). Registration does not check the start's user
against `tenant_root`: the guest's agent refuses an execution of root in a tenant with no root
([sentry/integration.md](../sentry/integration.md#the-tenant-with-no-root)).

5. Check the mount slots together: at most 16, unique by name, each fixed path absolute, clean, below the root, under no reserved path, and none equal
to or nested in another (`invalid_request`). The store checks them again: a version made from a sandbox keeps the slots of the version it started from.

6. Mint a root artifact ID for the owner, public when `published`.

7. In the store's transaction: resolve the version's **tools pin** (the release the registration names, else the latest active
release, its one image for the runtime's system, architecture and flavor (an Android guest takes Linux's), and, for a Linux guest of Firecracker or Cloud Hypervisor,
its kernel for that backend and architecture for each kind of node: a release with no such kernel answers `409`, and so does a sentry start
where no such kernel's switcher revision is the drive's sentry revision), register the content as the name's next
version, or answer the version that already holds the same manifest, backend, origin, start, slots, audience and pin; refuse an
audience the owner's sharing policy does not allow, and a manifest that names an object which only artifacts the owner may not read
hold, unless the owner [showed its bytes](#an-object-another-tenant-holds). It binds the
content's copies as a ready transition does ([artifacts/publication.md](../artifacts/publication.md#readiness)): the list must name a
copy for every blob the manifests name; it inserts a `present` row for each new copy, refuses a copy whose row is `condemned` or
`deleted`, and records the durable location `origin://<origin>/<root key>`, which is one of the copies. An operator's tool registers within
`collector.min_object_age_secs` of its uploads; a later registration whose copies were condemned is refused `409`, names the objects, and the tool uploads
them again under new copies.

8. Read the change back before answering ([Read-back](#read-back-of-a-write)).

`201` with the version, or `200` with the version that already held the content. **A version never changes content**: a start, the
slots and the tools pin belong to the version, so the same image with another start, other slots, or registered after another release
became active is another version.

### A version that holds another tenant's bytes

A version made from a sandbox keeps the layers of the version that the sandbox booted. Where another tenant owns that one and not
everybody may read it, the new version's readers must be among its readers: a tenant that was given a template gives it to nobody
else.

| The sandbox booted | What it makes may be |
|---|---|
| A published version, or one of the caller's own | Anything its sharing policy allows |
| A version granted to the caller | Private, or granted to tenants that may read that version, its owner included; never published |
| The caller's own version that was made from one granted to it | The same: the rule follows the bytes, not the name |

The API server's operation and the registration are both refused `forbidden` otherwise: a grant may be revoked while the version is
built. A caller whose grant was revoked meanwhile keeps, for itself, what it had made before.

### An object another tenant holds

Two tenants that convert one public image make the same files under the same names, and neither may learn from a digest alone what
the other holds. So who names an object shows its bytes: the registration brings a copy of its own for it. The store
answers such a registration `202` with the names to show and writes nothing; the API server asks a node of the origin to read
those copies whole (`POST /internal/v1/objects:verify`, at most 64 objects, two such checks at once on a node), and sends the
registration again with the names in `verified`, which the store takes from an API server only. A copy that another artifact binds
shows nothing. Bytes that do not hash to their name are `403`, with a message that does not say whether anybody holds the object; no
node that answers within 120 s is `503`, and the repeat works. After it the tenant holds the object like any other of its own: its
next version of it reads nothing, and what another tenant deletes takes none of its copies.

The read costs the image's size once for each tenant that converts it. An operator who publishes common base images once, with
an audience, saves that and the second copy.

### Mount slots

A version's slots are the live mounts each create of it binds (for example one subpath of a bucket per end user). A slot names a
provider and an access, and fixes the guest path and the volume where it names them. A create's mount of a slot's name binds what the
slot leaves open (subpath, credential, cache), may repeat what it fixes, and may ask the slot's access or `read_only`; another value for
a fixed field, or more access, is refused. A required slot left unbound refuses the create, and so does a provider's mount that names no slot of a version
that declares some; an unbound optional slot keeps its placeholder. Every boot of the version places a read-only placeholder at each fixed slot path, so
startup checkpoints and stock hold the placeholders.

The API server binds, once it knows the version and before it charges quota or places anything: a boot of the version and a restore of its startup
checkpoint alike (test `a_create_of_a_version_binds_its_mount_slots_before_anything_is_placed`). A mount may leave out what its slot fixes, its
`guest_path` too; a mount that binds no slot names all of itself. The refusal names the slot. The node gets complete mounts, and the slots in the version's
reference for the placeholders alone. Placement counts the providers of the bound mounts; stock is built with no mount, on a node that serves the providers
of the required slots. A create from a snapshot binds none: it carries the mounts its sandbox had. A template a node's own file configures has its slots
there, and that node binds them by the same rule.

A version may also declare `scratch_disks`, the sizes and filesystems of the scratch disks its sandboxes are expected to mount. They are part of
its content, a version published from a sandbox keeps those of its source, and they bind no create: each node the version is distributed to builds their
empty filesystems ahead ([node/mounts.md](../node/mounts.md#scratch-disks)). A version whose guest mounts no disk of the host is refused with one.

### Versions and holds

| Route | Behavior |
|---|---|
| `GET /v1/templates/{owner}/{name}[?version=N]` | One version the caller may read, else the latest, with coverage computed from the replica's node view |
| `GET .../versions` | The versions the caller may read, oldest first |
| `GET /v1/templates` | The caller's own names, each at its latest version |
| `DELETE .../{name}?version=N` | The owner deletes a superseded version's artifact; the latest version and the version a startup restore resolves to are `409`; `N` is never reused, and the same content registered again makes a new version |

The name holds its latest version's artifact and each startup checkpoint a restore of the name resolves to; the store's reference rule
refuses an owner's delete of a held artifact. Nothing deletes a version on its own. A version whose artifact is being deleted is gone to
its readers at once: it reads `404`, no list names it, and nothing starts from its checkpoints. A name holds the startup checkpoints of the one
version a restore of the name resolves to, so a superseded version's checkpoint can be deleted once a later version has its own.

## Startup checkpoints

A **startup checkpoint** is a ready checkpoint artifact of the template's owner, recorded on one version for one **node class** (a
restore format and a CPU template); a version holds at most 8 classes. `POST /v1/templates/{owner}/{name}/startup` builds one:

1. 

   Only the owner asks. A repeat of the key is answered by the operation it made, before anything else is looked at: a full cell refuses
no repeat. The request names the version (else the latest), a shape, a service class, a node class, a memory compression and whether the build
node fills what the build reads into its hydration store (`hydrate`, else `true`), all optional. Each is part of the request's identity;
`hydrate` counts only where the request names it.

2. 

   The shape is held to the tenant's limits, and to the one shape the template's firmware fits where its runtime names one.

3. 

   A node class that no node which takes work is of, and a ninth class, are refused, and leave no operation. A node's class is the restore
format it saves in and its current CPU template: a node that qualified a second template restores checkpoints of it, and builds none.

4. 

   The API server picks one live placeable node of the class that meets every constraint of a create that boots the version (its VMM
backend, the guest system and architecture that its runtime names, the origin, the agent's wire, the tenant's kind of node and roots) and has the room now, by every resource a create takes:
nearest the template's bytes, then most free memory. Where no node meets the constraints the request is refused with what they lack
(`409`); where those that do have no room, `503`. The node is told the class and refuses the build where its own is another by then
(it started again under another VMM or CPU template); the operation then fails with that answer.

5. 

   It stages a private checkpoint artifact whose ID derives from the operation and records a `template_prepare` operation; `202`.

6. 

   The worker asks the node to build the checkpoint; then it seals, publishes and readies the artifact, and records it on the version
with its class, shape, guest network shape and tools image. The node builds it on a thread of its own, outside the starts lane, one
build an operation, in this order:

   1. **Images.** Where the template is an overlay root that a guest of this node maps directly (the node attaches images as pmem
devices, its VMM attaches pmem, and every image can be mapped), the build boots the images as pmem devices or fails; it never
attaches them as drives, because a drive's page cache would enter the checkpoint and every restore would read it back. The node
first holds the registered template. Where it holds every image decoded, the build maps the decoded files. Where it does not and
its VMM maps a served device as a pmem device, the build maps the devices that serve them and waits on no fill. Where its VMM maps
no served device, the build has the hydration loop fill every object of the images, ahead of every job nothing waits on, then
decodes them; a build with `hydrate: false` is refused there (`unsupported_combination`). The fill fails the build where the node
keeps no hydration store, where an object is not filled, where the images miss more bytes than the store's budget, and where the
fill makes no progress for `template.build_fill_stall_secs` (600). Builds over one image share one fill.

   2. **Boot and readiness.** A create of the template under its owner and the default network boots the guest, starts the application
and waits until its readiness probe passes. The node waits for no service the probe does not cover
([contracts/api/templates.md](../contracts/api/templates.md)).
Then it runs the commands of the start's `prime`, in their order: a probe says that the services answer, not that they did their first
work, and what these commands leave (workers, caches, open files) is in the checkpoint of every sandbox. They run as the application does:
its user, its directory and the sandbox's environment. A command that does not exit with 0 within its `timeout_ms`, or whose end the node
did not see, fails the build with its last words on standard error, because the checkpoint would hold a half of their work. No other start
runs them, and what they leave is in every sandbox of the version: they must make nothing that has to differ between sandboxes.
Last it runs the start's `before_checkpoint` hook, where the start declares one: an abort fails the build. The hook runs before the
settle, so what it writes is settled and trimmed with the rest. The build sandbox is told of no resume, since it ends at its capture.

   3. **The SDK's command, then settle.** Where the template's start sets `envd: true`, the node runs `/bin/bash -l -c true` through the SDK daemon
as the SDK does, with the daemon's default user, within 10 s. One that does not end with 0 fails the build with what is wrong: the first of
`/bin/sh`, `/bin/bash`, `/usr/bin/ionice` and `/usr/bin/nice` that the image lacks, else the daemon's own words (a default user the image does not
know, a directory that does not exist; [contracts/e2b-facade.md](../contracts/e2b-facade.md#what-the-daemon-needs-from-an-image)). What the command
read stays in the page cache the checkpoint keeps, so the first command of each sandbox finds the shell, its libraries and its profile in memory.
Then the agent runs the read-only commands of `template.startup_settle` (`ls -al /` by default, each within 5,000 ms), then
the node waits a fixed 3,000 ms, and logs what the guest's VMM used of the CPUs over the last second of it, in thousandths of a CPU: what a
guest does at rest, every sandbox of the version does for as long as it lives
([artifacts/template-images.md](../artifacts/template-images.md#what-an-image-does-at-rest)). A settle command that the guest refuses, that fails or that runs past its time is logged and the
build goes on (a sentry guest whose tenant has no root refuses these commands, which run as root); a command whose end the node did
not see fails the build, because the checkpoint could hold it running. Measured (M-60): a restored agent's wait 4.2-7.4 ms to
3.7-4.0 ms with the wait, and a first command after a restore 45.8-53.5 ms to 32.6-37.7 ms with the commands.

   An Android guest is then asked once more for its services, within 15 s ([guest/linux-agent.md](../guest/linux-agent.md#android-mode)): it
may have lost one since it was ready, and says "booted" all the same. Whatever is not a clean yes fails the build with a retryable
`capacity_unavailable`; no wait follows for them to come back, because the guest would be captured in the middle of its second start.

   4. **Trim.** The guest trims its disks within `reclaim.trim_budget_ms` (1,000), as before every capture
([node/memory/capture.md](../node/memory/capture.md)); the trim comes before the shed, so the shed drops the block bitmaps the
trim read.

   5. **Shed and stop.** One reclaim request carries the steps of `template.startup_reclaim.steps` and, last, `stop_reclaim`; where the
plan names no step (the default), it carries `stop_reclaim` alone. Each step, the stop included, has
`template.startup_reclaim.step_budget_ms` (5,000). A step or a stop that does not answer `ran` fails the build; a stop that
answers `unsupported` (a guest that runs no reclaim) does not. Where the plan names steps, the backend then sheds the guest's free
pages ([node/memory/README.md](../node/memory/README.md#guest-reclaim)); one that gives back fewer than asked leaves a larger
checkpoint. `agentrun_startup_builds_short_total{short}` counts both: `no_reclaim` and `pages_kept`.

   6. **Capture.** The node checkpoints the sandbox into the staged artifact as a fork source with no children, whose memory is
the template's base: an Image the VMM writes directly ([node/memory/README.md](../node/memory/README.md#memory-forms-of-a-checkpoint)).
It ends the sandbox whether or not the capture succeeded.

   7. **Record.** Where the node encodes the memory into a chain and serves memory devices, it starts a **recorder**: one more sandbox of
the template's owner that restores the checkpoint from the device of that chain, with no playback and under the same `hydrate`.
The recorder is admitted as a create is (a ledger charge, a slot, a place of the starts lane), and a refusal ends the record. It
runs under the build's network input and egress policy, so its application's connections are new connections of the owner's
sandbox, as those of every later start of the checkpoint are; no ticket names it and no route lists it. It runs until the readiness
probe passes again, the commands of `prime` ran again (under keys of their own, since the restored guest has seen those of the build)
and the guest's reads settle: the record has grown by
no more than 1/64 in the last 2 s, read every 250 ms, and 30 s at most after those first calls. That order becomes the chain's recorded
order ([artifacts/remote-reads.md](../artifacts/remote-reads.md)). A recording that fails costs the checkpoint its order and nothing
else, except where the start names a `prime`: then it fails the build, because without the order each sandbox would read page by page what
those calls touch. Either end is counted, and so is a record that never settled (`agentrun_startup_builds_short_total`). Then the node ends it. Measured (M-294): an AIO guest's record held 82-103 MiB at the probe and 235-268 MiB settled. The
recorder restores over the checkpoint's own disks and records only its memory: **a startup checkpoint's writable disk carries no
recorded order**, since the restored guest finds what it read of the overlay's writable disk, which holds next to nothing but the
upper and work directories, in the captured page cache, and reads its files from the images
([artifacts/remote-reads.md](../artifacts/remote-reads.md#the-record-of-first-reads)). **The recorder records the images' first
reads where the node's VMM maps a served device as a pmem device** (Firecracker with its pmem-DAX start proof) and the recorder's
closure serves no disk: the node asks the remote process for one root backing of the images alone, each image a recording device
read from the decoded image the node holds, and the restore maps each device where the image's file stood. The settle counts the
images' blocks with the memory's pages; once it settles, the node writes the blocks each image's guest read first into an
image-reads document in its publication store ([artifacts/formats.md](../artifacts/formats.md#image-reads-document)), which the
publication stores and its root names. An image read nothing of is left out, and a backing that cannot be opened records no image
and costs the memory's record nothing. A node whose VMM maps images as drives records none: through a drive the restored guest
finds its files in the captured page cache, so the record would hold next to nothing.

   **Build sandboxes.** The build sandbox and the recorder carry the role `build` on their rows, and their IDs derive from the
operation ([contracts/identity.md](../contracts/identity.md#how-a-sandbox-id-is-born)). Each lives at most the build's budget (the
create budget plus the start's readiness timeout), the time limits of its `prime` and of its `before_checkpoint` hook, and 300 s (a
constant), whatever lifecycle the request names; the operation stays open for the readiness timeout and the `prime` twice more, once for
each of the two guests, and for the hook once; the node ends each as soon as the build is done with it, and a kill that fails leaves the row to that bound. A start of the control process forgets
every build, so its inventory ends every sandbox of role `build` before the node serves. No build sandbox pauses, is archived, is
taken or is moved ([D-58](../decisions/register.md#deviations-from-sandbox-lab)).

   A build that fails leaves its operation failed with the code and the retryability of the error that ended it: a fill that failed or
stalled is retryable (`artifact_unavailable`); a refused combination and a failed step or stop are not. The worker does not retry;
the caller asks again where the error is retryable. A node that restarts forgets the build and has no disposition of its operation:
the worker then asks it for the same build again, under the same operation. A node that is no longer admitted ends the operation with a retryable
error. `hydrate: false` fills nothing for the build's guests, its recording restore included, and fills no image
first: the guests read their origins while the build lasts. Measured (M-292): 20 builds fetched 1,978-2,006 MiB against 5,957 MiB,
each later build about 0.6 s longer.

   **Limits.** A startup build captures its guest after the readiness probe, the `prime` and the settle, whatever its services still do. A first
start on a node that has not decoded an overlay root's images reads each of their pages from the origin as the guest faults, except
what a `hot` fill warmed of a build's image record; a build on a node whose VMM maps images as drives records none. A start that
pulls the template first decodes every image whole, so the record helps only a node that serves the images. A startup checkpoint's writable disk carries no recorded order (step 7): of its disk chain, a `hot` node
warms only the blocks that a build booted over a served root read at its boot, which its capture kept as any cut's.

A prepare supersedes only its own class's checkpoint. Nothing prepares a checkpoint without a request, and nothing prepares one again after
an upgrade or a new tools release: **a new release reaches a template only through a new version.** A node restores a startup checkpoint
when it presents its CPU template and reads its restore format by the placement rule (same family, same or newer revision): a VMM minor
upgrade keeps checkpoints restorable; a new family fails `snapshot_not_restorable` until the owner prepares the new class. A template read
states, for each checkpoint, its class, whether it is ready and how many live placeable nodes restore it, and for each node class of the
cell whether some ready checkpoint restores on a node of it. Both are asked of the constraints a restore of the checkpoint is placed by,
so the read and the placement cannot disagree. They count the nodes the caller's creates may run on, are computed on each read and never
stored, and are absent while the replica hears no node.

A publication is refused before its operation (`unsupported_combination`) where the sandbox's node does not state `capture.disk`
([contracts/fact-plane.md](../contracts/fact-plane.md#capabilities)), and where the sandbox booted a whole disk, which has no layers to publish a change over.

What a node published is checked before the version is registered: every manifest parses, the root's has the digest that the node names, there
is a copy of exactly the objects the manifests name, and the version is found by a copy of the root's disk chain document. Anything else ends
the operation with `publication_failed`, and the name keeps its newest version. A publication always makes a version of its own, for its
checkpoint is of no other: one that publishes unchanged content every night adds a version every night, which its owner deletes.

A publication registers its version with a startup checkpoint for the publishing node's class: `memory: none` boots the version on the
publishing node with its start, under the network that a startup build's guest has, and cuts it once the application is ready and the
commands of its `prime` ran (600 s for the boot, and the readiness timeout and the time limits the start declares; the first reads are
recorded as those of a startup build); `memory: source` captures the source with its disk in one pause. A version whose
checkpoint carries its source's memory has no other; a prepare of it, a `boot` of it and warm stock of it are refused.

**With `memory: source` whoever may create from the version reads the source's disk block for block**, and a filesystem that deletes a
file leaves its bytes in the freed blocks. So while the source still runs, its guest discards every free extent once, however small (at
most 10 minutes, in turns of the trim's budget), and the capture follows. What the publisher deletes after that sweep passed it stays in
the version: delete first, publish then. Where the guest did not end the sweep, or its filesystem discards nothing, a version that every
tenant may create from is refused (`unsupported_combination`) with nothing captured; any other is published, and the node's answer, its
log and `agentrun_capture_sweeps_unfinished_total` say so. The guest's memory goes with such a version by definition: what a process holds
and what freed pages still hold is in it, and no sweep takes it out.

### Which version and checkpoint a start uses

| Start | Version | Error |
|---|---|---|
| `boot` of `owner/name` | The latest | `not_found`; `unsupported_combination` for a version with its source's memory |
| `boot` of `owner/name@N` | N | The same |
| `restore` `startup` of `owner/name` | The highest version with a ready startup checkpoint the caller may read | `snapshot_not_ready` (`409`) |
| `restore` `startup` of `owner/name@N` | N | `snapshot_not_ready` |

A startup restore takes one of the version's ready checkpoints under the guest network shape the create asks and of the kind of node the
tenant's policy names. One alone is taken as it is; of several, the one that the most nodes that take creates now restore, the newest among
equals. The hardware class that the tenant's warm stock was built of is kept while at least three quarters as many nodes restore it as the
first one: one node more or less in a cell of two kinds would otherwise have all stock of every restore profile built again. Every API
server judges by the stock the nodes report, for a create, a take and a build alike. A node counts by the same constraints the placement then uses, so what is chosen is what can be placed. Where nodes take creates and
none restores the checkpoint, a restore fails `snapshot_not_restorable` (`503`, retryable) before anything is charged; where no node takes
creates, it waits for one like a boot. A version whose ready checkpoints were built under another guest network alone is refused with
`unsupported_combination`, which names both networks: another preparation would help nobody. **A source never becomes another source**: a
missing checkpoint never boots the template.

## Distribution

`PUT /v1/templates/{owner}/{name}/distribution` asks every node that reads the template's origin to hold the name's latest version ahead of
starts, at a level: `head` (the manifests and documents), `hot` (also the data a start reads first, within a budget), `disk` (the disk whole)
or `full` (disk and memory whole). A first registration gives the name `hot` while the cell holds fewer than 512 entries; the cell holds at
most 1,024 (a full set answers `503`). While the latest version has no startup checkpoint yet, the set also has the older one that starts restore. The set
stands in this order: the latest version of each name, by owner and name, then those older ones; what does not fit is cut from the end, so a name never
loses its latest version to another, and `agentrun_admin_templates_not_pushed` counts the older ones without room. Beyond its level, a request may ask settled forms of the startup checkpoints: `flat_disk` (at `disk`
and `full`, asked there by default) and `flat_memory` (at `full`). A form asked at another level is refused (`invalid_request`): that
level holds no whole disk, or no whole memory, to settle it from. The admin worker pushes the set to every node whose last accepted set
differs, when the template generation moves and at least every 30 s. A node keeps the set in the memory of its control process, which may start
again within one incarnation: a node that is heard on a new fact stream is told again, and answers a set that it still holds as it did the first time. `GET .../distribution` answers the owner alone how many nodes the
distribution asks and how many hold each level and form, from the holdings they last reported; it names no node. **A start never waits for distribution.**

A version's reference, in a push and in a start alike, says what the version's start makes of its VM (`start_vm`: the sentry and its options, the
disks' access times, the size of `/dev/shm`, which hooks there are). A node keeps it with the template, so a boot of a version that a push
brought is the boot of one that the create itself brought. The start is not in the push: its environment is a secret, and only a node that boots the version is
told it.

## Tools releases

A **tools release** is a row of the control store: `staged` → `active` → `retired`, with one image per system, architecture and flavor (`plain`,
`envd` for the SDK, `agent` for Windows and macOS), their digests, the agent wire and the SDK daemon version, and at most one guest kernel per backend, architecture and kind of node
([guest/boot-contract.md](../guest/boot-contract.md#tools-releases-and-pins)). Staging is idempotent only when both images and kernels are equal,
refuses two images of one key and two kernels of one backend, architecture and kind of node, a kernel for PVM nodes that is not Firecracker's for x86_64, and a kernel for
hardware nodes whose switcher revision is not the sentry revision of each sentry drive of its architecture. The operator stages a release, activates it once the cell's nodes boot it, and
retires it once nothing runs it. A template version pins one image of a release for its life; every boot of the version takes it, and the
collector's roots include every image and kernel of every release, retired ones too.

The pin follows from the root and the start, and a registration no release serves is refused with `409`:

| Part of the pin | Taken from |
|---|---|
| Release | The one the registration names, staged or active; else the one last activated. A cell with no active release registers no template |
| Image | The system and architecture of the root's runtime; `envd` where the start runs the SDK daemon, `plain` where it does not, `agent` for Windows and macOS. An Android guest runs the Linux agent and takes the `plain` drive of `linux`. A root that names no runtime takes the release's only architecture |
| Kernels | For a Linux guest that boots one: the release's kernels for the backend and the image's architecture, one for each kind of node it serves. An Android version pins none: its guests boot their node's own `vmm.firecracker.kernel`, whose configuration the node checks at its start, and a node refuses such a version that names a kernel |
| Guest sentry | A start under the sentry needs an image that holds one, and pins only the kernels with that sentry's switcher; a release's hardware kernels are checked against its sentries when it is staged, and no PVM kernel has a switcher |
| A version of a running guest | The release that holds the drive the guest booted: its memory holds that drive's root. An older active release is found by the drive's digest |

**A boot runs only on a node whose kind the version pins a kernel for** ([vmm/pvm.md](../vmm/pvm.md)): a node takes the kernel of its own kind, fetches no other, and refuses a
pushed template with none for it (`kernel_not_pinned`). A tenant whose policy asks for a kind the version has no kernel for is refused with
`unsupported_combination`, a version with a kernel of one kind is placed on nodes of that kind alone, and its coverage names no class of the other. A restore boots
no kernel and is not held to the pin.

A startup checkpoint of a guest that booted another drive than the version's is refused. Placement keeps a boot of a pinned version to nodes of its image's
wire major; a node that does not boot the image's layout or qualify its SDK daemon refuses the start, and placement tries another node.

## The template catalog

Each API server holds in memory, for every registered name, the latest version and the highest version with a ready startup checkpoint,
with what decides who may read each (no manifests and no object lists). It holds at most 200,000 names and 256 MiB; a name past a bound
is left out and logged, and its creates use the tiers after the catalog.

| Step | What happens |
|---|---|
| First read | The catalog page by page (256 a page) under the generation of the first page; the replica serves meanwhile |
| Catch-up | On a higher generation, the changes since the one held (1,024 at most); an incomplete answer reads the whole catalog again |
| Wake | A store answer that names a higher generation: the policy poll names it every 5 s, whether the policies changed or not, and a template write names its own mark. A generation of the same epoch that another replica announced through Redis wakes it too. A failed read backs off up to 30 s |
| Kept file | The catalog is written to `<boot_snapshot_file>.templates` with the boot snapshot, where it changed; a replica that starts while the store is away starts from it. A file that was cut or changed is logged and left aside |

The store marks a name with its new generation in the same transaction as every write that can change its entry; a delete of a checkpoint marks
each name one of whose versions started from it. A create resolves a registered
template from three tiers, and each answers as the store would or not at all:

1. The catalog: the version the create means is one of the two held, and the reader may read the latest.
2. This replica's kept reads (two halves of 2,048): what the store answered under the generation the replica knows. A version its reader
pinned is asked for again after 15 minutes, because an older version can be deleted.
3. The store, with one call for concurrent reads of one question.

**No time ends what a replica holds, only a higher generation.** So creates of registered templates go on through an outage of the store and of
Redis, however long it lasts. That there is no such template only the store says, and that answer is not kept, so a template registered a
moment ago is found at once. That a version has no startup checkpoint for a create is final for its caller (`409 snapshot_not_ready`, or the wrong guest network),
so the store says that too: a create that would be refused by what the replica holds asks for the version once more. A create that finds its checkpoint asks for nothing.

### Read-back of a write

The store answers a write that changed a template (a registration, a delete, a distribution, the delete of a checkpoint) with the mark it left.
The replica does not answer the names it changed from memory until its catalog has reached that mark, and asks the store meanwhile. So **its
next create sees its own write**, also while an older transaction still holds the store's generation back. Other replicas follow by its
announcement through Redis, or by their policy poll.

A build changes its name in a write of the admin worker, which no replica makes. So the store's answer of a completed build
(`template_write`) states the name and the mark of its last write, and a replica takes both as those of a write of its own before it tells
the caller that the build succeeded, by a read or by the operation's stream. **Whoever reads the success restores what was built.**

## Warm profiles

A tenant declares its own warm stock: `PUT /v1/warm-profiles/{profile_id}` sets a source and a total `count`, and optionally `frozen_count`
(a subset, default 0) and a `network`.

| Rule | Value |
|---|---|
| Source | `boot` (template, optional `vcpus`, `mem_mib`) or `restore` (template only: the version's startup checkpoint) |
| Template | A registered template the tenant may read (else `404`); a bare name is refused. A restore profile may come before its checkpoint is built |
| Size | A boot's size, or the defaults where it names none, within the tenant's plan; a resizable boot is refused, since no create takes resizable stock |
| Profiles per tenant | At most 8, one per source text |
| Budget | The sum of counts at most the tenant's quota limit (or its running limit with quota off). The API server names the budget in every write, and the store's transaction checks it |
| Network | A network input with its DNS servers, resolved under the tenant's authority, with the default network's egress mode and adapter profile; the stock runs under it, and a create whose source is written as the profile's is gets it where it names none ([contracts/api/sandboxes.md](../contracts/api/sandboxes.md#create)) |

The API server checks each rule before it asks the store, and a refusal names the field.

A tenant over a lowered budget may still lower a count. The policy snapshot delivers profiles and warm views to every replica, so a create
finds them with no store read. `GET /v1/warm-profiles` answers each profile with `ready`, `creating`, `frozen_ready`, `frozen_creating` (as the
replica last heard the nodes) and `last_failure`, with the time it was first told: the same reason and message again
change nothing, so a profile that fails in every round moves the policies' revision once.

### Building and retiring stock

| Builder | Trigger | Operation ID |
|---|---|---|
| Refill in the API server | Each successful take seeds one replacement while reported stock plus this replica's refills is below the count plus this replica's takes of the key in the last 5 s | Derived from the take's operation, a UUIDv7 layout carrying the take's time |
| Warm controller in the admin worker | Each round, for a shortfall, a renewal or a retirement | Derived from the tenure epoch and a counter |

A stock create acquires quota as any create does, is placed best effort (one direct attempt, never queued, only while its shape is
[calm](scheduling.md#acquisition)), ranked so that a node at its warm ceiling comes last and the least stock of the key first (counting this replica's own picks and takes that no
report shows yet), and a node past its ceiling refuses `warm_ceiling`. Under pressure a stock create answers `capacity_unavailable` (stock waits for a calm
cell). The controller retires surplus by ID only, from a fresh listing (at most 1,024 a listing, 64 IDs a kill), and a node ends a sandbox only
while it is unclaimed idle stock ([node/warm-stock.md](../node/warm-stock.md#warm-kill)). A listing asks the nodes that drain as well: no take is sent to them, so only the controller ends what they hold.

**A stock create is one build per operation on one replica.** The controller asks again under the same operation when it did not get the
answer. A repeat joins the build that runs, or for 120 s is given the end of the build that ran, so it places nothing and charges nothing;
the build outlives the call that asked for it. A repeat at another replica may build one more, which the controller retires in its next
round. A create or a resolve of a source that no profile of the replica's snapshot has is refused as a conflict: a key computed without the
profile's network would name stock the profile does not keep.

## The take-first create path

The create route asks for a take before it acquires quota or queues a placement operation; a take calls no Redis and calls the store only for
network-policy references the replica does not hold yet.

1. Skip the take when `delivery.warm` is `never`, the source restores a named checkpoint, the create names a bare template or asks to be
resizable, no profile of the tenant covers the create, or no node reports idle stock of the tenant.

2. Authorize the tenant's epoch and validate the request as a create; skip when it sets `env` without `restart_application`.

3. Resolve the source, once for the take and the start; bind the request's live mounts to the version's slots (a failure skips the take).
**A profile covers a create that resolves to the same start**: the same version of the template and, for a boot, the same size, whatever text
either was written with. The one written as the create is comes first.

4. Derive the warm key from that start, under the covering profile's network, class and limits: a take matches stock of the create's own class
and limits only, and never stock of another version.

5. Try running stock, then frozen stock, on nodes not draining that report idle stock of the key, reach what the create's network needs (its DNS
servers over IPv4 or IPv6: the key names the network's shape and no server) and have room for each live mount's provider.

6. Bound the take by what it does. A plain take has a quarter of the caller's remaining time, at most 3 s. A take that runs a synchronous
after-restore hook (of stock restored from a checkpoint, and of all frozen stock, which its take restores) has the hook's timeout and 10 s
more. An explicit application restart has all the time left: the caller asked for the work. After a node accepted such a take no second node
is asked, and with less than 1 s left the create ends `capacity_unavailable`, retryable.

7. Send `TakeWarm` with the create's operation ID to the best node that reported within its freshness (traffic served first, fewest recent faults,
lowest pressure; a key many nodes hold is sampled); on `no_warm` or a refusal ask the next, twice at most. A take that `failed`
lost its node's stock, often for what the create asks, so no other node is asked: the create goes on as an ordinary one. Where the node says
that the sandbox ended, the charge of its build goes back before that create takes its own, once however often the node says so; one whose
end is not proven keeps its charge.

8. On success, pass the handover through the [fence](../lifecycle/create.md#the-fence-between-a-nodes-answer-and-the-caller), publish the directory entry, seed a refill, and answer
`served_from: warm`. Where no node took a sandbox, go on as an ordinary create under the same operation.

A take a node refuses as `forbidden` ends the create with that answer: nothing is placed. A take sent and not answered ends there: no other node and no other tier is asked. The create goes on under **an operation of its own**, and the
node is asked after 250 ms, 1 s and 3 s what became of the take's; a sandbox it took is killed by ID, and its charge goes back, as does that of stock the take ended there. With one operation for both, a create that
lands on the same node would answer the question with the sandbox its caller was given. A node that did not answer a take is skipped for 2 s. Under pressure, a queued create's wait ticket carries its warm key, and a node may offer an idle sandbox
of the key instead of capacity; a take won there refunds the quota the create acquired, once, seeds a refill as any take does, and answers `served_from: warm`.
