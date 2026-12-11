---
id: 182
title: "further.11's publication never ends and further.12's applications stay running, never ready, on both real backends"
type: bug
labels: [type/bug, area/harness, area/vmm, area/publication, priority/p2, needs/x86-kvm]
status: open
opened: 2026-12-11
milestone: M8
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

Observed in a run. Not yet fixed.

## Proposed next steps

- Build or fix what the summary names, in the crate it points to.
- Remove the fault string that names this issue from the scenario once it holds.

## Acceptance criteria

- [ ] `further.11-overlay-templates` runs on a real backend without a fault naming issue 0182.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the acceptance harness work (scenario runner, kill points, levels, isolation).
- Scenarios: `further.11-overlay-templates`, `further.12-oci-images` (`crates/tools/bench/tests/acceptance/`).
