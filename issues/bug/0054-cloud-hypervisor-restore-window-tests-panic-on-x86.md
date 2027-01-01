---
id: 54
title: "Cloud Hypervisor patch 0030's restore-window tests panic on x86_64: their allocator has no IOAPIC interrupts"
type: bug
labels: [type/bug, area/vmm, area/harness, platform/x86_64, priority/p2, needs/x86-kvm]
status: closed
opened: 2026-12-08
closed: 2027-01-01
milestone: M8
resolution: "fixed in e6d50915"
---

## Summary

`scripts/upstream.py test cloud-hypervisor`, and so the `upstream-tests` gate of
`scripts/verify.py`, fails on x86_64. The unit tests that patch 0030 adds
(`virtio-devices/src/transport/pci_device/restore_window.rs`) build their `SystemAllocator` with an
empty IOAPIC list on x86_64. Cloud Hypervisor's interrupt allocator asserts it has some interrupts,
so the test helper panics before any test body runs. The patched VMM itself is not affected. The
fix to the patch is in the working tree (not committed).

## Environment

- Commit: `b6f9ce9` (feat/linuxvm)
- Host: Intel Xeon Platinum 8582C, 240 CPUs, Ubuntu 26.04, kernel 7.0.0-31, bare metal, KVM
- Backend: `upstream/cloud-hypervisor` plus its series of 34 patches, Rust 1.97.1

## Steps to reproduce

1. On an x86_64 Linux host: `python3 scripts/upstream.py test cloud-hypervisor`.

## Expected behavior

Every selection passes, as on aarch64.

## Actual behavior

The selection `virtio-devices pci_device::restore_window --features kvm` fails. Its tests panic
in the helper `system()`: `assertion left != right failed` (0 == 0) in
`InterruptAllocator::new`, reached from `SystemAllocator::new`. The other 41 selections pass.

## Logs and evidence

After the fix:

```text
ok   upstream/cloud-hypervisor: `virtio-devices pci_device::restore_window --features kvm`: 3 tests passed
ok   upstream/cloud-hypervisor: 123 tests of 41 selections passed
```

The Firecracker tree's 102 tests of 31 selections pass on the same host.

## Analysis

The helper passes `#[cfg(target_arch = "x86_64")] &[]` as the IOAPIC interrupt ranges. aarch64
and riscv64 pass a count of 32 instead, so the development VM never ran the x86_64 branch.
Upstream's own x86_64 tests pass one range, `GsiApic::new(5, 19)` (`vm-allocator/src/system.rs`,
`vmm/src/interrupt.rs`).

Fix (working tree): the helper passes `&[GsiApic::new(5, 19)]` on x86_64. The change was made
through the patch workflow in `upstream/README.md`: a scratch repository of the import plus the
series, a fixup squashed into patch 0030's commit, and the series regenerated. Only
`0030-virtio-devices-restore-a-BAR-the-guest-moved-into-th.patch` changed.
`scripts/upstream.py apply` and `check` pass.

## Proposed next steps

1. Commit the regenerated patch and the applied tree together.

## Acceptance criteria

- [x] `scripts/upstream.py test cloud-hypervisor` passes on an x86_64 KVM host.
- [x] The fix is committed: `e6d50915`.

## Review against sandbox-lab (2026-12-08)

Sandbox-lab's patches 0010 and 0016 test only a pure helper over two `AddressAllocator`s and build no
`SystemAllocator`, so they cannot meet this bug. AgentRun's patch 0030 also tests the real allocation path
through `VirtioPciDevice::allocate_bars`/`free_bars`; `GsiApic::new(5, 19)` matches upstream's own tests.

Verdict: equivalent in production; AgentRun's tests cover more. Recommendation: commit the regenerated patch
with the tree.

## References

- `upstream/patches/cloud-hypervisor/0030-virtio-devices-restore-a-BAR-the-guest-moved-into-th.patch`
- `upstream/README.md`, `docs/vmm/cloud-hypervisor.md`
- Issue 0017

## Verification (2026-12-08, run 5)

`scripts/verify.py --only upstream-tests,tests` on the x86_64 KVM host passes: Cloud Hypervisor's `virtio-devices pci_device::restore_window` (3) and `vmm device_manager::bar_window` (7) among the 135 carried tests, and the workspace tests as root. The criterion's commit is not made: the user asked for no commit.
