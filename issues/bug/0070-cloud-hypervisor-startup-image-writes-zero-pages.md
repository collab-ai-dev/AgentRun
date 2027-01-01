---
id: 70
title: "A Cloud Hypervisor startup image writes the guest's zero pages as data: its base is not sparse where the design says a page that reads as zero is a hole"
type: bug
labels: [type/bug, area/vmm, area/node, priority/p2, needs/x86-kvm]
status: closed
opened: 2026-12-08
closed: 2027-01-01
milestone: M8
resolution: "fixed in 3f4aae89"
---

## Summary

The design says a template base, a startup build's Image capture, leaves "a written page that reads
as zero, such as one the startup shed gave back" as a hole. Firecracker does this with
`mem_file_skip_zero`. Cloud Hypervisor's capture over a zero baseline skips only pages mapped to the
host's shared zero page. A page the guest wrote that now reads as zero is written as data. On the
x86_64 host a 512 MiB Cloud Hypervisor startup build held 116 MiB of data in 131 MiB allocated,
about 15 MiB of zero pages. Every restore of it charges those pages, and the shed's gain shrinks.

## Environment

- Host: x86_64 bare-metal KVM, kernel 7.0, Ubuntu 26.04; Cloud Hypervisor v55 with AgentRun's
  series; the working tree of issues 0063 to 0066.

## Steps to reproduce

1. A Cloud Hypervisor kit on x86_64.
2. `acceptance --exact r1.startup.shed --nocapture`.

## Expected behavior

The build's memory file allocates no more than its data pages plus 1 MiB
(`docs/node/memory/README.md`, the Image row; the scenario's check).

## Actual behavior

```text
a startup build with steps [] holds 29905 pages of data (116 MiB) in 131 MiB allocated
r1.startup.shed: the startup build on node-a holds 29905 pages of data in 138153984 bytes allocated:
  its zero pages take blocks
```

The same scenario passes on Firecracker on this host (114 MiB, then 53 MiB after the shed).

## Logs and evidence

As above. Before the working tree's harness fix the scenario found no memory file at all: it looked
only for Firecracker's `memory.*` names, and Cloud Hypervisor's is `memory-ranges`
(`crates/tools/bench/tests/acceptance/r1.rs`, `is_memory_file`).

## Analysis

`docs/vmm/cloud-hypervisor.md` ("Cold private guest") specifies a capture of "present and swapped
pages but the zero page", meaning the shared zero page by the pagemap. The series has no
counterpart of Firecracker's `mem_file_skip_zero` (`docs/vmm/firecracker.md`), which reads each named
page once and leaves one that reads as zero a hole. The backend-neutral Image row requires that.

## Proposed next steps

Add a skip-zero write to the Cloud Hypervisor series' snapshot of a new image file: the caller
asserts the file is new, so its holes read as zero, and a page that reads as zero stays a hole.
Ask it for an Image only, never for a layer, where a hole means the page beneath. Then rerun
`r1.startup.shed` on Cloud Hypervisor.

## Acceptance criteria

- [x] `r1.startup.shed` passes on Cloud Hypervisor on the x86_64 host.
      (run 5)

## Review against sandbox-lab (2026-12-08)

Sandbox-lab has no counterpart: its patch 0017 takes present or swapped anonymous pages and 0022 drops only
the shared zero page (`PAGE_IS_PFNZERO`), both already in AgentRun's series (`Find::NotZero`). Its
`image_writer` and `docs/architecture/node/vmm.md:739-743` accept written zeros in a base; it drops zero pages
only when it flattens memory for the remote format (`crates/runtime/remote/src/flatten.rs`). AgentRun's
Firecracker `mem_file_skip_zero` (its patch 0034) is AgentRun's own.

Why the zeros remain (inferred): pages reported free are `MADV_DONTNEED`ed and not present, so the scan
skips them; what is left is present pages the guest wrote zeros to (`__GFP_ZERO` allocations, page tables,
zeroed buffers, free blocks below the reporting order). Only reading the content finds them. The data size
matches Firecracker's (116 against 114 MiB), which fits a guest-side cause that Firecracker's skip hides.

Verdict: AgentRun's design (a page that reads as zero is a hole) is better than sandbox-lab's for density and
for a restore's page cache; Cloud Hypervisor lacks the mechanism.

Recommendation: a VMM option `memory_skip_zero` in the series, accepted only with `memory_zero_base` at offset
0 into a new file, used by the node for `MemoryPlan::ZeroImage` only: split each placed run into non-zero
sub-runs, keeping 4 KiB alignment and the 16 MiB write bound (about 10-20 ms for 116 MiB, on a build). Never
for a layer. Write it into the "Cold private guest" row of `docs/vmm/cloud-hypervisor.md`. The alternative,
punching zero pages at the startup seal, which already reads the whole image, would serve both backends without
a patch but contradicts "the VMM leaves it unwritten".

## Fix (2026-12-08)

VMM side (working tree): Cloud Hypervisor patch 0035
(`upstream/patches/cloud-hypervisor/0035-vmm-a-capture-into-a-new-image-leaves-zero-pages-as-.patch`, logic in
`vmm/src/memory_manager/capture/zero_pages.rs`) mirrors Firecracker's `mem_file_skip_zero`:
- `PUT vm.snapshot` takes `memory_skip_zero: bool` (default false), refused with 400 unless
  `memory_zero_base: true` and `memory_layer_offset: 0`. Advertised as the feature `memory_skip_zero`.
- Each page the zero-baseline capture would write is read once in memory up to its first non-zero byte; a
  zero page is left unwritten (a hole); the other runs are written as before, direct, at most 16 MiB a write.
- Reading taken: "a new file" is checked, not trusted: one `SEEK_DATA` over the memory's range must find no
  data, and a filesystem that cannot report holes fails the capture (before the baseline is installed).
- Tests: `python3 scripts/upstream.py test cloud-hypervisor` on the x86_64 host, 135 tests in 42 selections,
  six of them new; `upstream.py check` passes. `docs/vmm/cloud-hypervisor.md` ("Cold private guest", features,
  the snapshot call) changed.

Node side (`crates/vmm/cloud-hypervisor`):
- `api/model.rs`: `SnapshotBody.memory_skip_zero` (left out when false).
- `capture.rs`: `MemoryPlan::skip_zero` is true for `ZeroImage` alone, a cold private guest's capture into
  `memory-ranges` made `create_new` and sized with `set_len`; `snapshot_body` sends it only with a target
  lent. Never for a layer (`Layer`, with or without a zero baseline) or the diff of the rest of a
  handoff's rounds (issue 0068's `RestOfRounds`), where a hole means the page beneath.
- `features.rs`: `memory_skip_zero` is a required feature (21); a binary without it is refused at start.
- Tests: `capture::{a_zero_image_is_made_empty_at_the_guests_size, a_layer_is_the_unsealed_writer_at_its_payload_offset, a_plans_form_and_baseline, the_rest_of_rounds_is_a_new_diff_at_offset_0_over_no_baseline}`,
  `api::model::tests::bodies_name_only_what_the_node_sets`,
  `features::a_binary_that_cannot_leave_zero_pages_as_holes_is_refused`, and `tests/driver.rs`
  `a_snapshot_pauses_captures_cuts_and_resumes` (the body names `memory_skip_zero: true`; the fake VMM
  refuses it without a zero baseline at offset 0). `cargo test` and clippy on macOS and the x86_64 VM.
- The design already said this (`docs/vmm/cloud-hypervisor.md`, "Cold private guest", features, the
  snapshot call); no page changed for the node side. `r1.startup.shed` needs the x86_64 host.

## References

- `crates/vmm/cloud-hypervisor/src/capture.rs` (`snapshot_body`, the zero baseline)
- `docs/node/memory/README.md` (Image), `docs/vmm/firecracker.md` (`mem_file_skip_zero`)
- `crates/tools/bench/tests/acceptance/r1.rs` (`startup_shed`, `is_memory_file`)
- Issues 0011, 0064

## Verification (2026-12-08, run 5)

Run 5 on the x86_64 KVM host (2026-12-08, the working tree of issues 0053 to 0074, the kit rebuilt with Cloud Hypervisor patch 0035): full acceptance with one worker, Cloud Hypervisor 73 passed, 0 failed, 51 ignored in 15 min 41 s (run 4: 54 passed, 18 failed); Firecracker 73 passed, 0 failed, 51 ignored in 18 min 56 s. Each ignored scenario names its reason (simulated backend only, or not built yet). Scoreboards `results/{ch,fc}-run5.json` under the host's run directory.
