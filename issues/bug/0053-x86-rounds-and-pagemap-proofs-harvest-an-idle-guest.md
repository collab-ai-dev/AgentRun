---
id: 53
title: "Firecracker's rounds and pagemap proofs decide false on x86_64: the probe guest idles in the keyboard probe through both harvests"
type: bug
labels: [type/bug, area/vmm, platform/x86_64, priority/p1, needs/x86-kvm]
status: closed
opened: 2026-12-08
closed: 2027-01-01
milestone: M8
resolution: "fixed in d5ec2262"
---

## Summary

On a real x86_64 KVM host, the Firecracker start proofs `firecracker_rounds` and
`firecracker_pagemap` decide `enabled=false`. Every node there runs without rounds, so a running
handoff moves its memory in one stop. Dirty page tracking works. The probe guest's command line
lacks `i8042.dumbkbd`, and the x86_64 kernel's AT keyboard probe holds the boot idle for about half
a second. Both harvests of the proof fall inside that idle window, so the second one finds no
written page. The fix is in the working tree (not committed); the issue moves to closed when it
lands.

## Environment

- Commit: `b6f9ce9` (feat/linuxvm) plus the working-tree fix below
- Host: Intel Xeon Platinum 8582C, 240 CPUs, 499 GB, Ubuntu 26.04, kernel 7.0.0-31
- Virtualization: bare metal, KVM
- Backend: Firecracker built from `upstream/firecracker` plus its series (musl, release)
- Guest: Amazon Linux 6.18 kernel built by `scripts/guest/build-kernel.sh` for x86_64

## Steps to reproduce

1. Start a node on Firecracker on an x86_64 KVM host (for example `r1.lifecycle.boot` with
   `AGENTRUN_ACCEPTANCE_BACKEND=firecracker`).
2. Read the control process's capability lines for `firecracker_rounds` and `firecracker_pagemap`.

## Expected behavior

Both proofs decide `enabled=true`, as they do on the aarch64 development VM.

## Actual behavior

```text
capability decided capability="firecracker_rounds" enabled=false found="... the second harvest, with the guest paused, holds no written page"
capability decided capability="firecracker_pagemap" enabled=false found="... the second harvest, with the guest paused, holds no written page"
```

## Logs and evidence

A probe guest driven by hand through the same API calls (one vCPU, 128 MiB, dirty page tracking,
harvests into `round-set/set`):

- The vCPU thread runs at 100% (it is the busy loop of the probe guest's `/init`), yet a harvest
  300 ms after `InstanceStart` and a second one 100 ms later hold only the set's header bits.
- Harvests taken later (after about 1 s) hold 115 to 210 written pages.
- The guest's console without `console=off` shows the gap. `rdinit` runs at 0.33 s and the i8042
  probe ends at 0.80 s. Nothing runs in between, and the guest's `/init` has not started.
- With `i8042.dumbkbd` added, 5 of 5 runs of the proof's timing give a second harvest of about 50
  to 60 pages.

After the fix, on the same host:

```text
capability="firecracker_rounds" enabled=true found="two harvests of a 128 MiB guest read back over 1 slots: 13804 pages written while it ran, then 54 at its pause"
capability="firecracker_pagemap" enabled=true found="PAGEMAP_SCAN answers; on pagemap, two harvests of a 128 MiB guest read back over 1 slots: 127 pages written while it ran, then 54 at its pause; a paused VM on pagemap starts the dirty log"
```

## Analysis

- `crates/vmm/firecracker/src/rounds_proof.rs` (`two_harvests`) sleeps `DEVICE_PROOF_RUN`
  (300 ms), harvests, sleeps `ROUND_RUN` (100 ms), pauses and harvests again. Its verdict,
  `harvests_verdict`, requires written pages in both sets.
- The probe guest's command line (`crates/vmm/firecracker/src/proofs.rs`, `probe_guest_calls`,
  `snapshot_then_load`, `hotplug_boot_args`, and `crates/vmm/firecracker/src/vcpu_proof.rs`) was
  `console=off panic=0` without `i8042.dumbkbd`. On x86_64 the AT keyboard probe holds the boot
  idle for about 0.47 s, and the proof's whole window (0.4 s) falls inside it.
- Node guests are not affected: `DEFAULT_BOOT_ARGS` in `crates/runtime/node/src/entry/register.rs`
  already carries `i8042.dumbkbd`. `docs/guest/boot-contract.md` records the keyboard probe's cost
  (about 0.5 s). aarch64 has no i8042, which is why the development VM never saw this.

Fix (working tree): a constant `PROBE_BOOT_ARGS = "console=off panic=0 i8042.dumbkbd"` in
`crates/vmm/firecracker/src/proofs.rs`. It is the base of every proof guest's command line,
including the vCPU proof's. `proofs.test.rs` and `tests/proofs.rs` assert it.

## Proposed next steps

1. Commit the fix.
2. Run the rounds and migration scenarios on x86_64 Firecracker: `named.rounds-differential*`,
   `r3.migration.*`, `r3.evacuation`.

## Acceptance criteria

- [x] `firecracker_rounds` and `firecracker_pagemap` decide `enabled=true` on an x86_64 KVM host.
- [x] The fix is committed and the rounds scenarios pass on x86_64 Firecracker: `d5ec2262`; 5 of 5 scenarios on 2026-12-08.

## Review against sandbox-lab (2026-12-08)

Sandbox-lab's proof VMs boot with `reboot=k panic=0 quiet` (`crates/vmm/firecracker/src/driver/probe.rs:19`),
and its rounds proof harvests once right after `InstanceStart`, requiring only a non-empty set ("the kernel
the start loaded is in the first set"); its pagemap proof only checks that a paused VM accepts
`log_from_here` (`driver/rounds.rs:308-370`). Nothing depends on the guest's boot timing.

Verdict: mixed. AgentRun's two harvests prove more (the log re-arms) but race the guest's boot phases; the
fix (`i8042.dumbkbd` in `PROBE_BOOT_ARGS`) removes the one idle phase measured here.

Recommendation: keep the fix, then make the check deterministic: repeat the 100 ms window, within about 2 s,
until the first harvest shows guest writes, or have the proof guest's init write a buffer in a loop.

## Fix (2026-12-08)

The `i8042.dumbkbd` fix stays (`PROBE_BOOT_ARGS`). On top of it the two harvests no longer race the
guest's boot. `crates/vmm/firecracker/src/rounds_proof.rs` (`two_harvests_of`, `harvest_again`,
`WRITE_WINDOWS = 20`): a first harvest that holds no written page is taken again after another
`ROUND_RUN` (100 ms) window while the guest runs on; a second (paused) harvest that holds none is
followed by a resume, another window, a pause and a harvest again. The windows stop at 20 (2 s), and
the verdict (`harvests_verdict`, unchanged) judges the last two sets, so the proof still requires
writes in both and still proves that the log re-arms: each harvest clears the log, and the set that
passes holds only its own window's pages. A proof that needed more than one window says so in its
`found` text (`..., in 4 windows of 100 ms`). The VMM steps sit behind a small trait (`HarvestedVm`),
so the order of runs, harvests, pauses and resumes is unit-tested against a scripted VM.

Chose this over sandbox-lab's single harvest right after `InstanceStart`: that one proves only that a
set names pages, not that the log re-arms after a harvest, which a running handoff's rounds rely on.
Retrying a window costs nothing on a guest that writes (one window, as before) and bounds a slow one.

Design page: `docs/decisions/open-questions-vmm-guest.md` ("The guest of the rounds proof") records
the idle boot found and the retry reading.

Tests: `cargo test -p agentrun-vmm-firecracker --lib` on macOS and on the x86_64 VM (new:
`a_guest_that_writes_takes_one_window_between_its_harvests`,
`an_idle_guest_is_harvested_again_until_its_writes_show`,
`a_guest_that_stops_writing_fails_the_proof_within_its_windows`,
`a_harvest_is_taken_again_only_without_writes_and_within_the_windows`); clippy clean on both. The
real proof on x86_64 Firecracker and the rounds scenarios are for the acceptance run.

## References

- `crates/vmm/firecracker/src/proofs.rs` (`PROBE_BOOT_ARGS`), `crates/vmm/firecracker/src/rounds_proof.rs`
- `docs/guest/boot-contract.md`, `docs/vmm/firecracker.md`
- Issues 0017, 0030

## Verification (2026-12-08, run 5)

Run 5 on the x86_64 KVM host (2026-12-08, the working tree of issues 0053 to 0074, the kit rebuilt with Cloud Hypervisor patch 0035): full acceptance with one worker, Cloud Hypervisor 73 passed, 0 failed, 51 ignored in 15 min 41 s (run 4: 54 passed, 18 failed); Firecracker 73 passed, 0 failed, 51 ignored in 18 min 56 s. Each ignored scenario names its reason (simulated backend only, or not built yet). Scoreboards `results/{ch,fc}-run5.json` under the host's run directory.

On Firecracker `named.rounds-differential`, `.restored` and `.restored-here`, `r3.migration.running` and `r3.evacuation` pass. The criterion's commit is not made: the user asked for no commit.

## What the second harvest proves (experiment, 2026-12-08)

The review above credits the second harvest with proving that the log re-arms. An experiment on
the x86_64 host tested that claim. It shows the claim does not hold.

**Setup.**
- A throwaway copy of the kit's Firecracker had one change to `take_set`. Depending on a mode
  file, it drops KVM's log from a harvest and keeps the device dirty record:
  - `rearm`: every harvest after the VM's first;
  - `paused`: a harvest of a paused VM.
- The binary was built outside the kit and deleted after the run. The kit and the tree were not
  changed.

**What ran.** Each check ran three times in each mode:
1. Sandbox-lab's proof: one harvest right after `InstanceStart`, on the node proof's own guest.
2. The node's proof (`rounds_proof::rounds`).
3. `linux::a_guest_moved_with_rounds_runs_on_from_its_rounds_and_stop`. It moves a running guest
   by three rounds and a stop, then compares every page with the paused guest.

**Results.**

| Mode | One harvest (sandbox-lab) | Two harvests (node) | Move by rounds |
| --- | --- | --- | --- |
| none | pass, 6,396 pages | pass, about 13,100 then 53 to 55 | pass ×3 |
| `rearm` | pass, 6,396 pages | **pass**, about 13,500 then 1 ("in 2 windows of 100 ms") | **lost 101, 123, 125 pages** |
| `paused` | pass, 6,396 pages | **pass**, about 13,500 then 1 ("in 2 windows of 100 ms") | **lost 68, 69, 71 pages** |

The second harvest passes on one page of the device record. The verdict asks only that each set
hold a written page, and a page a device wrote counts. So a VMM whose KVM log stops recording
after a harvest, or records nothing while paused, passes both proofs. The move by rounds then
loses tens of pages of the guest. No production path compares a moved guest's memory, so that
loss would be silent.

The pagemap proof's second harvest uses the same verdict (`harvests_verdict`), so it is likely
blind to the same faults. That was not run.

**Options considered.** Two options:
- Take sandbox-lab's single harvest (one harvest after `InstanceStart`, a non-empty set). That
  removes the boot-timing race behind this issue.
- Make the proof compare memory, as the move test does: rounds into a file, the stop's set, then
  every page against the paused guest.

Either way, the check that catches these faults today is the move test in
`scripts/privileged-tests.sh` (`agentrun-vmm-firecracker --test binary`).

## Single harvest (2026-12-08)

The owner chose sandbox-lab's single harvest.

**Code** (`crates/vmm/firecracker/src/rounds_proof.rs`):
- The `firecracker_rounds` proof harvests once, right after `InstanceStart`.
- The pagemap proof harvests the restored VM once, after a 100 ms window. That harvest scans
  pagemap and moves the VM to the dirty log.
- A set passes when it decodes, covers the guest's memory, and names a written page
  (`harvest_verdict`).
- A harvest that names no page is taken again after another 100 ms window, within 2 s.
- The pause between harvests and the second harvest are gone.

**Docs:**
- `docs/vmm/firecracker.md` (Proof row).
- `docs/decisions/open-questions-vmm-guest.md` ("The guest of the rounds proof", with the
  experiment above).
- `docs/vmm/host-qualification.md`.

**Capability text:** `agentrun-capability`.

Whether every page reaches a set stays with these:
- the move test `linux::a_guest_moved_with_rounds_runs_on_from_its_rounds_and_stop`
  (`scripts/privileged-tests.sh`);
- `named.rounds-differential`, whose guest writes numbered pages through the move, each then
  checked.

**Verified on the x86_64 host (2026-12-08).**
- The kit was rebuilt from the tree. On Firecracker, in a fresh directory so that no proof answer
  was kept, these passed 5 of 5: `named.rounds-differential`, `.restored`, `.restored-here`,
  `r3.migration.running` and `r3.evacuation`.
- Each of the 10 node starts proved both capabilities on its first harvest:
  - `firecracker_rounds`: 5,667 to 5,689 pages written;
  - `firecracker_pagemap`: 124 to 131 pages.
- `agentrun-vmm-firecracker` lib (116) and `--test proofs` (15) pass on Linux and macOS;
  `agentrun-capability` too. Clippy is clean.
