---
id: 52
title: "No restore maps a remote part: the planner's part rows, the part's descriptor and the fill of a part are not built"
type: feature
labels: [type/feature, area/node, area/remote, priority/p2]
status: closed
opened: 2026-12-07
closed: 2026-12-07
resolution: fixed in cfc1a15, e2fad64 and ec918bf
milestone: M3
---

## Summary

`docs/node/memory/README.md` ("Sources of a restore") plans a checkpoint whose chain's newest generations are a **remote
part**: they come from a part device of the remote process, over a base the node maps with no device (its own base, a
flat memory image of the older generations, or a pushed template's device). `docs/node/memory/layers.md` ("Parts",
"Filled parts") gives the part a descriptor in the chain, has a pause copy the pages a merge needs from the device, and has
the settling loop fill a part worth a copy, so a later restore maps the copy with no device. The remote process serves
part devices, and the node's part store and its restore over a filled part exist, but no node code makes a part. So every
restore over a device takes the whole chain's device, and the settling loop has nothing to fill. Split from issue 0026,
whose criteria are met but for this.

## Current behavior

- **The remote process** serves a part device: `crates/runtime/remote/src/driver/mod.rs` keys a device by its part
  (`shared::device_key`), windows the chain to the part's generations, and clips the prefault to the packed ranges
  (`driver/playback.rs`). `MemoryDeviceSpec` carries `part` and `base` (`crates/runtime/node-channel/src/records/backing.rs`).
- **The node** builds every `MemoryDeviceSpec` with `part: None` (`crates/runtime/node/src/subsystems/served.rs`,
  `crates/runtime/node/src/flat/catalog.rs`). No chain it lays out holds a descriptor with
  `part_kind = RemoteDescriptor` (`crates/runtime/cow/src/delta/header.rs`), though the memory writer's plan already
  seals a chain over one unplanned (`plan_memory` and `local_layers` in `crates/runtime/node/src/subsystems/local.rs`).
- **Filled parts** are built as far as the image of a prefix with the filled part of the newer generations
  (`build_part` in `crates/runtime/node/src/entry/flat_build.rs`, the part store in `crates/runtime/node/src/flat/parts.rs`,
  `LocalAssembly::stand_on_part`). The settling loop's choice of a part worth a copy is not, because no guest maps a part.

## Proposed solution

1. The planner's part rows: a chain holding a remote part over its own base, over a base the node holds no file of (an
   image or the device of the generations below the part), over a flat memory image of its oldest generations, and over
   a pushed template's device. Each offers the mapped source first, then the one over a device.
2. The part's descriptor in the VM's directory (`part.<chain>.<first>-<last>.m.cow`), the part's device node in the run
   directory (`memory.part.<i>.dev`), the lease of the part device and of its base device, and the run table that lends
   the VMM the device in the descriptor's place.
3. A pause over a part copies the pages its merge needs from the part's device; a publication stops at the part.
4. The settling loop's fill of a part worth a copy (one a running guest maps through its device, or one a paused guest's
   next resume would), over the part store and the flatten job that exist, with a retry after 5 minutes.

## Acceptance criteria

- [x] A restore of a checkpoint whose chain's newest generations are a remote part maps them from a part device over the
      base the node maps with no device, on each of the four rows.
- [x] A pause of a guest over a part seals a layer whose merge took its pages from the device, and a publication of it
      stops at the part.
- [x] The settling loop fills a part worth a copy, and the next restore of that chain maps the copy with no device.

## References

- `docs/node/memory/README.md` ("Sources of a restore")
- `docs/node/memory/layers.md` ("Files of a layered guest", "Parts", "Filled parts", "The memory device as a source")
- Issue 0026 (flat memory image build), issue 0025 (the catalog)

## Resolution

- `cfc1a15`: the engine and the remote process.
  - **The engine reads a part from its device** (`crates/runtime/cow/src/delta/packing.rs`,
    `crates/runtime/cow/src/engine/below.rs`). A `RemoteDescriptor` layer opens `memory.part.<i>.dev` beside the chain
    and reads each block at its packed offset: the maximal owned ranges holding data, laid one after another. A part
    with no device beside it is refused.
  - **A part over no base** (`crates/runtime/remote/src/driver/mod.rs`, `driver/shared.rs`). A part spec with no `base`
    also presents the generations below the part as the whole device of those generations (`below_key`). The member
    joins the two (`Paired`), and `PresentedMemoryDevice.base` names the device below.
- `e2fad64`: the node.
  - **Plan** (`crates/runtime/node/src/engine/mod.rs`).
    - A fetched closure whose oldest generations are an offered image here maps the image, then the filled copy, or the
      part device where no copy is held (`plan_flat_over`).
    - With no such image, a chain over a template pushed here maps the part device over the device of the template's
      generations (`template_part`).
    - A held chain over a part whose base was a device maps an image of exactly the generations below it
      (`plan_under_part`).
  - **Layout** (`crates/runtime/node/src/subsystems/local.rs`, `subsystems/backings.rs`, `subsystems/served.rs`). The run
    opens the part device and the device below it as one backing. It writes the descriptor again over the base the run
    stands it on and links the device as `memory.part.0.dev`, and the VMM is lent the device in the descriptor's place.
    A held chain over a part maps the filled copy where one is held, else the part's device over its own base, the image
    below, or the device below.
  - **Pause and publication.** The run plan seals over a part whenever its device is linked, copying the merge's pages
    from it. `encode_layers_over` (`crates/runtime/publication/src/memory.rs`) encodes only the layers above the part,
    and refuses a part that is not the parent's newest generations.
  - **Fill.** Each restore that maps a part from its device with no copy held tells the build the part's chain
    (`crates/runtime/node/src/restore/mod.rs`). The build fills the part over the image below, and the next restore maps
    the copy.
  - The readings are in `docs/decisions/open-questions-node.md` ("A remote part mapped from its device").
- `ec918bf`: the node-api and daemon test assemblies take the restore's planned memory.
- **Tests.**
  - `a_served_closure_over_an_image_of_its_older_generations_maps_the_newer_from_a_part_device` covers:
    - the image row;
    - the pause's merge from the device;
    - the publication's stop at the part;
    - a fork over its own base;
    - the fill, and the copy the next restores map.
  - `a_held_chain_over_a_part_on_a_device_maps_an_image_of_the_generations_below_it` covers the row over a base with no
    file.
  - `a_closure_over_a_template_pushed_here_asks_a_part_device_of_its_newer_generations` covers the template row's plan
    and request.
  - `layers_over_a_part_of_the_parent_s_newest_generations_stop_at_the_part` covers the publication.
  - Binding a device-bound base (the template row, or the device below a part with no image) needs a block device. The
    unit tests stop at the request; a ublk host runs the binding.
