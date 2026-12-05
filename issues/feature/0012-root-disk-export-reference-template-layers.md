---
id: 12
title: "Root-disk export: reference a registered template's layers, and capture a root served from a device"
type: feature
labels: [type/feature, area/publication, area/node, priority/p2]
status: closed
opened: 2026-12-04
milestone: M6
closed: 2026-12-05
resolution: fixed in 57dbb19; real-backend validation moved to issue 0017
---

## Summary

The persistent root-disk checkpoint (and a template publication's frozen cut) encodes the root's
held chain over its base. Two gaps:

1. A registered template's layers are **sent again** instead of referenced: a device base's
   descriptor names only the assembly digest of the chain it serves, and the node keeps no map from
   that digest to a chain document, so it cannot name the template's layers.
2. A root **served from a device** is refused (`unsupported`) before the guest is touched, for the
   same reason. Only a root over a file base is captured.

## Motivation

- Re-sending the template's layers on every capture multiplies upload bytes and publication-store
  space by the number of sandboxes of the template.
- Served roots are the density path (no local assembly copy); sandboxes on them cannot take
  root-disk checkpoints or publish templates.

## Current behavior

- `crates/runtime/node/src/entry/rootfs_cut.rs`: the refusal "a root-disk checkpoint of a root
  served from a device".
- A root over a file base: its base is linked into the hold (or copied across filesystems) and
  encoded as the chain's first layer under its content name; the publication store's index reuses
  that layer at later captures of the same node.
- `docs/decisions/open-questions-node.md`, "A root served from a device has no chain document to
  encode over" (since replaced by "The chain a captured root stands on"), and
  `docs/decisions/open-questions-vmm-guest.md`, "The frozen cut on Cloud Hypervisor".

## Proposed solution

Keep, on the node, a map from a served chain's assembly digest to its chain document (written when
the node assembles or is told the chain at pull or start), and carry the template's chain document
in the frozen cut. The encode then references the template's layers by digest and encodes only the
sandbox's own layers; a served root becomes capturable.

## Alternatives considered

- Resolve the assembly digest through the cell's catalog at capture time: adds a cell round trip
  and a failure mode to every capture.

## Resolution

Built in 57dbb19:

- **A map of told chains.** `crates/runtime/node/src/subsystems/chain_documents.rs` keeps
  `chain-documents/` in the node's data directory: one canonical chain document per assembly
  digest, written once and checked on read. A pull records the chain it decodes
  (`entry/pull.rs`, `decode_fetched`); a served restore records each served disk's chain
  (`subsystems/local.rs`, `lay_out_disks`). A served restore's device descriptor now names the
  chain's assembly digest, not its document's digest (`subsystems/served.rs`, `open_disk`).
- **The capture.** `entry/rootfs_cut.rs` (`told_base`, `hold_cut`): a file base that is a
  decoded-store realization of a told chain, or a device base whose descriptor's assembly is
  told, is held as the chain's document (and the device's record, no lease); the row records
  `HeldBase::Chain`. A served root whose chain the node was not told is still refused, before
  the guest is touched. Other file bases are held and encoded as before.
- **The export.** `entry/maintenance.rs` (`encode_hold`) encodes a chain base over its held
  document (`LocalBase::Chain`): the head's document lists the chain's layers by name, and the
  head owns and uploads only the sandbox's layer and its document.
- **The publication.** `entry/publish_template.rs` (`pin_cut`) no longer refuses a served root.
  The pin keeps the device by a link of its descriptor and a symlink to its node
  (`agentrun_chains::Pin::keep_device`), or retains the decoded store's realization of the
  chain where the node holds it.
- The fake driver's `cut_root` now cuts the drive the local assembly laid out, so the tests run
  the real chain.

Tests (all pass on macOS: `cargo test -p agentrun-node`, 496 passed; `cargo test -p
agentrun-chains`, 54 passed):

- `crates/runtime/node/src/entry/maintenance.test.rs`:
  `a_capture_over_a_pulled_template_references_its_layers_and_uploads_only_its_own`,
  `a_root_served_from_a_device_is_captured_over_the_chain_it_serves`,
  `a_served_root_whose_chain_the_node_was_not_told_is_refused_untouched`.
- `crates/runtime/node/src/entry/publish_template.test.rs`:
  `a_publication_of_a_root_served_from_a_device_reads_the_device_through_its_pin`,
  `a_publication_of_a_root_served_from_a_device_reads_its_decoded_realization`.
- `crates/runtime/node/src/subsystems/chain_documents.test.rs` (four tests of the map) and
  `crates/runtime/chains/src/hold.test.rs`
  (`a_pin_keeps_a_served_device_by_its_descriptor`).

Moved: a template publication with a served root's frozen cut on Firecracker and Cloud
Hypervisor needs the remote process's ublk devices and a real VMM; it is a row of issue 0017.
The readings taken are in `docs/decisions/open-questions-node.md`, "The chain a captured root
stands on".

## Acceptance criteria

- [x] A root-disk checkpoint of a sandbox over a registered template uploads only the sandbox's
      layers; its manifest references the template's layers.
- [x] A root served from a device is captured instead of refused.
- [ ] A template publication with a served root's frozen cut succeeds on Firecracker and Cloud
      Hypervisor. Built and unit-tested on the fake driver; the run on real hardware is a row of
      issue 0017.

## References

- `crates/runtime/node/src/entry/rootfs_cut.rs`, `crates/runtime/node/src/entry/maintenance.rs`,
  `crates/runtime/node/src/entry/publish_template.rs`
- `docs/node/disks/chains.md` ("The persistent root-disk checkpoint", "Frozen cuts")
- `docs/decisions/open-questions.md`: sections named above
- Commits `af91b18`, `a2b5bd3`, `54cc3f4`
