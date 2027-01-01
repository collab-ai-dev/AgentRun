# Publication

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | How a checkpoint becomes durable: the publication job and its steps, input holds, object keys and physical copies, multipart uploads, root-last order, registry readiness separate from bytes, lost commit replies, peer exports, and the release of inputs |
| Owner area | artifacts |
| Depends on | [artifacts/README.md](README.md), [artifacts/formats.md](formats.md#publication-root), [artifacts/encode.md](encode.md), [artifacts/collection.md](collection.md), [node/remote-process.md](../node/remote-process.md#publication-steps) |

## The job

The control process owns each publication job: its row (`publication_intents` in the node database),
the routes that ensure and cancel it, every transition and every retry. At most
`publication.concurrent_jobs` (4) jobs run at once; a running handoff's job takes one of
`handoff_publications` (16) turns of its own, ahead of the queue. An ensure is never refused for want
of room: the job is a row, and the schedule turns the oldest owed jobs when a turn is free. A job that
waits out a retry holds no turn.

| Step | Run by | Work |
|---|---|---|
| `encode` | The remote process | Lay the checkpoint's closure out under `published/` in the artifact root; encode its disk as chains in the publication store; encode its memory only where the order's memory plan is `encode` (a full memory image with no chain: a seed, [artifacts/encode.md](encode.md)); name the chain a `sealed` plan carries and check it against the artifact's row; read the blobs the publication stores once to name them by content; answer the manifest and its digest. It compares the laid-out closure with the seal's layout before it encodes anything, and ends the job if a file is gone, added or of another length. It reads no chained file and syncs no file. |
| `send` | The remote process | Store every object the origin lacks as a new physical copy, then the root; refuse a laid-out manifest that is not the one `encode` answered |
| `ready` | The control process, or the admin worker | Move the artifact to `ready` with its content and its copies ([Readiness](#readiness)): a node-driven commit (an archive, a handoff, a replica) does it in its own commit call; a coordinator-driven publication (a snapshot or fork with `publish`, a template) is readied by the admin worker on the store from the node's publication status |

The control process settles the memory before it orders the step: it names a startup build's chain, waits for a Diff's
pending encode, and encodes a layered checkpoint's layers into one generation over its lineage's chain on its own encode
threads. That order then carries a `sealed` plan; the remote process never reads a layer. The chain encoder (seed,
extension, layered generation) is one library both processes link.

An `encode` order carries one plan for the memory and one for the disk, each naming the closure file
the chain stands for, so an order cannot name a chain and no file. The step checks the plan against
the artifact's row and refuses a plan that disagrees.

**A disk's writes go with its publication, or nothing goes.** The closure's file of a drive is the base
the disk stands on; what the guest wrote is only in the sealed deltas of the checkpoint's hold. Sent as
a blob, a written disk would be the template's image under the memory of a guest that knows other
files. The control process therefore opens each held chain when it takes the order. A drive of which a
sealed delta owns a block, as data or as zeros, is **written**, and so is each drive that stands on a
served disk, whose file is a hole. The order names the written drives, and the `encode` step refuses an
order whose written drive has no plan.

| The checkpoint's disks | What is sent |
|---|---|
| No drive is written | The first drive that can be a chain as one, every other as its file |
| One drive is written, over a registered template's image: a chain the node was told, with the copy its origin holds of every layer | The template's own layers by name and the deltas as layers above them. Nothing of the image is read, encoded or sent. The rest is as in the next row |
| One drive is written, over an image whose chain the node was told, and it cannot name those copies | The image as one layer and the deltas as a chain. It keeps the filesystem, the role and the block size of the told document: nothing is probed, so a guest that owns its whole disk (Windows, Android, macOS) and one that made another filesystem are published too |
| The drive stands on a served disk | The layers of the served chain by name, where the closure's grants give a copy of each, and the deltas above them. The rest is as in the row above |
| One drive is written, over any other image | The same chain, its filesystem read from the ext4 superblock through the deltas; refused as unsupported where there is none |
| Two or more drives are written | Refused as unsupported: a publication carries one disk |
| The checkpoint keeps its scratch disks | Refused as unsupported: the guest's memory has them mounted, and they restore on this node alone |
| A held chain or its record does not read, or its size is not its file's | Refused: the node no longer holds the artifact whole |

**A template's layers are named, not sent again.** Beside a told chain document the node keeps, for each origin it was told the
chain from, the copy of each of its layers (`chain-documents/<assembly>.copies`). A publication to that origin references the
layers at those copies; the document it writes begins with exactly the template's layers. The template is in the origin once, no
node encodes it again, and a node that holds it finds that the disk stands on it
([node/disks/roots.md](../node/disks/roots.md#laying-out-a-published-disk)). The image is encoded instead where the disk has another
size than the template, where its origin is not the node's, where no copies are known, and where its chain is within two layers of
its depth ceiling, since a fold would then take in template layers that the node does not have.
`agentrun_publication_bases_total` counts each by its reason.

**What a served guest lies over is named too.** A guest over served chains runs without their bytes, and its publication does not
fetch them. The node writes each chain's document from the closure's record, encodes the guest's layers over it, and references the
disk's layers and the data of the memory's generations. It fetches only the memory's bitmaps and frame indexes, some hundred KiB for
each generation of a guest of 4 GiB, which the root bundles for the next restore. A chain at its deepest is held whole, since the new
generation takes in its newest ones.
A handoff is the other case: its target imports everything from this node, so every object the chains name is held here before the
stop. A hold waits 10 s and as long as its bytes take at 100 MB/s (a design goal, not measured), at most 20 s while a handoff's guest
still runs. What arrived before a hold failed is kept, so the next one fetches the rest alone
(tests `what_the_origin_holds_is_named_and_only_what_a_root_bundles_is_fetched`,
`what_arrived_before_a_fetch_failed_is_kept_for_the_next`).

A refusal is a job that is `failed` from its first row, with the drive and the reason, and with no step
run: its owner ends what the job was for, as with any `terminal` failure, instead of asking again. A
handoff rolls back at once and the guest runs on. A fresh attempt of an archive is planned anew. The
checkpoint stays as it was, so the sandbox resumes on its node. The refusal is logged, and
`agentrun_publication_disks_refused_total` counts it. A chain that could not be read this time (an I/O
error other than a missing file) is no refusal: the ask fails, and the next one opens it again.

Each step runs under the job's **fence**: a request for the step already running attaches to it; a
request below the fence is refused; a request above it stops the running step first. The remote
process records each outcome under its state directory before it answers, and answers that outcome to
the next request for the same step, so an outcome reached while the control process was down is not
lost. **The node acknowledges only an outcome that it heard**: the acknowledgement of a send that ended drops the send's plan, and
a send without its plan stores every object a second time under other names
(test `a_lost_answer_and_a_restart_leave_one_whole_publication`). Its records (an outcome, a send's plan, what an encode laid out) are renamed into place and not synced: one that a power
loss left empty or cut short is taken for none, and what it said is made again. A send that finds nothing laid out so has the
checkpoint encoded once more; a second such send, or an encode that finds the checkpoint gone, ends the job.

A failure the remote process calls permanent blocks the job for an operator, who is asked
again every `publication.reprobe_after_secs` (300) and at once on a daemon restart; every other
failure retries after `publication.retry_after_secs` (15), jittered so the nodes of a cell that lost
one origin do not come back to it at once (design goals, not measured). A failure of the node's own files is judged by its
cause, wherever in an encoder it shows: a full disk, a failed read or no free descriptor retries, and a file or a filesystem
that may not be written blocks.

A closure that changed since its seal (a file gone, added or of another length), or a sealed artifact the node no longer
holds, fails the `encode` step with the class `terminal`, which no wait and no operator can change. A `terminal` failure ends
the job `failed` and releases what it uploaded. Its owner answers `publication_failed`, not retryable: an archive attempt does
not commit (an operation's archive leaves the sandbox paused; a node's own archive arms a fresh attempt), and a snapshot, fork
or template publication ends its operation `failed`.

## Input holds

| Input | Held by | Until |
|---|---|---|
| The checkpoint directory and its files | The publication intent names it; the sweep's release of unclaimed checkpoints counts it as named | The job ends |
| The sealed deltas of its disks and memory | The checkpoint's hold ([node/disks/chains.md](../node/disks/chains.md#holds)) | The checkpoint goes |
| A cut's chain | The cut's pin | The cut is dropped after its publication |
| The parent memory chain's objects | The pending encode's hydration hold ([artifacts/encode.md](encode.md#what-a-pending-encode-holds)) | The encode ends |
| The laid-out closure under `published/` | The job | The job's acknowledgement; then the publication store keeps the objects any record, chain or head on the node names |

The `Encode` step lays the closure out under `published/` by copying it, so a committed layout stands whatever happens to
its source:

1. It copies the checkpoint directory into `published/.<artifact>.<operation>.staging/`, each file's data extents only (holes
stay holes; a filesystem that names no extents gets a full copy and a warning). A file that a chain stands for (the base of a
written disk, a memory whose layers the capture made) is not copied: the encode reads its layers where they lie, and nobody
reads the file. A symlink or special file in the closure
refuses the step. A stale staging directory of the same step is removed first.

2. One rename makes it `published/<artifact>/`. A retried step that finds that directory answers from it and never asks for
the source again, so a step retried after the checkpoint was reclaimed still has every file it reads. One whose plan reads a
file that the plan before it left to a chain lays the closure out again, from the checkpoint.

3. The encode reads the laid-out files in place. Each object it names goes into `published/objects/<digest>` by a hard link;
a link that fails for any reason other than an existing name (another filesystem, a missing feature, a permission) falls
back to a copy that is checked at its size. A name found at another size **before** the link is moved aside to
`.staging/<name>.<uuidv7>.torn` (with a warning) and the object published again; only a name that appears at another size
while this node links refuses the step. The store holds an object where a regular file of its size stands under its name.

The layout so costs the VMM's state and the small files, and a memory or a disk only where it goes as a file or is encoded
from its image.

## Object keys and copies

| Key | Holds |
|---|---|
| `<prefix>objects/<name>.<copy>` | One physical copy of an object; `<name>` is `sha256:<hex>` or `uuid7:<tenant>-<uuid>`, `<copy>` a UUIDv7 the uploader minted |
| `<prefix>roots/sha256:<hex>.<copy>` | One physical copy of a publication root |

An artifact's durable location is `origin://<origin-id>/<root key>`. It names no endpoint and no
credential: every node configures the origin under the same ID with its own endpoint and credentials.

Before `send`, the node asks which of its object names have a `present` copy on its origin: the node-to-cell call
`POST /internal/v1/origins/{origin_id}/copies:present` (at most 4,096 names a call; the API server reads the store's copy rows and answers each
name's present copy or none) ([contracts/node-control.md](../contracts/node-control.md#node-to-cell-calls)). It uploads each name that has none as a new copy, and reuses the present copies of the rest.
A lookup that is not answered costs an upload, not the publication.

A layer that the closure references and the node does not hold has no such way out. A root that named it without a copy would be
accepted, and no other node could read the disk. So its copy is the store's answer and nothing else:

| The store says of a referenced layer | The `send` |
|---|---|
| A `present` copy | Binds it, whatever copy the node was told |
| None, and the node holds the object whole after all | Stores it as a new copy |
| None, or only a copy that a commit was refused for | Ends as `unreferenced`. Over a registered template's image the job goes back to `encoding`, and from then on carries the image. Over a served chain the node fetches the objects by the closure's grants and sends the same closure again, which stores them as new copies (test `a_publication_over_a_served_closure_names_what_the_origin_holds`) |
| Nothing: the lookup failed | Is tried again later |

(tests `a_registered_layer_is_bound_at_the_copy_the_cell_names_and_never_read_or_sent`,
`a_send_over_a_registered_layer_waits_for_the_cells_answer`,
`a_registered_layer_that_no_origin_holds_has_the_closure_encoded_with_its_base`).
A handoff's closure goes to no origin and asks nobody: it binds the copies the node was told.
The commit's list of copies names the referenced layers with the rest, so the artifact keeps them from the collector.
Copies from two concurrent publications of one name are both valid; the ready transition binds one,
and the other, unreferenced, is collected ([artifacts/collection.md](collection.md#physical-copies)).
An answered copy is neither uploaded nor looked at, so a row whose bytes are gone would give every later artifact the same hole: what the origin
lost leaves `present` ([artifacts/collection.md](collection.md#copies-the-origin-lost)), and the next publication uploads it again.

**A reader resolves an object's key from the root alone.** The root's `copies` names, for every object it references, the copy the publication
stored or reused ([artifacts/formats.md](formats.md#publication-root)), and the ready transition binds exactly those copies. A restore that
reads an object from the origin builds `objects/<name>.<copy>` from the root it already holds: no store call on the read path. A peer serves by
name from its own complete copy and needs no copy key ([contracts/peer-transport.md](../contracts/peer-transport.md)). The collector never
condemns a copy that a ready artifact's root names ([artifacts/collection.md](collection.md#physical-copies)).

## The durable origin's configuration

The node's durable origin (`artifact_storage.origin`, [operations/configuration.md](../operations/configuration.md)) is one of
two kinds. Unknown fields refuse the configuration.

| Kind | Fields |
|---|---|
| `s3`: any store that speaks the S3 API | `id`; `endpoint` (scheme, host, optional base path); `region`; `bucket`; `prefix` (empty, or ending in `/`); `addressing` (`path`, the default, or `virtual_host`); `credentials`; `conditional_create` (optional); `part_bytes`, `max_concurrent_parts`, `request_timeout_secs` (0 takes the defaults below) |
| `filesystem`: one host's directory, for tests and single-host drills, never a cell's durability | `id`, `root` |

**Conditional create.** `conditional_create` is `{header, value, on_multipart}`: the header the store honors to refuse an
overwrite (`if-none-match: *` on S3; `x-oss-forbid-overwrite` or `x-tos-forbid-overwrite` on stores that spell it so), and
whether the store honors it when it completes a multipart upload. The configuration accepts these three names alone. When it is unset no header is sent: names are content
names or assigned UUIDv7 names, so an overwrite writes the same bytes, and the header is only an optimization. A store whose
header overwrites anyway (an S3 gateway that ignores all three) leaves it unset.

**What a store has to do** is a test: `the_store_that_the_environment_names_keeps_the_contract` of `agentrun-origin` asks the store that
the file in `AGENTRUN_ORIGIN_CONTRACT` names (an `s3` origin without its `kind`), prints what the store does line by line, and fails where
it lacks something a cell cannot do without. It writes about 12 MiB under a prefix of its own and deletes them.

**Credentials.** `credentials` is one of four kinds. A provider refreshes on a thread of its own; no request waits for it.

| Kind | Source |
|---|---|
| `static` | Access key and secret in the configuration (tests) |
| `environment` | `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY` and an optional session token, read once |
| `file {path}` | A [secret file](../security/keys-and-credentials.md) in the `credential_process` JSON form, checked by a stat at most once a second and read again when it changes. One that breaks the rule of secret files, or holds no credential, refuses the start; one that is missing may still come |
| `process {command}` | A command whose output is the `credential_process` JSON form |

A refresh is due at `fetched + max(lifetime / 4, min(lifetime / 2, lifetime − 15 min))`, where `lifetime` is the expiry minus
the fetch time. A failing source is tried again after 1 s, doubling to 60 s, with jitter, and never more than once a second.
A request that finds no usable credential is refused at once as retryable (`credentials pending`).

What a `401` or `403` refuses is told by its error code, because only a refused credential is repaired by a fresh one:

| Refused | Codes | What follows |
|---|---|---|
| The credential | `ExpiredToken`, `TokenRefreshRequired`, `InvalidAccessKeyId`, `InvalidToken`, `SignatureDoesNotMatch`; any `401` | It is withheld and fetched again; a read waits for the fresh one within its deadline and spends no attempt. While the source fails it is handed out again. A source that gives the refused one again is asked at most every 10 s |
| The object | `AccessDenied` | The origin leaves this read; the credential serves every other one |
| The clock | `RequestTimeTooSkewed` | The origin leaves this read; the log names both clocks, once a minute |
| Unknown | No code, or another one | One fetch in 60 s, during which the credential serves on; then it is taken for the object |

A static or environment credential is read once, so nothing is awaited. A tool that uploads once and ends (a template's or a tools release's publication) has no
later attempt to be answered: it waits for its first credential before its first upload, at most 60 s, and ends with the source's
own error at the first failed fetch.

**Stores that differ from S3.** An S3 gateway that reports every listed part with size 0 makes a resumed upload send every
part again; one that answers `501` to the listing of open uploads needs a bucket rule that ends incomplete uploads. Neither
changes the protocol.

## Uploads

| Setting | Default | Meaning |
|---|---|---|
| `artifact_storage.origin.part_bytes` | 0 = 16 MiB (at least 5 MiB) | Multipart part size |
| `artifact_storage.origin.max_concurrent_parts` | 0 = 4 | Parts in flight per object |
| `artifact_storage.origin.request_timeout_secs` | 0 = 60 | One request |
| Attempts of a transient failure | 4 | Per request |
| Objects in flight | 4 | Per publication |

- A put of an object above one part uses a multipart upload. A resumable put returns its upload
when it stops: its ID and its part size (`<part bytes>/<upload ID>`). The job's row keeps it, and the next attempt sends only the
missing parts, cut as the upload cut them, also where the setting has changed since. The plan of a send that failed or did not
answer stays on disk for the next one, so what is stored under a copy is never sent under another; it goes with the outcome that ends the sends,
or with the job's cancel.
- A stop of a send ends the objects on their way at once, and the send answers the uploads they leave open. A send that takes its
place goes on with them, also where the job never heard of them. A cancel waits up to 20 s for the step, and aborts what it left
and what the job's row names once it has ended, never beside a step that still sends: the origin would keep a part that comes after
the abort. A job that failed for good and a job that starts again abort what they left too (`AbortUploads`).
- What nobody could abort (a step that did not stop in time, a process that was killed) is left to the bucket. Give the bucket one
lifecycle rule: abort incomplete multipart uploads after 7 days. Their parts are billed and no listing of objects shows them.

- **Integrity and resume.** A content name's SHA-256 is computed while the object is read for upload, and a mismatch is
refused; an assigned name is held to its size, and its bytes are not hashed. No caller hashes an object before it hands it over. A stat first: an equal size answers
already present; an object under a copy ID that this publication made itself, which nothing can hold yet, is sent without one. With a
conditional-create header configured, a `412` answers already present. A resume lists the open upload's parts and reuses a part only if both
its number and its length match (such a part is read only to hash an object with a content name); a vanished upload ID opens a new upload. The part
size is raised to ceil(size / 10,000). A completion whose `200` carries `<Error>` is retried; an object already present at
completion aborts the upload. Every part takes a Publish-class place in the remote scheduler.

- **Retries and timeouts.** Transport errors and `408`, `425`, `429`, `5xx` are retried up to 4 attempts, after up to 100, 200 and
400 ms, the upper half of each drawn; a refused credential is fetched again and the request sent once more, after at most 10 s, without
spending an attempt. The 60 s
timeout bounds the response head and **each body frame**, not the request end to end.

- Every request is signed (SigV4); a body is signed over plain HTTP and sent unsigned over TLS (`UNSIGNED-PAYLOAD`).
Credentials refresh before expiry on a thread of their own; no request waits for them.

- **Blobs and chain objects before the root; the root last.** The root is the commit: a reader that
finds the root finds every object it names.

- A filesystem origin (tests and single-host drills) syncs what it stores, because another node
depends on the bytes: durability is paid exactly where data is published. Nothing else in the
publication syncs.

## Readiness

Bytes in the origin and the registry's readiness are separate facts. The `ready` request carries the
content manifest, its digest, and the list of copies the publication stores or reuses. The control
store applies **one transaction**: it checks the manifest against the identity it staged the artifact
under, checks that the list is complete (it names every blob of the manifest and the document of every
chain the record names; an empty or short list is refused), binds each object to its copy (it inserts a `present` row for a copy the request names as new, and refuses a reused
copy whose row is not `present`), records the content digest, and moves the artifact `sealed` → `ready`.

- A copy that a collector took between the lookup and the ready transition undoes the transaction, and the answer is `stale_copies` with
the objects concerned: a decision of the store, not an error, so the same request is never sent again. The node uploads a new copy of
each and asks again; a referenced layer it does not hold is bound at another present copy, or carried by a new encode. For a publication the admin worker drives, the worker starts the node's publication again with those names.
- A reused copy of an object that only artifacts of other tenants hold is answered the same way, whether it is there or not. The copy
the node then stores of its own proves that it has the bytes, and nobody learns who else does. A name that comes without any copy is
refused with `403`.

**The repair after `stale_copies`** is one more `send` of the same job, under the next fence. Its order carries the refused root's
location, every copy that root bound, and the names the store answered. The remote process plans from them: a new copy of each object
named and of the root, whatever it had chosen for them; every other copy stays, and a copy it had reused is asked for again. Nothing is
encoded again, and an object an earlier send stored is found there by a stat. An empty list says that only the root's own copy was
taken. A plan of the repair that is kept already is finished, not replaced, so an order sent twice stores nothing twice. An
attempt has at most three repairs, since a new copy is too young to be condemned: refused once more, the publication ends `failed`
with the names in its reason
(tests `a_refused_commit_stores_a_new_copy_of_each_object_named_and_of_the_root`, `a_refused_commit_owes_one_send_that_names_what_was_taken`).
`agentrun_publication_stale_copies_total` counts the refusals. A handoff's closure held for the node's peers has no copy in
an origin, so it has no repair.

- The request states how many objects the publication encoded (`object_count`). A list of another length is refused, so a list cut
short never makes a record that reaches less than its bytes (test `a_commit_that_does_not_name_every_object_is_refused`). A list holds at most 4,096 objects: an object is a whole file of a chain, so an artifact has tens.

- The objects, the copies and the root's own copy are bound together. The record reaches the objects of the list; the copies' rows say which bytes they are.

- An archive commit is a ready transition plus the anchor's `Archived` write and the operation's end,
in the same transaction ([lifecycle/archive.md](../lifecycle/archive.md#archived-pause)).

The store checks the object list for completeness, not for truth: a node that lists an object it does
not hold is not detected there. A restore that then finds an object missing fails as
`artifact_unavailable` and reports it.

## Lost commit replies

| Lost | Recovery |
|---|---|
| The answer to `send` | The next request for the step answers the recorded outcome |
| The answer to `ready` | The node asks again; the store answers by the artifact (idempotent) |
| The answer to an archive commit | The node sends it again; the store answers `committed` by the artifact |
| A remote process restart during `send` | The job issues `send` again and resumes the uploads its row kept |
| A control process restart | The job's row survives; the schedule turns it again |

## Peer exports

A handoff publishes to no origin, and a node that has none hands its guests over all the same: only a send to the origin is refused
there, until its configuration names one. Its job lays out the closure that a send would store in the node's
publication store, and keeps the canonical root where the node's range provider looks for roots
([lifecycle/migration.md](../lifecycle/migration.md#5-the-stop-and-hold-before-commit)). Of the disk
chain it carries the layers the node holds whole and references the template's registered layers; of
the memory chain it carries the generations above a template pushed to the node, and the VM state. A
layer it can neither carry nor reference refuses the move before the stop. Objects the node holds only
in its hydration store are linked into the publication store first. One record per artifact names
what an export links, on the source and on the target; a release of the artifact, a rollback of the
handoff and the sweep of artifacts with no row reclaim it, taking only objects no other record, chain
or head names.

## Release of inputs

| Event | Released |
|---|---|
| `ready` acknowledged: by the node's own commit, or by the admin worker's word (`ready` in the publication's request) once the store holds the artifact | The job's row ends (kept `lifecycle.terminal_retention_secs`); the laid-out closure stays as the publication store's objects while referenced. A published job that hears nothing for half that time ends by itself |
| A kept copy goes | Its checkpoint directory and hold |
| An origin holds the publication and disk pressure is high | Refetchable local copies ([node/disks/roots.md](../node/disks/roots.md#accounting-by-filesystem)) |
| The artifact is released | Its record goes `deleting`; its origin node is asked to drop its row ([collection.md](collection.md#node-side-collection)); its copies go when the collector condemns and deletes them |
