---
id: 58
title: "The VMM binary tests' proof image has no builder: their booted-guest tests are skipped wherever nobody made one by hand"
type: test-infra
labels: [type/test-infra, area/vmm, area/harness, priority/p2, needs/real-kernel]
status: closed
opened: 2026-12-08
closed: 2027-01-01
milestone: none
resolution: "fixed in afa32258"
---

## Summary

`crates/vmm/firecracker/tests/binary.rs` and `crates/vmm/cloud-hypervisor/tests/binary.rs` need a
root image (`AGENTRUN_FIRECRACKER_ROOTFS`, `AGENTRUN_CLOUD_HYPERVISOR_ROOTFS`) whose `/init`
follows a console protocol the tests' module documentation describes. No script in the
repository builds it. Without it, the tests that boot a guest skip themselves, and so does
`scripts/privileged-tests.sh` with `--allow-skips`. Those are the tests that run AgentRun's VMM
series end to end: capture, cut and restore, rounds, direct I/O, discard, and Cloud Hypervisor's
seal and restore over a chain.

## What is not validated

Wherever the image is missing: `a_guest_boots_is_captured_cut_and_restored` and
`a_guest_moved_with_rounds_runs_on_from_its_rounds_and_stop` (Firecracker), and
`a_guest_writes_is_sealed_cut_and_restored_over_its_chain` (Cloud Hypervisor).

## Current environment and why it falls short

The protocol is defined only in prose: the drive report line, the readback, zero-out, discard and
untouched-MiB steps, and the ticks in block 1024+n of `vdb` with 4 KiB blocks. Each host must
reimplement it.

## Required environment

A builder for both images (an ext4 root for Firecracker and a squashfs root for Cloud Hypervisor)
from a static `/init`.

## Evidence

On the x86_64 KVM host, a static musl `/init` written to the documented protocol (C, about 150
lines: sysfs reads, `O_DIRECT` I/O, `BLKZEROOUT`, `BLKDISCARD`) made both images. With them:

```text
agentrun-vmm-firecracker --test binary: 6 passed, 0 skipped (13.7 s)
agentrun-vmm-cloud-hypervisor --test binary: 4 passed, 0 skipped (5.4 s), PCI with MSI-X, no pci=nomsi
```

## Proposed next steps

1. Add the `/init` source and a `scripts/guest/build-proof-image.sh` that writes both images,
   cross-built for x86_64 and aarch64 like the tools drive. Point `scripts/privileged-tests.sh`'s
   documentation at it.

## Acceptance criteria

- [x] One script builds both proof images, and the binary tests run with no skip on a KVM host
      (2026-12-08, x86_64: `scripts/privileged-tests.sh` with `AGENTRUN_*_ROOTFS` unset, Firecracker
      `--test binary` 6 passed and Cloud Hypervisor `--test binary` 4 passed, 0 skipped).

## Review against sandbox-lab (2026-12-08)

Sandbox-lab's privileged VMM test builds its own guest (`crates/vmm/cloudhv/tests/native_netns_linux.rs:276-357`:
a busybox `/init` and a tools drive written with `mke2fs -d`, busybox from `SANDBOXLET_STATIC_BUSYBOX`); no
hand-made image exists. Verdict: sandbox-lab is better. Recommendation: commit the C `/init` and a
`scripts/guest/build-proof-image.sh` built with the musl toolchain `verify.py` already caches, and have the
binary tests (or `privileged-tests.sh`) build the image when `AGENTRUN_*_ROOTFS` is unset rather than skip.

## Fix (2026-12-08)

- `scripts/guest/proof-init.c`: the proof guest's static `/init`, the protocol both binary tests
  read, stated in its header: a line per writable drive (`size= logical_block= discard_max=
  write_zeroes_max= read_only= nr_queues=`), then for each `readback ok` (4 MiB written, synced,
  read back), `zeroout ok` (`BLKZEROOUT` of the second MiB), `discard ok reads=<zero|kept|other>`
  (`BLKDISCARD` of the third) and `untouched MiB ok`, then `tick <n> prev=<8 digits>` each second
  with the tick in block 1024+n of `vdb`. Every read and write is `O_DIRECT`; a failed step says
  `<disk> <step> failed: <why>` and the rest goes on; tick 1 reads `prev=00000000`. It defines the
  two ioctls itself, so it needs no kernel headers (musl-gcc carries none).
- `scripts/guest/build-proof-image.sh [--arch] [--cc] [--ext4 <image>] [--squashfs <image>]
  [--check]`: the ext4 root (8 MiB, 4096-byte blocks, no journal, fixed UUID) and the squashfs
  root, for x86_64 or aarch64. The compiler is the first of `<arch>-linux-musl-gcc`, `musl-gcc`
  (this machine's architecture), the musl `scripts/verify.py` caches under
  `$XDG_CACHE_HOME/agentrun/musl`, and for another architecture musl built once with the GNU cross
  compiler (`common.sh`'s `musl_cc`). `--check` builds nothing and names each missing tool.
- Both binary tests build the image they need into the test's own directory where
  `AGENTRUN_*_ROOTFS` is unset: `--check` first (a skip, naming what is missing), then the build
  (a failure fails the test). `scripts/privileged-tests.sh` documents it and every variable the
  tests read.

Readings: the tests build the image rather than `privileged-tests.sh`, so every way of running them
(the script, a plain `cargo test`) gets it, as sandbox-lab's privileged test builds its own guest; a
build takes about 0.2 s, and the image lives and dies with the test's directory, so nothing outlives
a run and nothing root owns lands in the build tree. The init is C, not a busybox script as in
sandbox-lab: AgentRun's busybox has no `dd` or `blkdiscard`, and the protocol needs `O_DIRECT`,
`BLKZEROOUT` and `BLKDISCARD`. No design page describes the proof image.

Tests (x86_64 VM, in `/data/nvme1/ar/agents/misc/`, no VM booted): both images for x86_64 (0.19 s)
and, cross-built, for aarch64 (0.22 s); `e2fsck -fn` clean; `debugfs` and `unsquashfs -lls` list a
static, stripped `/init` (50 KB on x86_64, 67 KB on aarch64) and the three mount points; a second build is byte-identical. The init's logic
ran against a fake sysfs and a 64 MiB file as `vdb` (its paths rewritten, no mount): the drive line,
`readback ok`, and ticks 1 to 4 with `prev=00000000` to `prev=00000003` (the ioctls need a block
device). `cargo clippy --all-targets -D warnings` of `agentrun-vmm-firecracker` on Linux is clean, and so is
`cargo clippy -p agentrun-vmm-cloud-hypervisor --test binary` (with `too_many_arguments` allowed for
another agent's change in progress in that crate's `src/ops.rs`). The booted tests are for the
acceptance run.

## References

- `crates/vmm/firecracker/tests/binary.rs`, `crates/vmm/cloud-hypervisor/tests/binary.rs` (module documentation)
- `scripts/privileged-tests.sh`
- Issue 0017
