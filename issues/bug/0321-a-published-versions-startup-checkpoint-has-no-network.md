---
id: 321
title: "The startup checkpoint of a version published from a sandbox has no NIC, so no start with a network restores it"
type: bug
labels: [type/bug, area/control, area/node, priority/p1]
status: closed
opened: 2027-01-01
closed: 2027-01-01
milestone: none
resolution: "the request to the node names the network of the guest that it boots"
---

## Summary

A publication that keeps no memory of its source boots the new version and captures that guest as the version's startup checkpoint. The node is told nothing of a network for it, so on a node with native networking the guest boots without a NIC. The version's record says that the checkpoint has the network of the source. Each start from the checkpoint is then refused.

## Motivation

A caller who publishes a sandbox and starts from the version's checkpoint, which is what the checkpoint is for, gets `unsupported_combination`. Only a boot of the version works.

## Current behavior

`further.11-overlay-templates` on Firecracker: the publication ends well, a boot of `owner/name@2` works, and a create with `{"kind": "restore", "from": {"kind": "startup"}}` answers `400 unsupported_combination`. The node's log: `unsupported: a network for a guest whose checkpoint has no NIC`. A publication with `memory: source` is not affected: the source has its own NIC.

## Proposed solution

The cell names the network of that guest in the request to the node, the one that a startup build's guest has, and records the same one with the checkpoint. The node reads its policies and binds the guest to it.

## Alternatives considered

The node gives the guest a default network of its own. The cell records the shape of the checkpoint's network, and only it knows the tenant's policies.

## Acceptance criteria

- [x] The store refuses a publication whose guest boots with another network than is recorded.
- [x] A node with native networking refuses a publication that names no network for the guest it boots.
- [x] `further.11-overlay-templates` restores the next version's checkpoint on Firecracker. Cloud Hypervisor refuses the publication of a guest that runs on, by design.

## References

- `docs/control-plane/templates.md`
- Related: issue 0182, issue 0291
