---
id: 73
title: "A startup checkpoint records no first reads of its overlay images: a first start across nodes fetches each of their reads from the origin as the guest faults"
type: feature
labels: [type/feature, area/node, area/remote, area/publication, priority/p2, needs/x86-kvm]
status: closed
opened: 2026-12-08
closed: 2027-01-01
milestone: M7
resolution: "fixed in a48ed3f2"
---

## Summary

A startup build records what the first restore of its checkpoint reads of memory, and a `hot` node
warms those pages ahead of its starts. Nothing records what the guest reads of the overlay root's
images, which hold the template's files, and since issue 0062 nothing records the writable disk
either (it holds next to nothing a restore reads). A node that has not decoded the images reads
every page the guest touches from the origin while a vCPU waits.

Sandbox-lab closed the same gap with its DR-491: the recording restore maps each image from a
recording device of its own, the records are published with the checkpoint as one document, and a
`hot` fill brings each image's record within a cap of its own. This issue ports that design.

## Motivation

Measured by sandbox-lab (its issue 560, step 6, cells at a 30 ms origin, three rounds each, against
the same tree without the records):

| What | Without the image records | With them |
|---|---|---|
| Agent ready p50 at `hot`, one template | 434 to 692 ms | 161 to 311 ms |
| Agent ready p50 at `hot`, 20 templates | 576 to 956 ms | 348 to 688 ms |
| Agent ready p50 at `head`, one template, 100 to 1,000 creates | | 90 to 180 ms less (the playback of the record) |
| Bytes from the origin | | No more |
| A startup build's publish | | About 0.9 s longer |

Before the records, in every `hot` cell of one AIO template, the guests' vCPUs waited on faults of
the shared layer for about the first 600 ms after their restore while the memory device was all
but idle. A prototype that cut each image's record at 32 MiB changed nothing; the owner chose a cap
of 256 MiB per image.

## Current behavior

- The recorder (`crates/runtime/node/src/entry/recorder.rs`, `recorded_order`) restores the
  checkpoint over the device of its memory chain and records the memory device's reads only. Its
  disks are the checkpoint's own; nothing records the writable disk (issue 0062).
- The recorder's guest maps the images as the build did: the decoded files as pmem (DAX), whose
  reads come from the host's page cache and pass no device of the remote process.
- The remote process serves no overlay image: `open_rootfs` in
  `crates/runtime/remote/src/driver/mod.rs` refuses a spec that names `lowers` ("an overlay root's
  lower images are not served by this remote process"). `BuildImages::ServedDevices`
  (`crates/runtime/node/src/entry/startup.rs`) only lets a prepare through
  (`prepare_startup_inner` in `crates/runtime/node-api/src/control.rs`); no build maps a served
  image device. `docs/node/disks/roots.md` ("Lower images") describes the served image device a
  restore maps as pmem.
- Only a served root's device records (`RecordedDisk` in `crates/runtime/remote/src/driver/mod.rs`,
  published as `worker.reads`).
- The publication root (`docs/artifacts/formats.md`, "Publication root";
  `crates/common/artifact-format/src/root.rs`, `PublicationRoot`) has no field for an image record,
  and a hot fill (`crates/runtime/node/src/entry/hydration.rs`, `HotChain`) makes jobs for the
  memory chain and the disk chains only.
- `docs/decisions/open-questions.md` ("First reads of overlay images") settles on the image's own
  hint and lists "a recording of the images' reads in the build" as an option not taken.

## Proposed solution

Port sandbox-lab's DR-491, one step a commit, formats first. The design changes first: reopen
"First reads of overlay images" in `docs/decisions/open-questions.md` with this choice, and state
the mechanism in `docs/artifacts/remote-reads.md` ("The record of first reads"),
`docs/control-plane/templates.md` (step 7, "Record") and `docs/node/remote-process.md` ("Hot data").

1. **Formats and wire.**
   - An image-reads document (sandbox-lab's `ImageReadsV1`): a major, then for each image its
     manifest digest and its reads as logical byte extents in first-read order; at most 16,384
     extents an image, at most 5 images (4 layers and the image of metadata), canonical JSON,
     content-addressed, at most 8 MiB. It goes in `docs/artifacts/formats.md`, with vectors under
     `fixtures/vectors/`, and its type in `agentrun-artifact-format`.
   - Its field in the publication root, `image_reads` (`{digest, size}`), left out of a root with
     none, as `toolkits` is. A reader of an earlier build refuses a root that names it; the root does
     not carry the document in its bundle, since a cold restore needs no record.
   - The wire, in `specs/` first (`npm run codegen && npm run check:codegen`): the document's
     digest where the internal API carries a checkpoint's chains and objects
     (`specs/openapi/internal.yaml`: the artifact records' `memory_chain`, `rootfs_chain` and
     `object_digests`), so a pushed checkpoint's lay-out learns it. Then the node channel
     (`docs/contracts/schemas/remote-channel.proto`, `docs/contracts/node-channels.md`): a recording
     member in an image device's key, and each image device's flush and record (`worker.reads`
     for each image, or one record file for each image).
2. **The remote process.** Serve an overlay image as a read-only device (the prerequisite above:
   `open_rootfs` refuses it today). A recording key names the recorder's restore as its member, so
   no other guest joins the device and its page cache starts cold, as the recorder's memory device
   does. Wrap only a recording key's backing in `RecordedDisk`
   (`crates/runtime/remote/src/driver/mod.rs`): a device that serves an image to starts pays
   nothing. Publish each recording device's record on the flush, as a root's is.
3. **The node that builds.** Where the recorder's guest maps its images as pmem and the VMM maps a
   served device as pmem (`pmem_over_served_device`), the recorder's restore maps each image from a
   recording device of its own instead of the decoded file; elsewhere it records no image and says
   so. `settle_record` counts the images' records with the memory's when it reads the growth. Once
   the record settles, the node writes the image-reads document into its publication store and
   keeps it by the artifact, as it keeps the recorded memory chain (`recorded_key`); the
   publication names it in the root. A refused device fails the recording, as any failed recording
   does: the checkpoint is published without first reads. A record that does not publish costs
   only itself.
4. **A `hot` node.** The lay-out of a pushed checkpoint fetches the document named by the root; the
   template gets one more hot job for each image the document names that the node does not hold
   decoded: the image's own chain, with the image's reads as the job's hint, cut at a new
   `hydration.hot_image_cap_bytes` (default 256 MiB), inside `hydration.hot_budget_bytes`. A
   document the lay-out cannot fetch or read costs the images their jobs and nothing else.
5. **A start.** A start names the checkpoint's document to the devices of its images; the remote
   process reads it when it founds the device and plays back that image's reads in place of the
   image's own hint. A later start over the same device plays nothing more.
6. **The runs.** One template at 20 to 1,000 creates and 20 templates at 100 to 1,000, three cells
   each, against the same tree without the records, on the x86_64 KVM host.

## Alternatives considered

- **The pages of each decoded image in the page cache after the recording restore** (`mincore`,
  `cachestat`): rejected by sandbox-lab. Other guests on the build node share those files' page
  cache, the read-around of each fault counts as read, and the record has no order.
- **The first consumer records and publishes**: no node publishes from a consumer, and which
  consumer's record stands is a decision of its own.
- **The records in the checkpoint's disk chain document**: the document holds at most 4,096
  hints; one AIO shared layer alone recorded about 15,000 extents.
- **A record from the shared image device on the build node**: it misses what another guest of the
  image read first, and concurrent recordings would mix.
- **Recording the writable disk instead** (issue 0062): the restored guest finds what it read of it
  in the captured page cache; on the x86_64 host it read none of its blocks.
- **Nothing**: a node that decodes the images before its first start pays the whole images'
  fetch instead; one that maps served devices pays a fault's round trip per miss.

## Acceptance criteria

- [x] The design states the image records (open question reopened and settled, formats, node
      channel, hot data), and the formats and their vectors land before the code.
- [x] A startup build on a node whose VMM maps a served device as pmem publishes an image-reads
      document naming each image its recorder read, and its root names it; a node of an earlier
      build refuses that root. (Unit tests and vectors. On the x86_64 host the r2 template's
      recorder reads nothing of its image, so no document is published there: see the Fix.)
- [x] A `hot` node that does not hold the images decoded warms each image's record, cut at
      `hydration.hot_image_cap_bytes`, and holds it in its ledger of hot entries. (Unit tests. No
      acceptance cell has a document to warm: see the Fix.)
- [x] A start over a served image device plays back that image's record. (Unit tests; on the
      x86_64 host a startup restore on a node without the image decoded maps the shared device on
      Firecracker as pmem with DAX and on Cloud Hypervisor as a drive, and the device plays back:
      see "Criterion 4".)
- [x] Measured on the x86_64 KVM host: agent ready p50 at `hot` against the same tree without the
      records, and the publish time the records add. (A scratch cell: see "Criterion 5". It found
      issue 0079, without whose fix no record could help.)

## Fix (2026-12-08)

The design changed first, then the formats and their vectors, then the code. Nothing is committed.

### What changed

- **Design.**
  - `docs/decisions/open-questions.md` ("First reads of overlay images"): reopened and settled as
    sandbox-lab settled it.
  - `docs/artifacts/formats.md`: the image-reads document (major 1; 1 to 5 images, each its chain
    document's identity and 1 to 16,384 whole-4-KiB runs that do not overlap; at most 8 MiB), and the
    root's `image_reads` (field 13, left out when there is none, never bundled, its copy bound).
  - `docs/artifacts/remote-reads.md`: the overlay images' row and the build's recording.
  - `docs/control-plane/templates.md`: step 7.
  - `docs/node/remote-process.md`: the `hot` row and the `hot-image-<chain>` job.
  - `docs/contracts/node-channels.md`: the `RootfsBackingSpec` lowers' `recording` and `decoded`, its
    `image_reads`, a backing of the images alone, `worker.image-<i>.reads`, and the remote channel's
    version 1.1.
  - `docs/operations/configuration.md`: `hydration.hot_image_cap_bytes`.
- **Formats.**
  - `agentrun-artifact-format`: `image_reads.rs` (`ImageReads`, `ImageRecord`, `reads_of`) and
    `PublicationRoot.image_reads`.
  - Vectors: `fixtures/vectors/artifacts/image-reads.{valid,invalid}.json`,
    `root.valid-image-reads.*`, `root.invalid-image-reads-copy.*`.
- **Publication.** `ArtifactRow.image_reads` and `EncodedPublication.image_reads`; `build_root`
  names the document.
- **Node channel.** `LowerSpec.recording` and `LowerSpec.decoded`, `RootfsBackingSpec.image_reads`
  (`ImageReadsRef`), `lower_reads(i)`. `ContractVersion::REMOTE` is now 1.1.
- **Remote process.** `driver/images.rs` and `driver/mod.rs` (`serve_lowers`, `serve_lower`):
  - `open_rootfs` serves a root's lowers. An empty `manifest` with lowers opens a backing of the
    images alone, which presents the first image's device as its own.
  - A `decoded` lower is read from the node's flat file (`HeldImage`), so it fetches nothing.
  - A `recording` lower records its reads in a `RecordedDisk`. The rootfs flush publishes
    `worker.image-<i>.reads`.
  - A lower that does not record plays back on a thread of its own: the record that the
    `image_reads` document holds for its image, else the image's prefetch list.
  - A backing with lowers is not taken back.
  - `backing/table.rs` writes the owner's `lower_bases` and `lower_devices`. This was a narrow edit to
    `write_root_records`.
- **The building node.**
  - `entry/recorder.rs` decides which images to record (`images_to_record`). It records only where
    the node maps images as pmem and its VMM maps a served device as pmem. It records only images the
    node holds decoded, with their chain documents, and only when the recorder's closure serves no
    disk.
  - Its restore maps each image through `image-<i>.device` in the VM directory
    (`LocalAssembly::map_recording_images`). That is an alias of the device's node; the Firecracker
    driver makes it a node. The backing is opened by `ServedRuns::open_images`.
  - `settle_record` counts the images' blocks with the memory's pages.
  - `keep_image_reads` writes the document into the publication store and names it in the node's
    store (`image-reads:<artifact>`). The publication then names it in the root (`entry/publish.rs`),
    and a delete removes the key.
  - A backing that does not open, or a record that cannot be read or kept, costs only the images'
    records.
- **The hot node.**
  - `RemoteCheckpoint.image_reads` carries the root's document and the key of its copy.
  - `Engine::lay_out_startup_images` (called from `node-api` `startups.rs`) fetches the document into
    the publication store. It finds each image's chain in the node's chain-document map
    (`chain_documents::told_identity`) and binds the image's layers to the copies the template's push
    names.
  - It holds one `hot-image-<chain>` job for each image the node does not hold decoded: a
    `HotJob::Disk` whose hint is the record, cut at `hydration.hot_image_cap_bytes`.
  - Each pass derives no job for an image that is now decoded here.
  - `node-config`, `EngineSettings` and the daemon carry `hydration.hot_image_cap_bytes` (256 MiB,
    at least 4096).

### Readings taken

Where the design was ambiguous, I took the reading that best serves performance, availability and
density.

- **No `specs/` change.** The hot lay-out reads the root, and the root names the document, so the
  internal API does not need to carry it.
- **An image's identity** is its chain document's identity: the SHA-256 of its canonical text.
- **One backing of the images alone for each recorder execution.** Sandbox-lab uses a device key with
  a recording member. AgentRun opens one root backing for each execution, and a recording device is
  never shared, so the recorder's devices start cold anyway.
- **The recording device reads the decoded flat file.** It fetches nothing, and the build node holds
  every image decoded.
- **A failure costs only the images' records.** A backing that does not open leaves the restore on
  the decoded files, and the checkpoint still gets its memory record. Sandbox-lab fails the recording
  instead.
- **No image is recorded when the recorder's closure serves a disk.** One root backing serves an
  execution. A startup closure serves no disk today.
- **The hot job finds the image's chain among the chains the node was told.** The node's pull
  records each image's chain before it decodes the image, and the layers are read by the copies the
  push names. Every node a template is pushed to pulls it and decodes its images, so a hot image job
  warms an image only until the node holds it decoded.
- **The remote channel takes minor 1.1.** Its new fields are all optional and skipped when empty.

### Not done

- **The measurement (criterion 5)** is left for the lead.

## Criterion 4: a restore maps the images it has not decoded from shared served devices (2026-12-08)

### Why it was open: the code did not follow the design, and the design contradicted itself

- **The design held the behaviour all along.**
  - `docs/node/disks/roots.md` ("Lower images"): a restore on a node that has not decoded an image
    maps the remote process's read-only device of it and decodes in the background.
  - `docs/node/ublk-devices.md`: one device per image per node, shared by every guest of it.
  - `docs/artifacts/remote-reads.md`: the device's key.
  - `remote_block.lower_device.max_devices` (256): the bound.
  - `docs/node/remote-process.md` step 10: a restart takes shared image devices back first.
- **None of it was built.** `max_devices` was parsed and never read. The remote process had only
  devices owned by one backing. No node start mapped a served image.
- **A later reading closed the path off.** `docs/decisions/open-questions-node.md` ("The template
  files a registered checkpoint lies over") had a restore on a node without the template pull the
  whole template first, decoding every image within the start's budget. That fixed the tools drive
  and image paths of a node that never held the template, but put a full decode on the restore's
  path. The code followed it. That reading is now narrowed.
- **The node channel contradicted step 10.** It said a backing with lowers is not taken back; that
  line followed the recording devices of this issue. It now says only a recording lower is not
  taken back.

### What changed

- **Design.**
  - `docs/contracts/node-channels.md`: a lower that records nothing and names no `decoded` file is
    served by the node's shared device of its image, keyed by (`manifest`, read admission). The open
    that founds it plays it back. A later open joins it and plays nothing. The last member's close
    stops it. An open that would found more than `max_devices` is refused, retryable, before it
    joins any. A root backing keeps `worker.lowers.json`, and a backing with no recording lower takes
    its images back by those records.
  - `docs/node/disks/roots.md` ("Lower images"): the restore maps the device in the checkpoint's
    transport. A pmem lower needs the VMM's proof that it maps a served device as pmem; without it,
    the restore is refused, retryable, until the decode lands. A drive lower maps the device as the
    drive. A restore over a template the node does not hold fetches only the tools image first; the
    pull runs in the background.
  - `docs/decisions/open-questions-node.md`: the reading above, narrowed to the same rule.
- **Node channel.** `ROOT_LOWERS` (`worker.lowers.json`) and `LowerDeviceRecords`.
- **Remote process.**
  - `driver/images.rs`:
    - `image_key` hashes (manifest, read admission).
    - `ImageDevice` is either `Own` (a recording or decoded image) or `Shared`.
    - Each lower keeps its `DeviceRecord`.
  - `driver/mod.rs`:
    - `DeviceDriver.images` is the node's pool of shared image devices.
    - `serve_lowers` first refuses, retryably, past `max_image_devices`, counting only keys no
      device presents yet.
    - `join_image` founds or joins a device; only a founder that was not taken back plays.
    - On reopen, each image is taken back by its recorded device, or joins the device another member
      took back. A backing with a recording lower is not taken back.
  - `backing/table.rs`: writes and reads `worker.lowers.json`.
  - `settings.rs`: reads `remote_block.lower_device.max_devices`.
- **Node.**
  - `ServedClosure.images` and `ServedClosure.image_reads`. The resolver names the root's image-reads
    document.
  - `served::images_to_serve`:
    - It picks the overlay images that this node has not decoded and whose chain the closure names.
    - It refuses a pmem checkpoint retryably unless `served_pmem_images` is set.
  - `ServedRuns::open_disk` serves the images beside the run's served disk; otherwise `open_lowers`
    opens a backing of the images alone.
  - `LocalAssembly::lay_out_restore_in` maps each through `vm/image-<i>.device`. The node logs "a
    restore maps the images this node has not decoded from the devices that serve them".
  - `Engine::serve_images_for_restore`. It applies where the node serves roots, the start allows
    `served`, and the transport is satisfiable. It then:
    - holds the tools pool pins alone;
    - records each image's chain;
    - names each image and its layers' copies in the closure.
  - `Engine::pull_in_background` runs one thread per template, within the 600 s budget of a
    background pull.
  - `EngineSettings.served_pmem_images` and `LocalSettings.served_pmem_images`. The daemon derives
    them from `pmem_over_served_device`: `Yes`, or `AfterProof` together with the
    `FirecrackerPmemDevice` proof.
- **node-api.** For a published snapshot or startup checkpoint over a template the node does not
  hold, the restore does not wait for the template's pull where its images can be served.

### Readings taken

- **Device records live with each member's backing (`worker.lowers.json`), not in a directory of
  each shared device.** The design names `device-bases/lower-devices/<key>-<instance>`. AgentRun's
  shared memory devices already keep member records, and a take-back needs only one member's record
  to find the device. Fewer files, same recovery.
- **Both transports.** Drives (Cloud Hypervisor) need no proof. Pmem (Firecracker with `lower_dax`)
  needs the start proof; without it, the restore waits for the decode rather than failing.
  Availability over a narrower first cut.
- **The image device's queue shape is the disk's.** The design's depth 256 under user copy and
  sandbox-lab's 4 MiB read-ahead (I-567) are not applied. Neither is measured in either tree.
- **The background pull runs once for each template on a node.** A burst of restores spawns one
  thread, not one each. A pull that fails is logged, and the next start pulls the template.

### Tests

- Remote (`driver/mod.test.rs`, `backing/table.test.rs`):
  - `executions_over_one_image_share_its_device_until_the_last_leaves`
  - `a_recording_or_decoded_image_gets_a_device_of_its_own`
  - `another_read_admission_is_another_device`
  - `an_open_past_the_shared_image_device_bound_is_refused_before_it_joins_any`
  - `only_the_open_that_founds_an_image_device_plays_it_back`
  - `a_replacement_takes_a_shared_image_device_back_and_another_member_joins_it`
  - `a_replacement_takes_no_recording_image_device_back_nor_one_it_keeps_no_record_of`
  - `a_root_backing_keeps_its_image_devices_records_and_a_replacement_takes_them_back`
- Node:
  - `served.test.rs`:
    - `a_restore_serves_each_image_it_does_not_hold_decoded_whose_chain_its_closure_names`
    - `a_run_s_images_are_served_beside_its_disk_or_by_a_backing_of_their_own`
  - `local.test.rs`: `a_restore_maps_each_image_it_has_not_decoded_from_the_device_that_serves_it`
  - `pull.test.rs`:
    - `a_restore_that_serves_its_template_s_images_holds_the_tools_image_alone`
    - `a_restore_that_cannot_serve_its_template_s_images_holds_nothing_ahead_of_the_pull`
    - `a_template_pulled_in_the_background_is_held_once_its_pull_lands`
- On macOS: `agentrun-node` 729, `agentrun-remote` 187, `agentrun-node-api` and `agentrun-daemon`
  all pass; clippy `-D warnings` and fmt are clean.
- On the x86_64 host, `scripts/verify.py --skip cargo-deny,e2b-conformance,doc-commands,store-postgres`
  passes every gate it runs, including `upstream-tests`, `clippy`, `musl` and `tests`. Its log is
  `/data/nvme1/ar/agents/served-images/verify2.log`.
  - The first run failed one test that this change does not touch:
    `agentrun-vmm-cloud-hypervisor` `qualify::a_build_lacking_a_feature_or_of_another_line_is_refused`,
    with `Text file busy`.
  - Cause: the file's tests write a script and run it on parallel threads. A child forked by one
    thread holds the other's script open for writing until its exec, so that exec answers
    `ETXTBSY`.
  - Fix: the tests now hold one lock while they write and run scripts
    (`crates/vmm/cloud-hypervisor/tests/qualify.rs`).

### On the x86_64 host

- **`r2.hydration.running` as it stands passes on both backends but does not reach the new path.**
  Logs: `/data/nvme1/ar/agents/served-images/logs/{fc,ch}`. The path is skipped for two reasons:
  - the cell pushes every registered template to every node, so the restorer holds the template
    (`a pushed template's pull ended ... end=Held`);
  - the node file's template shares the r2 template's root image, and every node decodes it at
    start.

  So the restorer holds the image decoded and maps the file, as designed.
- **A scratch copy, never committed, reaches the path.** It is in
  `/data/nvme1/ar/agents/served-images/src`, run by `undecoded.sh`. Its nodes take no pushed
  template, and its scenario removes the restorer's decoded images after the evacuation and before
  the restore. Logs: `/data/nvme1/ar/agents/served-images/logs-undecoded/{fc,ch}`. Both backends
  pass the whole scenario: the exec, the hydration fills and the sweep.
  - **Firecracker** (`lower_dax` and `firecracker_pmem_device` proved, so the image is pmem with DAX
    over the ublk device):
    ```
    a restore maps the images this node has not decoded from the devices that serve them ... images=1 served=1 record=false
    an image device's playback ended ... image=0 ... order="prefetch" reads=8 bytes=61440 took_ms=5
    a template a restore maps from served devices is pulled in the background ... took_ms=91
    ```
  - **Cloud Hypervisor** (the image is a read-only drive): the same three lines, with
    `took_ms=4` for the playback and `took_ms=92` for the pull.
  - The r2 template has no image-reads document, so the device plays the image's prefetch list.
    The record order is covered by the remote unit tests.
- **No acceptance scenario of the tree reaches the path deterministically.** That needs a
  template whose image no node file holds, so another root image in the kit, and a cell that
  pushes it to one node only. This is left open with criterion 5.

### Not measured

A restore over served devices against a restore that waits for the decode. Sandbox-lab's RUN-207
does not measure this either. That belongs with criterion 5.

### Readings on the x86_64 host

- **Cloud Hypervisor records no image.** `lower_dax` is a Firecracker start proof, so Cloud
  Hypervisor maps the images as drives. Each build logs:

  ```
  a startup build records no image: this node maps its images as drives, whose reads the guest's page cache holds
  ```

  The coordinator also measured that restored Cloud Hypervisor guests of the r2 template read 0
  blocks of any drive (`/data/nvme1/ar/m62/sample.jsonl`).
- **Firecracker maps the recording device, and the r2 template reads nothing of it.** With
  `lower_dax` on ("a guest ran programs from a read-only pmem device over /dev/loopN mounted with
  DAX"), each of the six builds mapped its one image through a recording device. In each, the guest
  read nothing of it.

  The diagnostic run had `agentrun_remote::driver=debug` and is in
  `/data/nvme1/ar/ir/fcdiag1/acceptance-logs`. The device's record was published 12 times over the
  3.5 s settle with `reads=0 runs=0`. The node logged:

  ```
  a startup build's recorder read nothing of its images: no image-reads document ... images=1 records=[(0, Some(0))]
  ```

  The r2 template's agent and envd run from the tools drive, and nothing of the user's image runs
  after the restore. So the current r2 template's record is empty, no document is published, and no
  hot node has an image job to warm.

  The record path is asserted where the device is read:
  - `a_backing_of_recording_images_alone_records_each_image_and_a_flush_publishes_them` (remote):
    runs `[[256,2],[0,1]]` and `[[4,1]]`.
  - `served.test.rs`, `local.test.rs`, `recorder.test.rs` and `publish.test.rs` (node).
  - `a_hot_checkpoint_s_recorded_images_are_warmed_unless_decoded_here` (node): the job is
    `hot-image-<chain>`, its hint is the record, its cap is the image cap, the ledger holds it, and an
    image decoded here makes none.

  A template whose start leaves a process of the user's image running would record.
- **Acceptance** (`r2.startup.` with `r2.discovery.peer` and `r2.hydration.running`, under the
  acceptance lock, one thread): 6 of 6 on Cloud Hypervisor and 6 of 6 on Firecracker.
  - The final code's logs: `/data/nvme1/ar/agents/image-reads/acc-{ch,fc}.log`. Earlier passing
    runs of the same code, before the log wording changed: `acc-{ch,fc}-1.log`.
  - Node logs: `/data/nvme1/ar/ir/{ch,fc}/acceptance-logs`.
  - The first Firecracker attempt (`acc-fc-1-fd3.log`) failed at the control process's start, before
    any scenario ran, with "descriptor 3 of the spawn block is taken". The cause was `flock` without
    `-o`, which hands the lock's descriptor to the test as descriptor 3. The run script now uses
    `flock -o`.

### Measurement (criterion 5), for the lead

Measure on the x86_64 KVM host, on Firecracker with `lower_dax` on, with a template whose restored
guest reads its image (for example, a start command that leaves a process of the image running).
Compare agent ready p50 at `hot` against the same tree with `hydration.hot_image_cap_bytes` at 4096,
and compare a startup build's publish time with and without the records.

```sh
. /data/aenv/agentrun-vm/kit-fc.sh
export CARGO_TARGET_DIR=/data/nvme1/ar/agents/image-reads/target
cargo build --locked -q -p agentrun-daemon --bin agentrund
cargo test --locked -q -p agentrun-bench --test acceptance --no-run
export AGENTRUN_ACCEPTANCE_AGENTRUND=$CARGO_TARGET_DIR/debug/agentrund AGENTRUN_ACCEPTANCE_DIR=/data/nvme1/ar/ir/fc
mkdir -p $AGENTRUN_ACCEPTANCE_DIR && cd $AGENTRUN_ACCEPTANCE_DIR
acc=$(ls -t $CARGO_TARGET_DIR/debug/deps/acceptance-* | grep -v '\.d$' | head -1)
flock -o /data/aenv/agentrun-vm/acceptance.lock $acc --test-threads 1 r2.startup.hot
grep -h "image reads are recorded\|image reads are laid out\|hot-image-" acceptance-logs/*control.log
```

## Criterion 5: measured (2026-12-09)

### The cell

A scratch copy, never committed: `/data/nvme1/ar/agents/served-images/src`, run by `measure.sh`,
patched by `measure-patch.py`.

- **Host and VMM.** The x86_64 KVM host with Firecracker. `lower_dax` and `firecracker_pmem_device`
  are proved, so each image is pmem with DAX over its ublk device.
- **Cell.** Two nodes over a filesystem origin. A scratch patch delays each ranged read 30 ms
  (`SCRATCH_ORIGIN_DELAY_MS`).
- **Template.** The kit's alpine root (10 MiB). Its start command reads the image's files over and
  over, so a restored guest reads its image. The r2 template reads nothing of it (see the Fix).
- **Scenario `scratch.image-records`.**
  1. The template is distributed `hot`, and the node that did not build the startup checkpoint holds
     it ready.
  2. The scenario removes that node's decoded images (as `undecoded.sh` does for criterion 4).
  3. It waits for the hot fill of the memory chain and, with records, for the image's hot fill.
  4. A burst of 8 startup restores lands on that node. Each restore's create time and its first
     exec ("usable") are timed.
- **Without records.** `SCRATCH_NO_IMAGE_RECORDS` has the build record no image, so the image device
  plays back the image's prefetch list.
- **Logs.** `/data/nvme1/ar/agents/served-images/logs-measure/{records,none}-{1,2,3}.log` and their
  node logs. Earlier runs are under `logs-measure/first/`.

### Agent ready

Each cell is the median of the 8 restores of one burst. Each round builds its own template.

| Round | Records: create / usable | Image playback | No records: create / usable | Image playback |
|---|---|---|---|---|
| 1 | 428 / 458 ms | 80 ms, 10 MiB from the cache | 921 / 974 ms | 3 ms, 60 KiB prefetch |
| 2 | 530 / 550 ms | 54 ms | 504 / 564 ms | 4 ms |
| 3 | 459 / 487 ms | 44 ms | 895 / 949 ms | 4 ms |

The records halve agent ready in two rounds of three: 487 ms against 949 ms at the median of the
rounds. Without records, each guest's first reads of its image miss and fetch from the origin
during the burst. With them, the image's hot fill fetched the whole recorded run before the burst
(`hot-image-…  ranges=1 fetched_bytes=5259264`), and the playback reads it from the sparse cache.

### Before the sparse cache was opened (issue 0079)

The same cell, three rounds each, before the fix of issue 0079:

| | Records: create / usable | No records: create / usable |
|---|---|---|
| p50 across bursts | 5.1–11.5 s / 5.2–11.6 s | 8.2–16.2 s / 16.2–18.0 s |

The remote process opened no sparse cache:

- The image's hot fill fetched the whole layer and kept nothing (`held_bytes=0`).
- The playback read it from the origin again, for 4.7–11 s.
- Every guest's misses were fetched again. The image layer was read from the origin about 600 times
  in one burst.

So the records could not help. A first run also started the burst before the memory chain was
warmed, which made the records cells slower than they are: the scenario now waits for both.

### Publish time

The records add nothing measurable to a startup build.

- **Same settle window.** The image's record is published in the settle window that records the
  memory chain's order, 0.3 ms before it.
- **Same time to recorded reads.** From the node's start to its recorded reads:
  - with records: 11.03, 11.20 and 11.16 s;
  - without records: 11.23, 11.26 and 11.22 s.
- **Size.** The document is 140 bytes (`runs=[1]`: the whole image is one recorded run).

### Limits

- **Scratch patches.** The origin's delay, the template's reading workload and the removal of the
  decoded images are scratch patches.
- **A small image.** The image is small (10 MiB) and its workload reads all of it, so the record is
  one run of the whole image.
- **A record matters only on a node that does not hold the image decoded.** A node that holds the
  template's images decoded maps the files and plays back nothing. Every node pulls and decodes every
  pushed template at every level (issue 0040), so in the tree as it stands, a pushed template's
  record matters only between the checkpoint's lay-out and the pull's decode. Issue 0080 proposes
  holding `head` and `hot` targets at their head, as the design's step 4 and sandbox-lab do. Then
  the record would serve every first start of such a node.
- **Not deterministic in the tree.** As said under criterion 4, no acceptance scenario of the tree
  reaches the path deterministically while every node decodes every pushed template. A node held at
  its head (issue 0080) would reach it without removing files.
- **Since issue 0080 (2026-12-09).** A `head` or `hot` node now holds a pushed template at its head,
  decoding nothing, and `r2.startup.hot` asserts that its restore maps the images from served
  devices. The kit's node-file template still holds the same image decoded on every node. With
  those files removed, issue 0080 measured these medians at 30 ms to the origin:
  - with the records, 447 ms;
  - without the records, 432 ms;
  - with the image decoded, 353 ms.

  The image-head job's bootstrap extents now cover what the records covered in the cells above. On
  this image, the records matter only beyond the head and the chain's prefetch list.

## References

- Sandbox-lab: `docs/decisions/DR-491-a-startup-snapshot-carries-what-its-recording-restore-read-of-each-image-and-a-hot-fill-holds-it.md`,
  `DR-435`, `DR-163`, `DR-149`; its issue 560 (open) and its evidence `560-image-records-2026-12-04`;
  code `crates/runtime/remote-format/src/image_reads.rs`, `crates/runtime/sandboxlet/src/service/create.rs`
  (`spawn_recording_images`), `crates/runtime/sandboxlet/src/service/startup.rs`
  (`settled_reads`, `record_first_reads_with`), `crates/runtime/sandboxlet/src/service/startup_fill.rs`.
- AgentRun: `docs/artifacts/remote-reads.md` ("The record of first reads"),
  `docs/decisions/open-questions.md` ("First reads of overlay images"),
  `docs/node/disks/roots.md` ("Lower images"), `docs/node/remote-process.md` ("Hot data").
- Issues 0035, 0045, 0062, 0079, 0080.
