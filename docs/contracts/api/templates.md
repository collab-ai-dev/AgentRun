# Template and warm profile routes

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The public routes on templates, their versions, startup checkpoints, distribution, and warm profiles: request fields, answers and errors |
| Owner area | contracts |
| Depends on | [contracts/api/README.md](README.md), [control-plane/templates.md](../../control-plane/templates.md), [artifacts/template-images.md](../../artifacts/template-images.md) |

## Templates

| Route | Body or query | Answer |
|---|---|---|
| `PUT /v1/templates/{owner}/{name}` | `backend`, `manifest_digest`, `manifest`, `chain` (the disk chain document the manifest names, byte for byte), `lower_manifests?`, `origin`, `root` (the copy of `chain`), `copies` (the copy of every object the manifests name and of no other, at most 4,096), `start?`, `mount_slots?`, `scratch_disks?`, `published?`, `grants?`, `tools_release?` | `201` with the next version, or `200` with the version that already holds the same content (content-idempotent; no key needed) |
| `GET /v1/templates/{owner}/{name}` | `version?` | `200` with one version the caller may read, else the latest: its start, slots, tools release and image digest, startup checkpoints and coverage (below) |
| `GET /v1/templates/{owner}/{name}/versions` | `cursor`, `limit` | The versions the caller may read, oldest first |
| `GET /v1/templates` | `cursor`, `limit` | The caller's own names, each at its latest version |
| `DELETE /v1/templates/{owner}/{name}` | `version` (required), idempotency key | `200` with the deleted version; the latest version and the version a startup restore resolves to are `409`; `N` is never reused |
| `POST /v1/templates/{owner}/{name}/startup` | `version?`, `vcpus?`, `mem_mib?`, `class?` (the service class of the build's sandbox), `node_class?` (`{restore_format: {family, revision, virt?}, cpu_template}`: the class of node that builds), `memory_compression?`, `hydrate?` (boolean, default `true`); idempotency key | `202` with a `template_prepare` operation; a repeat of the key answers that operation whatever room the cell has; `409` where no node that takes work is of the class or can boot the version; `503` where those that can have no room |
| `PUT /v1/templates/{owner}/{name}/distribution` | `level` (`head`, `hot`, `disk`, `full`), `flat_disk?`, `flat_memory?`; idempotency key | `200`; `400` for a settled form at a level that does not take it; `503` when the cell's 1,024 entries are full |
| `GET .../distribution` | — | The level asked and the nodes that hold each level and settled form |
| `DELETE .../distribution` | idempotency key | `200`: nodes are no longer asked to hold the name ahead of starts (a withdrawal the name keeps for later versions) |

The images of a registration are checked together before the store is asked, and a refusal (`400`) names the digest it is about: the manifest
is an image manifest and has the digest named; `chain` is the document it names; the root is an overlay's upper or a whole disk; and
`lower_manifests` holds the manifest of each image the document names and no other. The version's `virtual_size` and `runtime` are read
from the document and stated by every read of the version. A document that names no runtime is of a Linux guest that takes the tools
release's only architecture, refused with `409` where the release has more.

`scratch_disks` lists up to four scratch disks, `{size_bytes, fs}`, that the version's sandboxes are expected to mount: each node that
the version is distributed to has their empty filesystems ready ([mounts](../../node/mounts.md#scratch-disks)). It is part of the version's
content and binds no create.

Every read of a version lists its `layers`, the base first, each by the digest of its image's manifest and the bytes that the origin
stores of it, and its `disk_digest`, the digest of the disk chain document of the root's own disk. A version published from a sandbox
keeps the layers of its source and adds one for the files that changed (over four layers, the top one is folded into the new one); one published with its source's memory has the same layers and the
same `disk_digest` as its source. The image of metadata over two or more layers is no layer and is not listed.

Every read of a version states of each startup checkpoint its node `class`, whether it is `ready`, and `nodes`: how many nodes that take
the caller's creates now restore it. `coverage` lists the node classes of the cell, `{class, nodes, covered}`, with `covered: true` where some
ready checkpoint of the version restores on a node of the class: a class with `false` is what a startup build is asked for, by naming it as
`node_class`. `nodes` and `coverage` are counted at the read by the rule that places a create, and are absent while the replica hears no node.
`published` is true for a version registered as published.

A startup checkpoint is cut once the readiness probe passes and the node's settle ends. The node waits for no service the
probe does not cover, and a restore runs no probe: a template whose services go on starting after its probe passes is captured
while they start, and every restored guest finishes their start. The author makes the probe cover each service the checkpoint must
hold started; an `exec` probe that passes only when the image's supervisor reports every program running is one way. Evidence
(sandbox-lab): historical measurement M-295: a template captured while its services started gave a first burst usable at a median
of 14,749 ms against 11,380 ms, 26 % more VMM CPU and twice the peak anonymous memory.

`hydrate: false` asks the build node to fill nothing into its hydration store for this build, its recording restore
included: the guests read their origins while the build lasts. A build whose guest maps its images directly then maps the
devices that serve them, and a node whose VMM cannot is refused. `hydrate` is part of the request's identity only where the
caller names it.

A version name is `owner/name@N`; a create may name `owner/name` (the latest, or for a startup restore the highest version with a ready
startup checkpoint). The `start` object: `argv`, `user?`, `cwd?`, `env?`, `readiness{probe, period_ms 100..60000, timeout_secs 1..1800}` (a probe is `exec {argv}`, `tcp {port}` or `http {port, path}`),
`liveness?{http_path|tcp, period_ms 1000..600000, timeout_ms, failure_threshold 1..100, initial_delay_ms <= 3600000}`, `restart?`
(`never`, `on_failure`, `always`), `stop?`, `hooks?{before_checkpoint, after_restore}`, `prime?[{argv, timeout_ms 100..600000}]` (1 to 32 commands, 600,000 ms together; [what they do](../../control-plane/templates.md#startup-checkpoints)), `disk_atime?`, `dev_shm_mib? 1..1048576`, `envd?`,
`sentry?` (default `false`: the only way to run a guest in the sentry), `sentry_options?{cpu_mitigations?, indirect_branch_barrier?, user_namespace?, landlock_file_rules?, tenant_root?, randomize_kstack_offset?, init_on_alloc?, multicast?, urgent_data?, congestion_control?, socket_timestamps?, network_namespaces_max? 0..64}` (each but the last a boolean; `landlock_file_rules`, `tenant_root`, `multicast`, `urgent_data`, `congestion_control` and `socket_timestamps` default `true`,
the other five `false`, and `network_namespaces_max` 64; refused without `sentry: true`, and `indirect_branch_barrier: true` without `cpu_mitigations: true`; unknown fields refused;
what each option gives the guest: [sentry/integration.md](../../sentry/integration.md#registration-and-tools-releases)). `:template` takes the same
`start` with the same refusals.
A mount slot: `name`, `provider`, `access`, `guest_path?`, `volume?`, `required?` (default `true`).

### Random numbers in a restored guest

Every sandbox restored from one startup checkpoint starts from the same memory. The kernel's generator gets new randomness
at each restore, so what a process reads from the kernel afterwards (`getrandom`, `/dev/urandom`) differs between two sandboxes.
A generator that a process seeded for itself before the capture does not: the default generators of a language's runtime or of a
numeric library, a session key that a server made at its start, a library that keeps random bytes ahead. Two sandboxes then draw
the same numbers, and a test with one sandbox never shows it. The template's author keeps three rules:

1. Draw no key, token or identifier before the capture that has to differ between sandboxes.
2. Seed such a generator again in the `after_restore` hook, from the kernel.
3. Where the process cannot be told, start it after the restore: the hook starts it anew.

## Warm profiles

| Route | Body | Answer |
|---|---|---|
| `PUT /v1/warm-profiles/{profile_id}` | `source` (`{kind: boot, template, vcpus?, mem_mib?}` or `{kind: restore, template}`), `count`, `frozen_count?`, `network?`; idempotency key | `200` with the profile |
| `GET /v1/warm-profiles`, `GET .../{profile_id}` | `cursor`, `limit` | Each profile with `ready`, `creating`, `frozen_ready`, `frozen_creating` (as the replica last heard) and `last_failure` |
| `DELETE /v1/warm-profiles/{profile_id}` | idempotency key | `200` with the final profile; its stock is retired by the controller |

A tenant holds at most 8 profiles, one per source text; the sum of counts is at most the tenant's quota limit (`429 quota_exceeded` past
it); a bare template name is refused. A `PUT` of the settings that are there changes nothing; one that changes a setting forgets `last_failure`.
