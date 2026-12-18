---
id: 231
title: "Firecracker advises a memory that devices serve to read a page at a time in any burst: a cold guest reads its memory back 5 times slower than on Cloud Hypervisor"
type: performance
labels: [type/performance, area/vmm, area/remote, priority/p1, needs/x86-kvm]
status: closed
opened: 2026-12-11
milestone: M6
closed: 2026-12-17
resolution: fixed in 3d02b73 (a memory that devices serve reads a page at a time only where at least 64 unanswered restores map each of its devices, and normally 30 s after its guest answered) and in 83e0f38 (the burst's devices are counted by device number, under tests that run on any host); the lab check, a cold guest's read-back in `r2.cold-restores` on both backends, is carried by issue 0235
---

## Summary

The `r2.cold-restores` scenario on the lab host, tree D (`50f1417e` with the fixes of issues 0221 to 0228), 200 restores at once
over 20 fresh checkpoints, two bursts: on Firecracker a cold guest read its memory back about 5 times slower than on Cloud
Hypervisor. The driver advised every restore's memory, which devices serve, to read a page at a time (`random`) wherever
`burst_restores_at` (10) of its restores were unanswered, so the kernel read no window around a fault, though only about 10
guests shared each device.

## Environment

The x86_64 KVM acceptance host (240 CPUs), tree D (`50f1417e` with the fixes of issues 0221 to 0228); Firecracker and Cloud
Hypervisor, memories served by the remote process's memory devices.

## Workload and method

`r2.cold-restores`: 200 restores at once over 20 fresh checkpoints, two bursts; each guest reads its memory back after it
answers, timed by the scenario.

## Measurements

| Case | Measured | Baseline or budget | Ratio |
|---|---|---|---|
| A cold guest's read-back of its memory, tree D | Firecracker, advised `random` | Cloud Hypervisor, the device's read-ahead | about 5 |

The design's evidence for the rule (sandbox-lab, `docs/node/memory/layers.md`, M-303), last guest ready:

| Guests on one device | A page at a time | Around each fault (the device's read-ahead) |
|---:|---:|---:|
| 1,000 | 272 to 282 ms | 389 to 528 ms |
| 8 | 1,585 ms | 801 ms |

And for a memory of local files (`docs/vmm/firecracker.md`, M-53), restore p50 around each fault against a page at a time: 2 at
once 73 against 138 ms, 10 at once 156 against 158 ms, 100 at once 995 against 204 ms. A burst of 200 over 20 checkpoints puts
about 10 guests on each device: the regime where a page at a time is twice as slow.

## Target

A memory that devices serve reads around its faults unless the device is crowded: at least 64 unanswered restores map each of
its devices (`docs/node/memory/layers.md`, "The memory device as a source").

## Analysis

The located cause: the driver's rule (`crates/vmm/firecracker/src/driver.rs`) at `50f1417e` was the driver's count alone,
`random` once `burst_restores_at` restores were unanswered, whatever the memory's devices. A device's read-ahead (128 KiB, issue
0219) serves the faults of a few guests better than a page at a time; only a device crowded by many guests gains from reading a
page at a time.

Main (`3d02b73`) counts a burst by device (`crates/vmm/firecracker/src/burst.rs`): a restore is counted among the unanswered from
its start, itself included, and on each block device its memory maps (its base where the base is one, and each layer that is
one). It is advised `random` only where the driver's count reaches `burst_restores_at` **and** every device has at least
`DEVICE_BURST_RESTORES` (64) unanswered restores mapping it; a memory of local files is held back by no device. The background
pass tells each advised VMM to read normally 30 s after its guest answered.

On main the device numbers were gathered from the real filesystem only, and the five tests that proved the gathering (a part
device over a base file counts as the memory's one device; two VMs' links to one device count on one number and fall back to 0
after `end`; a device mapped twice counts once; files, links to files and missing paths are no devices) were gone. 83e0f38 brings
the stat back as a seam (`numbers_by`, `number_of`) and the five tests with it.

## Proposed next steps

None in the code. The comparison of a cold guest's read-back time on both backends in the repair's lab run of `r2.cold-restores`
is carried by issue 0235.

## Acceptance criteria

- [x] A memory that devices serve is advised `random` only where its every device is crowded, and normally 30 s after its guest
      answered.
- [x] Two VMs that map one device through their own links count on one device number
      (`crates/vmm/firecracker/src/burst.test.rs`).
- [ ] `r2.cold-restores` on Firecracker reads a cold guest's memory back as fast as on Cloud Hypervisor, within the run's
      noise.

## References

- Design: `docs/node/memory/layers.md` ("The memory device as a source", M-303), `docs/vmm/firecracker.md` ("Memory read advice",
  M-53), `docs/node/ublk-devices.md` ("A memory device's read-ahead").
- Code: `crates/vmm/firecracker/src/driver.rs`, `crates/vmm/firecracker/src/burst.rs` (`DeviceBursts`, `DeviceSlot::crowded`,
  `device_numbers`), `crates/vmm/firecracker/src/plan.rs` (`restore_calls`).
- Related: issues 0219, 0230.
- Found during the cold-restore work on feat/align, where it was issue 0196; restored on 2026-12-17 under its new number.
