---
id: 52
title: "No restore maps a remote part: the planner's part rows, the part's descriptor and the fill of a part are not built"
type: feature
labels: [type/feature, area/node, area/remote, priority/p2]
status: open
opened: 2026-12-07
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

- [ ] A restore of a checkpoint whose chain's newest generations are a remote part maps them from a part device over the
      base the node maps with no device, on each of the four rows.
- [ ] A pause of a guest over a part seals a layer whose merge took its pages from the device, and a publication of it
      stops at the part.
- [ ] The settling loop fills a part worth a copy, and the next restore of that chain maps the copy with no device.

## References

- `docs/node/memory/README.md` ("Sources of a restore")
- `docs/node/memory/layers.md` ("Files of a layered guest", "Parts", "Filled parts", "The memory device as a source")
- Issue 0026 (flat memory image build), issue 0025 (the catalog)
