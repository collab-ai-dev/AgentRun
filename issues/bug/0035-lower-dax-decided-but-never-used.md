---
id: 35
title: "Overlay images are never pmem although lower_dax is decided, and the pmem proof holds where DAX pmem ends the guest's VMM"
type: bug
labels: [type/bug, area/node, area/vmm, platform/aarch64, priority/p1, needs/real-kernel]
status: closed
opened: 2026-12-06
milestone: M7
closed: 2026-12-06
resolution: fixed in the commit that adds this file (the node lays images out by its lower_dax decision; the proof runs a guest from a read-only DAX pmem device)
---

## Summary

Two defects, found together:

1. The node decided `lower_dax` at start (`remote_block.lower_dax`, `auto` by default) and logged it
   enabled, but no template read the decision. Every node-configured and registered template
   attached its overlay images as read-only drives, so no guest shared an image's host pages through
   DAX, which is the density the setting exists for.
2. Once the node honored the decision, every guest on the nested aarch64 host ended its VMM at its
   first exec from the lower image. The pmem device proof had held there, because it only booted a
   VM with a read-only pmem device and never had a guest read the device with DAX.

## Environment

- `feat/flat` at `b106f18`.
- Lima VM `agentrun` (`vz`, aarch64, nested KVM on an Apple M3; Linux 7.0.0-44-generic as the guest's
  hypervisor), Firecracker v1.18.0-dev, the kit's guest kernel 6.18.48.

## Steps to reproduce

1. Start a real Firecracker node on the Lima VM: its control log has
   `capability="lower_dax" choice="auto" enabled=true`.
2. Run `r1.lifecycle.boot`. Its VMM's log shows the lower attached with `PUT /drives/…`, not
   `PUT /pmem/lower`.
3. With the node fixed to honor the decision, run `r1.lifecycle.exec`.

## Expected behavior

With `lower_dax` decided on, the guest mounts its lower images from pmem with DAX and runs. A host
where that cannot run decides `lower_dax` off and attaches drives.

## Actual behavior

Step 2: drives. Step 3, once the images are pmem: boot passes, exec fails, and the VMM ends:

```text
r1.lifecycle.boot pass 6.81
r1.lifecycle.exec fail 6.67 exec: the agent connection closed: the agent closed the stream
[fc_api] The API server received a Put request on "/pmem/lower" with body "{\"id\":\"lower\",\"path_on_host\":\"pmem-lower\",\"root_device\":false,\"read_only\":true}".
[fc_vcpu 0] Received ENOSYS error because KVM failed to emulate an instruction.
[main] Vmm is stopping.
```

## Analysis

Defect 1: `IMAGE_TRANSPORT` in `crates/runtime/node/src/entry/registered.rs` and `template_spec` in
`crates/runtime/node/src/entry/register.rs` both hard-coded `OverlayTransport::Block`. The decision
lived only in `HostCapabilities`, which no layout read.

Defect 2, reproduced without the node. Firecracker by hand on the Lima VM, the decoded EROFS lower as
a pmem root with `init=/bin/sh -- -c "…"`:

| Pmem device | Root flags | Result |
|---|---|---|
| read-only | none | The shell runs its commands; the guest powers off |
| read-only | `dax=always` | `ENOSYS … failed to emulate an instruction` at the init's exec |
| writable | `dax=always` | The shell runs `uname` and `md5sum` of busybox; the guest powers off |

So the fault takes DAX and a read-only memslot together, at the first exec from the device.
Hypothesis: the guest's I-cache maintenance on the newly mapped executable page (a cache
maintenance instruction) faults on the read-only stage-2 mapping, and the nested hypervisor reports
it to KVM as an access KVM cannot emulate. Whether a bare-metal aarch64 or x86_64 host does the same
is not known. A lower image is shared by every guest over it, so attaching it writable is not a
remedy.

## Resolution

- `crates/runtime/node/src/settings.rs`: `EngineSettings::lower_dax`. `crates/runtime/daemon/src/control.rs`
  sets it from the decided `HostCapability::LowerDax` after the host probes.
- `crates/runtime/node/src/entry/registered.rs` (`image_transport`) and `register.rs` (`template_spec`):
  a template's images are pmem where the node decided `lower_dax`, otherwise drives. The startup
  build's image facts follow (`startup_image_facts`). A VMM that attaches no pmem refuses such a
  template before it is held.
- `crates/vmm/firecracker/src/proofs.rs` (`pmem_device`): the proof boots a guest from the tools
  drive attached as a read-only pmem device over a loop device, mounted with DAX. The guest's init
  runs from the device, runs `cat` from it and exits, the kernel reboots, and the VMM must exit 0
  within 30 s. Without a tools drive the proof does not run. Both `firecracker_pmem_device` and
  `lower_dax` take its answer. `start_proofs.rs` keeps it as `pmem-dax`, so an answer the earlier
  proof kept is not read.
- Design: `docs/vmm/firecracker.md` ("Pmem size"), `docs/vmm/host-qualification.md`,
  `docs/decisions/open-questions-vmm-guest.md` ("Which proof decides `lower_dax`"),
  `docs/decisions/open-questions-node.md` ("Images as pmem").

Tests: `a_template_s_images_take_the_transport_the_node_decided` and
`a_node_that_decided_lower_dax_lays_its_templates_out_as_pmem_and_a_vmm_without_pmem_refuses_them`
(`register.test.rs`), `a_registered_template_s_images_take_the_transport_the_node_decided`
(`registered.test.rs`), and
`a_pmem_proof_without_a_tools_drive_or_a_loop_device_fails_before_any_vmm` (`tests/proofs.rs`).

On the Lima VM, the proof's calls by hand in API mode exit 0 without DAX and 1 with it. The node's
start now decides:

```text
capability="lower_dax" choice="auto" enabled=false found="the VMM ended with exit status: 1 while its guest ran from a read-only pmem device mounted with DAX"
r1.lifecycle.boot pass 8.37
r1.lifecycle.exec pass 8.25
```

The pmem layout ran on the real VMM before the proof was fixed (`PUT /pmem/lower`, the guest
mounted its lower with DAX and booted to its agent).

## Proposed next steps

- None here. That the proof holds on an x86_64 or bare-metal aarch64 host, and that R1 passes there
  with the lowers as pmem, is tracked by issue 0017.

## Acceptance criteria

- [x] A node that decides `lower_dax` lays its templates' images out as pmem.
- [x] A host where a guest cannot run from a read-only DAX pmem device decides `lower_dax` off, and
      its guests run.

## References

- `crates/runtime/node/src/entry/registered.rs`, `crates/runtime/node/src/entry/register.rs`,
  `crates/runtime/daemon/src/control.rs`, `crates/vmm/firecracker/src/proofs.rs`,
  `crates/vmm/firecracker/src/start_proofs.rs`
- `docs/node/disks/roots.md` ("Lower images"), `docs/vmm/firecracker.md` ("Pmem size")
- Issues 0001 (another fault of the same nested host), 0011, 0017, 0030
