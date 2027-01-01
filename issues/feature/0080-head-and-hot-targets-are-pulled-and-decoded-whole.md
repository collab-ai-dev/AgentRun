---
id: 80
title: "A template pushed at head or hot is pulled and decoded whole on every node: the levels hold what full holds, where sandbox-lab holds the head and the first reads"
type: feature
labels: [type/feature, area/node, area/control-plane, priority/p2]
status: closed
opened: 2026-12-09
closed: 2027-01-01
milestone: M8
resolution: "fixed in 784a6c80"
---

## Summary

A cell distributes every template it registers at `hot` (`docs/control-plane/templates.md`,
Distribution). The design gives each level its own holdings:

- `head` and `hot`: the head job (the bootstrap extents of each image's layers, an
  `overlay_metadata` image whole), plus the first reads of each startup checkpoint at `hot`;
- `disk` and `full`: the whole images (`docs/node/remote-process.md`, Fills and hydration, step 4).

The distribution owner of pushed templates (`crates/runtime/node-api/src/distribution.rs`, issue
0040) instead pulls every target ahead of its creates, at any level. A pull decodes the template's
disk chain and every image into the decoded store. So every node holds every pushed template's images
decoded, whatever the level asked: the bytes `full` would hold.

sandbox-lab chose the other way on measured evidence:

- DR-144 distributes a name at `head` and rejects `disk` or `full` as a default, "because the bytes of
  every template would then be on every node".
- DR-149 adds `hot`: the head and the first reads of each startup snapshot, within a budget.
- A node realizes (decodes) an image only once every object of its chain is complete on it.
- A start or a restore on a node that has not decoded an image maps the device that serves it.

## Motivation

Density. A node's decoded store holds every pushed template's images. In the sandbox-lab population
of 20 AIO templates, that is several GiB on every node of a cell, including nodes that never start
them. sandbox-lab holds about 100 KB of head per template, plus at most 64 MiB of first reads per
startup snapshot and 256 MiB per image record, within 10 GiB a node.

## Current behavior

- `EnginePuller::pull` runs `registered_pull` then `Engine::pull_for_restore` for every target. The
  pull decodes every image the template names, so a held target is held decoded.
- The hydration pass therefore derives no head job for a template target: "a template whose images
  are all decoded here makes no job" (the reading of issue 0040 in
  `docs/decisions/open-questions-node.md`, The distribution owner of pushed templates).
- A startup checkpoint's `hot-image-*` jobs live only between the push of the checkpoint and the
  pull's decode, so the image records of issue 0073 rarely matter.

## Proposed behavior

Hold a `head` or `hot` target without decoding it, where a restore can map its images instead:

1. **The distribution owner.** At `head` and `hot`, the pull records each image's chain document
   (the chains the node was told), holds the tools pool the template pins, and marks the target held
   at its head; it decodes nothing. At `disk` and `full` it pulls whole, as now. A level raised to
   `disk` or `full` makes the target wanted again.
2. **Where the head is not enough, pull whole.** These nodes keep today's whole pull:
   - a node whose restores cannot map served images: no remote disk plane, or a VMM that maps no
     served device as pmem where the node's images are pmem (`served_pmem_images`);
   - a template with no startup checkpoint of the node's class, whose creates boot: a boot needs the
     template's files.
3. **A restore on a head-held template** maps the images it has not decoded from the shared image
   devices, which issue 0073 built (`Engine::serve_images_for_restore`). It then pulls the template
   in the background, as now. sandbox-lab realizes a started template once its running hydration
   completes its objects; the background pull is AgentRun's equivalent.
4. **The hydration pass** derives a head or hot target's head job (design step 4). Each checkpoint's
   `hot-image-*` jobs then warm its records into the sparse cache until the node decodes the image.

## Alternatives considered

- **Keep the whole pull at every level.** It gives the fastest first start on every node, at the cost
  of every template's images on every node. sandbox-lab rejected that as a default. AgentRun's own
  design gives `head` and `hot` only head and hot jobs.
- **Decode on a budget instead of by level.** More moving parts than the levels already in the design.

## Acceptance criteria

- [x] A node pushed a template at `head` or `hot`, which can map served images and holds a startup
      checkpoint of its class, holds no decoded image of the template until a create restores it.
      (Every `head` or `hot` target, by the reading taken below. Unit tests; on the x86_64 host
      every pull at `hot` holds the head and decodes nothing: see "Verification".)
- [x] A restore there maps the images from shared devices and plays back the checkpoint's image
      records; its first-start latency is measured against a decoded node at 30 ms to the origin.
      (See "Verification".)
- [x] `disk` and `full` targets, and the cases of step 2, still pull whole ahead of their creates.
      (A target the head hold refuses is pulled whole. A template with no checkpoint of the node's
      class is held at its head, and its boots pull it whole: see "Readings taken".)
- [x] `r2.startup.distributed` and the hydration scenarios are updated to the new holdings.

## Fix (2026-12-09)

### What changed

- **The head hold.** `Engine::hold_template_head` (`crates/runtime/node/src/entry/pull.rs`) holds a
  registered template at its head. It does three things and decodes nothing:
  - it tells the node each image's chain;
  - it holds the tools files the template pins;
  - it writes a `TemplateHeadRecord` in `template-heads/`, beside `templates/`
    (`crates/runtime/node/src/subsystems/local.rs`). The record carries the template, the images'
    assembly digests, the manifest digest its reads go under, and the copies its push names.

  The record lies apart from the templates held whole, so no start resolves it:
  - A restore keeps its path. `serve_images_for_restore` maps the images from served devices and
    pulls the template whole in the background.
  - A boot keeps its path too: it pulls the template whole first.

  The hold answers false, holding nothing, where a restore would wait for the pull:
  - the node serves no roots;
  - its images are pmem and its VMM maps no served device as pmem;
  - the template names no image;
  - an image's origin is not the node's;
  - a layer has no copy the push names.

  Installing the template whole removes its head record. `let_go_template_heads` drops the records of
  templates a push no longer names.
- **The distribution owner** (`crates/runtime/node-api/src/distribution.rs`). A target at `head` or
  `hot` is held at its head; one at `disk` or `full`, or one the head hold refuses, is pulled whole.
  - *held* reads the head record for a `head` or `hot` target (a whole hold counts too) and the whole
    hold for the others. So a level raised to `disk` or `full` makes the target *wanted*, and it is
    pulled whole.
  - Each push lets go of the heads it no longer names.
  - A pull's end logs the target's level.
- **The hydration pass** (`crates/runtime/node/src/entry/hydration.rs`) derives an `image-head-<assembly>`
  job for each image of a template held at its head:
  - It skips an image that is decoded here, and one whose chain the node was not told.
  - The job reads the layers' bootstrap extents into the sparse cache. An `overlay_metadata` image is
    read whole.
  - A finished job counts as held for 15 minutes, as a startup checkpoint's head job does.
- **Holdings.**
  - The node reports a template held at its head from its head record. A reference the node also
    holds whole reports the whole record (`crates/runtime/node-api/src/facts/holdings.rs`).
  - `head` is now computed per image: an image counts where it is encoded, realized, carries its
    bootstrap inline, or its head job is held (`crates/runtime/node/src/entry/holding.rs`).
- **A race this exposed.** A startup checkpoint laid out before its template's chains are told
  counts the image records that name those chains as unknown, and made no `hot-image-*` job for
  them. `HeldStartup` now keeps those records. When a pushed template becomes held, the owner has
  `PushedStartups::relay_images` lay them out again (`Engine::relay_startup_images`), so the
  images' hot jobs appear.
- **Design pages.**
  - `docs/node/remote-process.md`: Pushed templates, "What a pull holds" and the level-change
    exception.
  - `docs/decisions/open-questions-node.md`: the reading of "a held target's jobs" is reversed.
  - `docs/control-plane/facts.md`: holdings name templates held at their head, and `head` is per image.
  - `docs/node/README.md`: `templates/` and `template-heads/` in the system directory.
- **The acceptance scenarios.**
  - `r2.startup.distributed` now waits for a pull at `level=Full` that ends held. The template's
    first registration pushes it `hot`, so the node first holds it at its head.
  - `r2.startup.hot` now asserts two things on the node that did not build the checkpoint: it holds
    the template at its head, and its startup restore maps the images from served devices and pulls
    the template in the background.

### Readings taken

- **Every `head` or `hot` target is held at its head, with or without a startup checkpoint of the
  node's class.** This departs from step 2 of the proposal, which pulled whole a template whose
  creates boot. A first registration pushes the name `hot` before any checkpoint exists, and nothing
  gives a whole hold back. Under the proposal, every node would hold every template whole from its
  registration on, and the head hold would almost never take effect.
  - The design's levels name the disk whole only at `disk` and `full`
    (`docs/control-plane/templates.md`, Distribution). sandbox-lab's DR-144 rejects those as a default
    for that reason.
  - A boot of a template held at its head therefore pulls it whole first, as a boot of a template no
    push names does. A template whose boots must not wait is distributed at `disk`.
- **The head record lies apart from the template records.** An entry in `templates/` would make every
  start path take an unrealized template as held. The separate directory keeps the boot and restore
  paths as they were.
- **A head job reads under the template's manifest digest and the copies its push names.** The design
  reads each image "under its own manifest digest". A template's images have no manifest of their
  own on the node, and the template's manifest is the one that names them.
- **`head` per image includes `realized`.** A decoded image holds its head. Without this, a template
  whose images a node-file template already decoded would never state its head.

### Tests

- Node (`cargo test -p agentrun-node`, 737 on macOS, 738 on Linux):
  - `a_template_held_at_its_head_holds_its_record_tools_and_chains_and_decodes_nothing`
  - `a_template_whose_images_a_restore_cannot_serve_is_not_held_at_its_head`
  - `a_template_held_at_its_head_warms_each_image_s_head_and_states_it_held`
  - `image_records_laid_out_before_the_template_s_chains_are_told_are_laid_out_again`
- Node API (`cargo test -p agentrun-node-api`, 118):
  - `a_head_or_hot_target_is_held_at_its_head_and_a_disk_or_full_one_whole`
  - `a_push_lets_go_of_the_heads_of_templates_it_no_longer_names`
  - `a_template_held_at_its_head_is_stated_and_one_held_whole_states_its_own_record`
- The daemon, remote and remote-reads suites pass unchanged.
- Workspace clippy and the static gates of `scripts/verify.py` pass.

### Verification on the x86_64 host (2026-12-09)

- **Unit tests.** On Linux: `agentrun-node` 738, plus `agentrun-node-api`, `agentrun-daemon`,
  `agentrun-remote` and `agentrun-remote-reads`. All pass.
- **Scenarios.** `r2.startup.*` (6), `r2.hydration.running` and `r2.discovery.peer`, with Firecracker
  and with Cloud Hypervisor. Both backends pass 6 of 6. On each backend the nodes' logs show:
  - 11 pulls at `level=Hot`, each held at its head in 60 to 71 ms, with nothing decoded;
  - 2 pulls at `level=Full`, pulled whole;
  - 3 startup restores that map the template's images from served devices and pull the template
    in the background.

  `r2.startup.hot` was run again with its new assertions, and passes on both backends.
- **A limit of the cells.** The kit's node-file template holds the same r2 root image decoded on every
  node. So a cell's nodes hold the image decoded whatever the push does, and no image-head job runs
  there. The measurement below removes those files.
- **Latency.** A scratch cell on Firecracker, never committed:
  - the origin answers each ranged read 30 ms late;
  - the template's application reads its image's files in a loop;
  - the node that did not build the checkpoint holds the template at its head, then has its decoded
    image files removed;
  - after 15 s, a burst of 8 startup restores runs there.

  Agent usable p50, three cells each:

  | The node | p50 usable (ms) | Median |
  |---|---|---|
  | At its head, with the checkpoint's image records | 473, 441, 447 | 447 |
  | At its head, without image records | 435, 432, 402 | 432 |
  | Holding the image decoded | 351, 362, 353 | 353 |

  - On the head-held nodes every restore logs `served=1`.
  - The image-head job warmed the image's 31 KB of bootstrap extents into the sparse cache.
  - Without records, the device read its chain's prefetch list: 8 reads, 60 KB, 36 ms.
  - With records, it played back the whole 10 MiB image in 71 ms.

  A node held at its head starts within about 90 ms of a decoded node.
  - Most of that is the head job's work. Issue 0073's cells, which had no head job, measured 886 ms
    without records.
  - On this image the records add nothing: the head and the prefetch list already cover the first
    reads. They would add something for an image whose first reads reach beyond both.
- **A cause found in an earlier run of the same cell.** In that run the records cells started their
  burst right after their last hot fill, and gave p50 655 to 715 ms.
  - While starts are hot, the hydration pass waits 250 ms from the last pass's beginning. So the
    running chain's memory fill started about 200 ms late.
  - The memory device's recorded prefault, which the restore waits on, then read from the origin:
    512 ms against 195 ms.
  - This is the design's pass spacing, not a fault of the head hold. The cells above settle alike
    in both modes.

## Notes

Prerequisites: the sparse chunk cache (issue 0079) and restores over shared image devices (issue
0073, criterion 4). Measured on the x86_64 host with Firecracker, a burst of 8 restores over served
images of a 10 MiB alpine root, origin 30 ms away, with the cache: usable 452 ms at the median with
the checkpoint's image records, 886 ms without them. A node holding the image decoded took 890 ms in
an earlier cell.
