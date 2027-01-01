---
id: 68
title: "A Cloud Hypervisor running handoff never publishes: the driver names no diff over the rounds, so migration, evacuation and rounds-differential stall"
type: bug
labels: [type/bug, area/vmm, area/node, priority/p1, needs/x86-kvm]
status: closed
opened: 2026-12-08
closed: 2027-01-01
milestone: M8
resolution: "fixed in d0b6c691"
---

## Summary

A running handoff (migration, evacuation, a drain) takes memory rounds while the guest runs, then
a held capture "after rounds". The node encodes the rounds as a chain and the held capture as its
last generation: `over_rounds_plan` asks the driver for `memory_diff_layout` of the checkpoint.
The Cloud Hypervisor driver takes rounds (`takes_rounds` answers true) but does not implement
`memory_diff_layout`, so the trait's default answers `None`. The archive step then refuses the
publication every second ("holds no diff over its rounds"), and the move never completes. Found
on the x86_64 KVM host once issues 0064 to 0066 let Cloud Hypervisor captures run.

## Environment

- Host: x86_64 bare-metal KVM, kernel 7.0, Ubuntu 26.04; Cloud Hypervisor v55 with AgentRun's
  series; the working tree of issues 0063 to 0066.

## Steps to reproduce

1. A Cloud Hypervisor kit on x86_64.
2. `acceptance --exact r3.migration.running`.

## Expected behavior

"The held capture is the rest of the rounds: with the guest stopped, the driver takes the last set
into a Diff file, and the VMM merges its own diff into the same file. The seal encodes the file over
the rounds' chain as a pending encode" (`docs/node/memory/capture.md`, "The stop after rounds";
`docs/node/memory/README.md`, the Diff row). The target restores the published chain and runs.

## Actual behavior

```text
WARN agentrun_node::entry::archive: an archive's step failed sandbox=... error=checkpoint unavailable:
  art1-... holds no diff over its rounds        (once a second until the scenario's deadline)
r3.migration.running: the source empties and the target runs: not within 40000 ms
```

## Logs and evidence

Run 3 of the Cloud Hypervisor acceptance on x86_64, with the same symptom (a move that never ends):
`r3.migration.running`, `r3.evacuation` ("the drained node empties within its deadline"),
`named.rounds-differential`, `.restored` and `.restored-here` ("the source empties and the target
runs"), and `further.16-closure-export-import` ("the target holds the sandbox"). Only
`r3.migration.running` was read to its cause. `r3.migration.paused` ("the sandbox's archive is not
ready") and `r3.host-loss` (left `paused`) may share it. All of them pass on Firecracker on the
same host.

## Analysis

- `crates/vmm/firecracker/src/driver.rs` implements `memory_diff_layout` from its manifest
  (`manifest::memory_diff_of`); `crates/vmm/cloud-hypervisor/src/driver.rs` does not.
- Cloud Hypervisor's rounds copy each round's pages into the checkpoint's memory file at their
  offsets (`rounds.rs`), and its held capture after rounds writes the pages its dirty log holds since
  the last round. Whether that file is the Diff the design names (the regions back to back at their
  image offsets), and in which file, is the question an implementation must answer first. A
  `memory_diff_layout` that reports it, recorded in the sandbox manifest like Firecracker's, is the
  likely shape.

## Proposed next steps

Implement `memory_diff_layout` in the Cloud Hypervisor driver from its checkpoint manifest, for a
held capture after rounds. Add a driver test (rounds, then a held capture, then the layout) and
rerun `r3.migration.running` on Cloud Hypervisor.

## Acceptance criteria

- [x] `r3.migration.running`, `r3.evacuation` and `named.rounds-differential*` pass on Cloud
      Hypervisor on the x86_64 host.
      (run 5, and with the system and data directories apart at pool depth 0 and 2)

## Review against sandbox-lab (2026-12-08)

Sandbox-lab implements exactly what `docs/node/memory/capture.md` ("The stop after rounds") prescribes, and
AgentRun's VMM series already has every call it needs (`vm.memory-round`, a layer capture at offset 0):
- Rounds: each set kept as `rounds/NNNNNN.set` in the run directory (`crates/vmm/cloudhv/src/driver/rounds.rs:183-358`);
  a guest captured whole takes none.
- The held capture after rounds (`driver/capture.rs:119-175, 303-345, 424-458`): no memory layer, no cold
  pagemap; with the guest paused, a fresh sparse `memory-ranges` of the guest's size, the last set written
  into it (`take_round_of`), then `vm.snapshot` with `memory_layer_offset: 0` so the VMM adds only the pages it
  logged after the set. The manifest says form Diff and the round count taken before the stop.
- The counterpart of `memory_diff_layout`: `snapshot/memory.rs:12-90` `describe`.
- The counterpart of `over_rounds_plan`: `service/paged_memory.rs:1115-1131, 1207-1262` encodes one generation
  over the rounds' chain (`handoff_rounds.rs:365-395` refuses a record of another checkpoint or round count).
- Rollback: `resume_held` gives back the diff's data runs as a set, then every round's set.

Verdict: sandbox-lab is better; porting it conflicts with nothing in AgentRun's design.

Port: a `MemoryPlan::RestOfRounds` (form Diff, no zero baseline) in `crates/vmm/cloud-hypervisor/src/capture.rs`;
in `ops.rs` `capture`, choose it for a held capture with rounds taken, keep the round count before the stop,
take the last set into the new file inside the stop, send the snapshot at offset 0; let `manifest.rs`
`memory_layout_of` accept Diff; add `memory_diff_layout` in `driver.rs`; give back the file's data runs in
`resume_held`; refuse a bare Diff restore not over a chain. Trap: do not record `round.owned` as the set's runs
alone, or the encode drops the pages the VMM merged. Then rerun `r3.migration.running`.

## Fix (2026-12-08)

Ported sandbox-lab's mechanism (it is what `docs/node/memory/capture.md`, "The stop after rounds",
prescribes); every call it needs was already in the series. Node code is unchanged: `over_rounds_plan`
and the stop's encode already did the right thing once the driver names the diff.

- `crates/vmm/cloud-hypervisor/src/capture.rs`: `MemoryPlan::RestOfRounds` (form Diff, no zero
  baseline, target `memory-ranges` in the checkpoint made `create_new` and sparse at the saved memory's
  size, lent at offset 0). `plan` takes `after_rounds` and chooses it for a held capture while sets are
  held, whatever form was asked, only over the dirty log the rounds started; any other Diff is refused.
- `ops.rs`: `take_round` is split into `take_set` (journal, cold first round, the take) and `copy_set`;
  `capture` keeps the round count before the stop, and inside the stop takes the last set into the diff
  (`take_last_set`, refused where the saved ranges are not the file's size) before `vm.snapshot`. The
  checkpoint gets no `round.owned`, so the encode reads the file's data runs, the VMM's merged pages among
  them (the trap the review named). The manifest records `rounds` only for this plan (it recorded the
  lifetime count for every capture before). `resume_held` of a diff journals the file's data runs (whole
  pages, `rounds::runs_of_file`) as one more set and gives every set back while the guest is stopped; a
  VM that cannot take them back does not run. A failed capture after rounds gives the rounds back (the
  diff's runs first where the snapshot was asked): the node removes its rounds record on that failure,
  and a later handoff's first round would otherwise miss those pages. A restore of a Diff checkpoint that
  maps the checkpoint's own file (an image of it, or the base of layers, compared by device and inode) is
  refused before a VMM is taken; a device, or an image of the whole chain, is accepted.
- `rounds.rs`: the sets live in the VM's journal `<run dir>/rounds/NNNNNNNN.set` (`0700`), not in the
  round's directory. Found on the way: `hold_at_stop` removes the rounds' directories right after the held
  capture, so `resume_held` could not open the sets and a rolled-back running handoff never ran again on
  Cloud Hypervisor. An adoption reads the journal (an unreadable one refuses the adoption, as Firecracker
  does), so a recovery's give back loses no set.
- `manifest.rs`: `memory_layout_of` accepts Diff with the image's size check; `driver.rs` implements
  `memory_diff_layout` from it, and `takes_rounds` answers false for shared memory or a guest with no
  baseline (restored by a copy).

Design pages: `docs/vmm/cloud-hypervisor.md`, "Memory rounds" (rows Journal, Who takes rounds, The stop
after rounds, Rollback, Restore).

Readings taken: the round count in the manifest is the sets held before the stop (informational; the
node checks its own record). The diff's set is appended after the rounds' sets rather than given back
first as in sandbox-lab: a give back is an OR into the log, so order does not matter, and one path then
serves both the rollback and the failed stop.

Tests: `cargo test -p agentrun-vmm-cloud-hypervisor` (macOS and the x86_64 VM) and clippy `-D warnings`.
New: `capture::a_diff_is_refused_but_as_the_rest_of_rounds`,
`the_rest_of_rounds_is_a_new_diff_at_offset_0_over_no_baseline`,
`manifest::an_image_a_diff_or_layers_have_a_layout_of_the_saved_ranges`,
`rounds::{an_adoption_finds_the_journal_s_sets_oldest_first, a_file_s_set_is_its_data_runs_in_whole_pages}`;
in `tests/driver.rs` (the fake VMM now records each set given back):
`a_held_capture_after_rounds_is_their_rest_in_a_diff_over_them` (rounds, then a held capture: the layout
is Some, the file holds the last set's page and the VMM's, no `round.owned`; the rollback gives back
three sets and runs the guest), `a_failed_capture_after_rounds_gives_them_back_and_leaves_no_diff`,
`a_restore_refuses_a_diff_over_no_chain`, `a_guest_with_no_baseline_takes_no_rounds`,
`an_adopted_vm_finds_the_sets_its_journal_holds`. The acceptance criteria need the x86_64 host.

## References

- `crates/runtime/node/src/entry/publish.rs` (`over_rounds_plan`)
- `crates/vmm/driver/src/driver.rs` (`Driver::memory_diff_layout`)
- `crates/vmm/cloud-hypervisor/src/driver.rs` (`takes_rounds`), `crates/vmm/cloud-hypervisor/src/rounds.rs`
- `crates/vmm/firecracker/src/driver.rs` (`memory_diff_layout`)
- Issues 0001, 0064, 0066

## Verification (2026-12-08, run 5)

Run 5 on the x86_64 KVM host (2026-12-08, the working tree of issues 0053 to 0074, the kit rebuilt with Cloud Hypervisor patch 0035): full acceptance with one worker, Cloud Hypervisor 73 passed, 0 failed, 51 ignored in 15 min 41 s (run 4: 54 passed, 18 failed); Firecracker 73 passed, 0 failed, 51 ignored in 18 min 56 s. Each ignored scenario names its reason (simulated backend only, or not built yet). Scoreboards `results/{ch,fc}-run5.json` under the host's run directory.
