---
id: 182
title: "further.11's publication never ends and further.12's applications stay running, never ready, on both real backends"
type: bug
labels: [type/bug, area/harness, area/vmm, area/publication, priority/p2, needs/x86-kvm]
status: closed
opened: 2026-12-11
closed: 2027-01-01
milestone: M8
resolution: "fixed with issue 0321; both scenarios passed with real guests"
---

## Summary

The first real-backend bodies of further.11-overlay-templates and further.12-oci-images (`18dc847`, `7fffee6`, `ecdf8ab`) fail on Firecracker and Cloud Hypervisor. Their work was stopped before the cause was split, so it is not known yet whether each failure is the product's or the scenario's.

## Environment

Branch `feat/kvm`. Seen on the x86_64 KVM acceptance host with the Firecracker and Cloud Hypervisor kits.

## Steps to reproduce

On a real backend (the x86_64 KVM acceptance host, kit environment `kit-fc.sh` or `kit-ch.sh`):

```sh
acceptance --exact further.11-overlay-templates --test-threads 1 --nocapture
acceptance --exact further.12-oci-images --test-threads 1 --nocapture
```

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

further.11's publication never ends and further.12's applications stay running, never ready, on both real backends.

## Logs and evidence

The scenario reports the fault that names this issue; its message carries the values it read.

## Analysis

**further.11 on Firecracker: located and fixed (2026-12-17, the lab host, tree `a8188cb6`).** The
node's part ends: it answers the template publication `applied`, and the startup checkpoint's own
publication reaches `published`. The cell's pass then stalls for good. Replaying its store calls
against the live cell names each step:

```text
seal  art1-…-1f331a7a… -> 409 lifecycle_conflict "the seal names another operation than the artifact's"
ready art1-…-1f331a7a… -> 409 lifecycle_conflict "artifact … is staging, not sealed"   (every pass, every second)
```

- The API server staged the startup checkpoint under the publication's operation. The node's
  publication (`publish`, `crates/runtime/node-api/src/publish.rs`) captured the checkpoint under
  an operation derived for the capture, and answered the sealed descriptor with that operation.
  The template build's path (`crates/runtime/node-api/src/prepare.rs`) already names the order's
  operation in its descriptor, for the same reason. The publication's path did not.
- The cell's pass (`crates/control-plane/admin/src/reconcile/publish.rs`) took every
  `lifecycle_conflict` of the seal as "a seal whose answer was lost finds the artifact sealed",
  moved on to `sealed`, and then asked `ready` on each pass. The store refused it as final each
  time, and the pass logged only "ready an artifact" at debug.

Fixes:

- The node names the publication's operation in the startup checkpoint's descriptor (both the
  build's capture and the source's capture).
- A seal refused for a lifecycle conflict is read back (`publication::seal`): an artifact sealed or
  ready under the request's operation is a lost answer; anything else fails the operation with
  the store's refusal. Template builds (`template_prepare`) use the same check.
- A `ready` the store refuses as final ends the publication as failed, with the store's reason,
  instead of asking forever.
- A pass that ends early logs its whole error chain.

sandbox-lab's coordinator never swallows a seal's refusal: its `seal` (`crates/control-plane/admin/src/lib.rs`)
passes every refusal up. The read-back keeps its strictness and adds the one case a lost answer
needs.

Unit tests: `the_startup_descriptor_names_the_publication_s_operation_not_the_capture_s`,
`a_seal_the_store_refuses_fails_the_operation_instead_of_readying_forever`,
`a_seal_whose_answer_was_lost_finds_the_artifact_sealed_and_moves_on`,
`a_ready_the_store_refuses_for_good_fails_the_publication`.

The scenario itself had two faults, both fixed: it booted the next version by its bare name
(`layered@2`), which names a node-local template; it now boots `<tenant>/layered@2`. And a timeout
now reports the operation's last view (phase and artifact progress).

## Proposed next steps

- Build or fix what the summary names, in the crate it points to.
- Remove the fault string that names this issue from the scenario once it holds.

## Acceptance criteria

- [x] `further.11-overlay-templates` runs on a real backend without a fault naming issue 0182. It passed on 2027-01-01, after issue 0321 was fixed, and so did `further.12-oci-images` on both VMMs.
- [x] Workspace tests and `python3 scripts/verify.py` stay green.
      Verified on main at e05e29a: the workspace's tests on macOS and in an aarch64 Linux VM (root-only tests included), and
      every `verify.py` gate but cargo-deny, e2b-conformance, doc-commands and store-postgres.

## References

- Found during the acceptance harness work (scenario runner, kill points, levels, isolation).
- Scenarios: `further.11-overlay-templates`, `further.12-oci-images` (`crates/tools/bench/tests/acceptance/`).
