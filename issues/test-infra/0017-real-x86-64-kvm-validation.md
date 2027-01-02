---
id: 17
title: "Validate on real x86_64 KVM hardware: sentry gate, x86 VMM patches, Windows/macOS guests, PVM, MSI-X, burst and density"
type: test-infra
labels: [type/test-infra, area/sentry, area/vmm, area/guest, area/kernel, platform/x86_64, priority/p1, needs/x86-kvm, needs/bare-metal]
status: open
opened: 2026-12-04
milestone: none
---

## Summary

Everything that needs x86_64 KVM or bare-metal performance has been run only in emulation, in a
nested aarch64 VM, or not at all. The design's release gates for these parts cannot pass on the
development Mac.

## What is not validated

| Area | Not validated | Design gate |
|---|---|---|
| Sentry | The full gate on real switcher hardware: gVisor's syscall suite, the cost exit, the fast path (S9), confinement (S8), OCI drills (S10) | `docs/sentry/gates.md`, `docs/sentry/README.md` |
| Sentry | `MountTest.MaxRecursiveBind` within its timeout under TCG and within the cost budget against native on a real switcher host, now that copies share their source's guest mount (issue 0009) | `docs/sentry/files-and-paths.md`, `docs/sentry/costs.md` |
| Sentry | The agent's own sentry in a sentry guest: started at boot (or by the first execution with no tenant root), every execution and session in it, listed first by diagnostics, its watchdog paced by a lease's looks, its end ending every process with 137 (issue 0013) | `docs/sentry/integration.md` ("Start", "Diagnostics") |
| Sentry | The agent's drills of the view of the mounts in a sentry guest: a mount present at the start and one made after it seen in the sentry with their flags, a strict release with a holder answering busy and the mount coming back, the release after the holder ended, and an ended sentry leaving no bind point, bind or control directory (issue 0048) | `docs/sentry/integration.md` ("Mounts", "Tests") |
| VMM | The Firecracker and Cloud Hypervisor series (AgentRun's patches): never run on x86_64 KVM | `docs/vmm/firecracker.md`, `docs/vmm/cloud-hypervisor.md` |
| Guests | Windows and macOS guests on Cloud Hypervisor, both on an x86_64 host with KVM: Evidence (sandbox-lab): macOS boots there on an Intel server CPU, so it needs no Apple hardware; `r4.windows-macos-android` | `docs/guest/windows.md`, `docs/guest/macos.md`, R4 |
| PVM | `r3.cloud-hypervisor-pvm` and PVM qualification | `docs/vmm/pvm.md` |
| Mobility | `r3.migration.running` with the rounds' part taken: a restored guest whose template image the target holds decoded, its rounds placed into a part the restore maps (issue 0008) | `docs/lifecycle/migration.md` |
| Devices | PCI with MSI/MSI-X interrupts (disabled with `pci=nomsi` on the nested host; see issue 0001) | `docs/vmm/host-qualification.md` |
| Memory | Cloud Hypervisor's startup shed (the wait for the VMM's anonymous memory to hold) on a real guest: `r1.startup.shed` on Cloud Hypervisor (issue 0011) | `docs/node/memory/README.md` ("Guest reclaim") |
| Devices | Overlay images as read-only pmem mounted with DAX: the pmem device proof holding, and R1 passing with the lowers as pmem (the nested host fails the proof; issue 0035) | `docs/vmm/firecracker.md` ("Pmem size"), `docs/node/disks/roots.md` |
| Scale | `r1.burst.1000` (1,000 creates of 2 vCPU / 4 GiB guests within the start bound) and density figures | `docs/implementation/benchmarks.md`, `docs/architecture/budgets.md` |
| Publication | A template publication whose root the remote process serves from a device: the frozen cut, the pin of the device and the encode over it, on Firecracker and Cloud Hypervisor (issue 0012) | `docs/node/disks/chains.md` ("Frozen cuts") |

## Current environment and why it falls short

- Apple M3, macOS 26.5.2; Lima VM `agentrun` (`vz`, aarch64, nested virtualization). KVM exists
  only for aarch64 guests, nested, with MSI delivery that stops guests.
- The sentry's x86_64 parts run in an emulated (TCG) x86_64 guest with the switcher kernel: correct
  enough for behavior, unusable for cost numbers (see issues 0009, 0015).
- Scoreboards mark these scenarios `needs-linux` with the reason (for example `r1.burst.1000`:
  "a timing and density figure of real KVM guests").

## Required environment

- An x86_64 bare-metal Linux host with KVM of the release's host class, the patched switcher
  kernel, and the memory `r1.burst.1000` needs.
- A PVM-capable host kernel for the PVM scenario.
- A Windows and a macOS image for guests on that host.

## Evidence

Firecracker on the nested aarch64 host, R1: 30 pass, 1 fail, 2 needs-linux, 1 sim-only;
`r1.burst.1000` and `r1.isolation` are `needs-linux`. R4's `r4.sentry`, `r4.oci`, `r4.desktops` and
`r4.windows-macos-android` are `needs-linux` on the simulated backend.

## Proposed next steps

1. Provision one x86_64 bare-metal host; run `scripts/verify.py` in full there, then R1 to R4 on
   Firecracker and Cloud Hypervisor.
2. Run the sentry's gate in full on the switcher kernel and record its numbers on the gate page.
3. Record each result in this issue and open bugs for failures.

## x86_64 KVM run (2026-12-08)

A bare-metal x86_64 KVM host (Ubuntu 26.04, kernel 7.0, 240 CPUs, `kvm_intel`), at `b6f9ce9` plus the
working tree of issues 0053 to 0070.

| Row | Result |
|---|---|
| VMM: both series on x86_64 | The `upstream-tests` gate passes: Firecracker 102 tests (31 ignored); Cloud Hypervisor 123 (41 ignored) after issue 0054. The binary tests pass: Firecracker 6 of 6, Cloud Hypervisor 4 of 4 |
| Devices: MSI/MSI-X | Cloud Hypervisor's binary tests and every acceptance guest run with MSI-X on (no `pci=nomsi`) |
| Devices: overlay images as DAX pmem | The pmem device proof holds; R1 passes on Firecracker with the lowers as pmem |
| Mobility: `r3.migration.running` | Passes on Firecracker. Fails on Cloud Hypervisor: no diff over the rounds (issue 0068) |
| Memory: Cloud Hypervisor's startup shed | `r1.startup.shed` passes on Firecracker (114 MiB of data without the steps, 53 MiB with them). Fails on Cloud Hypervisor: its image writes zero pages (issue 0070) |
| Acceptance, Firecracker | 65 passed, 14 failed, 44 ignored; 11 failures were the harness (issue 0061, fixed in the working tree), 3 are issue 0062 |
| Acceptance, Cloud Hypervisor | 54 passed, 18 failed, 51 ignored after issues 0063 to 0066; the failures are issues 0062, 0067, 0068, 0069, 0070 |

Not run in this pass: the sentry rows, Windows and macOS guests, PVM, `r1.burst.1000` and density,
and the publication of a device-served root (issue 0012).

## Runs on nested x86_64 KVM (2027-01-01 and 2027-01-02)

A virtual machine of 12 processors (AMD Ryzen 9 3900X, Linux 6.8) that others use too, one guest's run at a time. It
says what works. It says nothing of cost, of load or of density, and it is no bare-metal host.

| Row | Result |
|---|---|
| Sentry: a tenant in the sentry, through the node's API | `scripts/sentry-acceptance.sh` on Firecracker: 55 checks, none failed; with `--user-namespace` 64, none failed; with the rare socket features closed 55, none failed |
| Sentry: the agent's own sentry, and its view of the mounts | The agent's five drills pass: a killed sentry leaves no bind and no control directory; one that closes its connection is ended and its processes end with 137; an early and a late mount are in the view, a strict release with a holder answers busy and puts the bind back, and after the holder's end the mount leaves; a launch keeps its OOM score; a tenant with no root runs in a sentry without a capability |
| Sentry: the census | 75 of its 76 workloads that need neither the network nor an image (issue 0210) |
| Mobility | `r3.migration.running`, `named.rounds-differential` and `named.rounds-differential.restored` pass on both VMMs |
| Memory: the startup shed | `r1.startup.shed` passes on both VMMs |
| Publication: a root that a device serves | `r2.published-trees` passes on both VMMs |

Still without a run: the OCI runtime's drills (issue 0330); gVisor's suite, the cost exit and the fast path on a real switcher host; Windows and macOS guests;
PVM; `r1.burst.1000` and the density figures.

## Acceptance criteria

- [ ] Every row of the table has a run on real hardware with its result linked here.
- [ ] `r1.burst.1000` and the density numbers are measured and compared with the budgets.

## References

- `docs/implementation/acceptance.md`, `docs/implementation/milestones.md` (M8 to M10),
  `docs/vmm/host-qualification.md`
- `crates/tools/bench/tests/acceptance/`
- Issues 0001, 0005, 0008, 0015, 0020
