---
id: 20
title: "Code never run on a real kernel: guest DAMON reclaim, fstrim, /proc diagnostics, sentry dump and file answers"
type: test-infra
labels: [type/test-infra, area/guest, area/sentry, area/kernel, priority/p2, needs/real-kernel, needs/x86-kvm]
status: open
opened: 2026-12-04
milestone: none
---

## Summary

Several kernel-facing paths are covered only by unit tests against fakes (files laid out as the
kernel lays them out, recorded answers). They have not run against a real kernel, so differences
between the fakes and the kernel would be found in production.

## What is not validated

| Path | Code | Kernel interface |
|---|---|---|
| Guest DAMON reclaim context and pacer | `crates/guest/linux-agent/src/damon.rs`, `crates/guest/linux-agent/src/reclaim.rs` | DAMON sysfs (`paddr`, `pageout` scheme, quotas, watermarks, `anon` filter), `damon_reclaim` module |
| `ReclaimGuest` steps | `crates/guest/linux-agent/src/reclaim.rs` | `drop_caches`, `compact_memory`, `FITRIM` ioctl over the writable `/dev` filesystems |
| Guest diagnostics recorder | `crates/guest/linux-agent/src/diagnostics.rs` | `/proc/<pid>/stat`, `memory.stat`, `memory.events`, `/proc/meminfo` |
| Sentry dump of a real sentry | `crates/sentry/sentry-control/src/dump/` | `/proc/<pid>/task/*/stat`, `.eh_frame` unwinding of a real x86_64 sentry image |
| Sentry file answers | `crates/sentry/sentry/src/linux/answers.rs` | the switcher kernel's published answers (`read`, `pread64`, `lseek`, `fstat` with no exit), on real hardware rather than TCG |

## Current environment and why it falls short

- The guest code runs in the guests the nested aarch64 host boots, but the acceptance scenarios
  that would exercise reclaim and trims (`further.02-service-classes`, `further.04-capture-trims`,
  `further.09-startup-hinting`) are `needs-linux` on the simulated backend; the real-backend
  runs on the nested host covered R1 and R2 only.
- The sentry runs only in an emulated (TCG) x86_64 guest.

## Required environment

- A Linux guest kernel with DAMON sysfs and `damon_reclaim` built in (the boot contract's kernel),
  on Firecracker or Cloud Hypervisor, for the guest rows.
- An x86_64 host with KVM and the patched switcher kernel for the sentry rows (issue 0017).

## Evidence

`docs/decisions/open-questions.md`, "Readings of `ReclaimGuest`" and "Readings of the diagnostics
recorder" record readings taken without a run against the kernel. Commit `1a7bf44` added the DAMON
context and pacer with unit tests only.

## Proposed next steps

1. Add a guest self-test (or acceptance scenario) that starts reclaim in a real guest, reads the
   DAMON sysfs state back, runs `ReclaimGuest` with every step, and checks the given-back memory.
2. Run the sentry dump against a sentry blocked in a known lock on the switcher host and compare
   the frames with `gdb`'s.

## Acceptance criteria

- [ ] Each row of the table has a run against a real kernel, its result linked here.
- [ ] Differences found are fixed or recorded in the design's open questions.

## References

- `docs/guest/linux-agent.md`, `docs/guest/boot-contract.md`, `docs/sentry/confinement.md` ("Dumps"),
  `docs/sentry/io-and-pseudo-files.md`, `docs/sentry/switcher-kernel.md`
- Issues 0010, 0017
