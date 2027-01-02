# Memory: decisions and difficulties

| Field | Value |
|---|---|
| Status | Informative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The architecture-defining decisions of guest memory (layers over a shared base, the run cap and joins, written pages from pagemap then the dirty log, direct-I/O captures, a pause that answers after its write, restores from local files or a memory device with the pager off, the page cache policy), and the analysis of the problems that cost most to get right |
| Owner area | decisions |
| Depends on | [decisions/README.md](README.md#how-to-read-a-record), [node/memory/README.md](../node/memory/README.md), [provenance.md](../provenance.md#measurements) |

Evidence is sandbox-lab's records DR-11, DR-79, DR-356, DR-389, DR-407, DR-408, DR-416, DR-419, DR-427, DR-435, DR-444, DR-456, DR-461,
DR-467, DR-476 and DR-488, and its issues 088, 094, 471, 483, 526, 528, 530, 533, 534, 535, 539, 540 and 541. Numbers are from its shared lab host unless a row says otherwise.

## Decisions

### MM-1. Layered memory over one shared template base

| Field | Record |
|---|---|
| Problem | Each template's base must sit in the page cache once a host; a pause must write only the pages written since the restore; a fully local restore must need no other process |
| Baseline | A restore maps the template's memory file privately and the checkpoint's own pages over it in runs ([node/memory/layers.md](../node/memory/layers.md)) |
| Alternatives | A reflink clone for each resume (the clone's cost and a filesystem that clones); a pager for remote parts (each run registered alone, private pages, `userfaultfd` cannot register a file mapping); a flat image for each checkpoint (copies template pages); copying a whole remote part in the pause (hundreds of MiB inside the stop); a run table derived at restore (walks every page on the restore path) |
| Cost | Two mappings and about 0.45 KB of kernel memory a run (M-3); contention on the base's mapping lock in a burst (MM-D3) |
| Failure | A base evicted between plan and lease fails the restore as retryable (`artifact_unavailable`); a node of an older build refuses chains past 1,024 runs, which fails closed |
| Evidence | DR-408: a resume took 33 to 64 ms against 82 to 117 ms with a clone, and a burst of 16 resumes added 1 MiB of page cache against 515 to 527 MiB (shared host, arms compare only) |
| Qualification | A model test that every memory layer and hold reads what the guest wrote; the paged-checkpoint drill of an 8 GiB guest |
| Reversal | Copy-on-write memory slots, or a vectored mapping call, that remove per-run mappings |

### MM-2. A run cap that grows with memory, joins of 4 pages, restores mapped in pieces

| Field | Record |
|---|---|
| Problem | Each run costs restore time and mappings; a fixed cap made large guests with scattered writes copy tens of GiB at a seal |
| Baseline | Cap `max(1024, memory / 4 MiB)` runs; gaps of at most 4 pages joined below the cap, none in a handoff's downtime; a restore maps in pieces, with or without layers; the load is told the base's data runs, so its VMM seeks nothing; a layered publication keeps the runs its seal planned ([node/memory/layers.md](../node/memory/layers.md)) |
| Alternatives | 1,024 at every size (25 to 34 GiB copied at 64 GiB, M-4); a constant of 65,536 (an 8 GiB guest restores slower); a copy of the base for each guest (density); joins of 8 (twice the copy for few runs fewer) |
| Cost | About 3.5 us of restore and 0.45 KB a run (M-3); about 0.9 ms more a GiB |
| Failure | The largest guest a node maps is bounded by `vm.max_map_count` |
| Evidence | Issues 533 and 534; DR-408 (amended 2026-11-27), DR-476; M-2 to M-7, M-271 to M-275. Seen 2026-11-27 on a host no other guest used: the load is 103 to 106 ms of a 120 ms restore at 1,000 at once, on the base lock, for 186 pieces |
| Qualification | Cap and join tests; a held-migration drill with no joins; the layered burst of 1,000 restores over one base |
| Reversal | Measured kernel memory per run past 1,024. The second condition, a real burst on a quiet host bound by the base lock, is met (M-271, M-273): the next step, a seal join larger than 4 pages, is an open choice of the owner ([open-questions.md](open-questions.md)) |

### MM-3. Written pages from pagemap until the first capture after which the guest runs on, then KVM's dirty log

| Field | Record |
|---|---|
| Problem | A capture must hold exactly the pages written since its base, without walking all memory in the pause and without the dirty log's cost on guests that never run on |
| Baseline | Pagemap until a capture after which the guest runs on; KVM's dirty log after it; a pager-served guest always on the log ([node/memory/capture.md](../node/memory/capture.md#first-and-later-captures)) |
| Alternatives | The dirty log always (KVM maps 4 KiB pages: an agent's wait 3.83 against 3.08 ms); the whole pagemap in the pause (refused for its cost a GiB); pagemap forever (layers of a GiB or more and long stops); asynchronous write protection of `userfaultfd` (every VMM would hold one; refused for availability); `/proc` soft-dirty bits (miss writes `io_uring` makes through pinned pages) |
| Cost | Linux 6.7 or later; 4 KiB mappings after the switch |
| Failure | A switch whose scan failed lost pages until the switch moved back to pagemap; a booted guest that never moved to the log wrote everything since boot in each stop (both fixed) |
| Evidence | DR-389, DR-427: a run-on capture's stop 53 and 55 ms against 427 and 647 ms, its layer 44.5 to 45.5 MiB against 1,332 MiB |
| Qualification | Tests that a failed scan after the switch leaves the VM on pagemap with its pages, and that a run-on guest moves to the log |
| Reversal | Hosts below 6.7, or the owner accepting a `userfaultfd` in every VMM |

### MM-4. A capture writes with direct I/O, and a pause answers after its write

| Field | Record |
|---|---|
| Problem | A capture's page cache must not be charged twice to a guest's cgroup; a pause's answer must state a fact |
| Baseline | The VMM writes a capture with `O_DIRECT` in at most 16 MiB writes, and answers only after the write ([node/memory/capture.md](../node/memory/capture.md#the-paused-capture)) |
| Alternatives | Buffered writes (2 of 6 scratch-disk runs were killed for memory; kept as `buffered` for slow disks); a deferred dump that answers before the memory is written (a fast pause, but its answer would precede the fact it states) |
| Cost | Each written run is one synchronous direct write inside the stop (M-30) |
| Failure | Under buffered writes with no room, a capture is slow or killed |
| Evidence | DR-419, DR-407 |
| Qualification | Capture room tests |
| Reversal | A quiet-host measurement where the write dominates the stop after rounds |

### MM-5. A restore maps local files or a shared memory device; the pager is off by default

| Field | Record |
|---|---|
| Problem | Restores must share pages and start without a user-space fault server on the path |
| Baseline | A restore maps the base file and local layers, or a ublk memory device for remote parts ([decisions/ublk.md](ublk.md)); the `userfaultfd` pager is off by default, and where it is on it serves only a host that has no device ([node/memory/layers.md](../node/memory/layers.md#when-a-pager-serves)) |
| Alternatives | A pager (private anonymous pages share no cache; every VMM holds a `userfaultfd`; Cloud Hypervisor has none); an eager or copied restore |
| Cost | A device restore is slower than a restore over filled local parts (M-31) |
| Failure | A device read error fails that access with `EIO`; a failed queue ends its members |
| Evidence | DR-408, DR-435, DR-456 (1,000 restores read 63 GiB of read-around, so random advice is used while at least 10 restores are unanswered) |
| Qualification | The restore burst |
| Reversal | A use of the pager the owner keeps open |

### MM-6. No KSM, no hugetlbfs; the page cache is not dropped by default

| Field | Record |
|---|---|
| Problem | Density without new side channels or lost sharing |
| Baseline | Sharing comes only from mapping one base inode a template a host; `drop_page_cache` defaults to false ([node/memory/capture.md](../node/memory/capture.md#page-cache-policy)) |
| Alternatives | KSM (CPU cost and a side channel between tenants); hugetlbfs (stops copy-on-write sharing and makes each fault 2 MiB); dropping the page cache at each capture (spared no byte: free page reporting gives the pages back seconds after the stop, and each restored guest copies its files again) |
| Cost | A restored guest's reclaim gives back the page cache its snapshot brought without freeing host memory, once its own file pages grow 16 MiB above its build's floor (MM-7); cold anonymous pages stay resident with no swap |
| Failure | — |
| Evidence | Issue 094; DR-467 (amended 2026-11-14); issues 526, 528, 530 |
| Qualification | Host memory in the restore burst |
| Reversal | Free page reporting that settles before the stop |

### MM-7. A startup build stops its guest's reclaim before its snapshot

| Field | Record |
|---|---|
| Problem | A snapshot captured while the guest's DAMON reclaim runs makes every guest restored from it run the reclaim at once: each faults in and copies the reclaim's page metadata, and gives back the snapshot's page cache, which frees no host memory |
| Baseline | `stop_reclaim` is the last reclaim step of every startup build; the agent records the file-page floor and holds the reclaim stopped until the next reseed; a restored guest starts it when its own file pages grow 16 MiB above the floor ([node/memory/README.md](../node/memory/README.md#guest-reclaim), [guest/linux-agent.md](../guest/linux-agent.md#start)). A startup build needs an agent of wire minor 1.3 or later: the control process fails the build of an older agent before it sends the step, so the wire keeps its rule that each end sends only what the lower minor defines |
| Alternatives | The pacer alone (it stops only after the reclaim's age plus two looks, well after a build's snapshot); a reclaim that starts later after every restore (every restored guest pays a timer); no reclaim in templates (cold file pages stay); a stop only where the template asks (every template would have to know); the stop in the backend (the guest owns its kernel's reclaim) |
| Cost | One step of 0.6 to 1.1 ms a build; one relaxed store a reseed |
| Failure | A stop that fails or overruns its budget fails the build, never the template's later restores |
| Evidence | DR-488 and DR-444 (amended). The benefit, fewer faults in restored guests, rests on a trace whose revision is not recorded; it is not measured |
| Qualification | A test that a restored guest starts no reclaim below 16 MiB of growth; a trace of a restore of a snapshot built with the stop (owed, [implementation/benchmarks.md](../implementation/benchmarks.md)) |
| Reversal | A measured restore that shows no fewer faults in reclaim code |

### MM-8. A load is told its base's data runs

| Field | Record |
|---|---|
| Problem | A VMM that seeks a base's holes at each load issues about a hundred seeks under the inode lock that every link of the base takes exclusively; in a burst of one template the seeks queue behind each other |
| Baseline | The control process finds a file's data runs once, keeps them by device and inode with size and time, and names them in each load; the VMM checks them and seeks nothing ([node/memory/layers.md](../node/memory/layers.md#data-runs-of-the-base)) |
| Alternatives | Seeks in the VMM (the lock); runs recorded in the template's manifest (a format change for each template, and a stale record after a rebuild); a hole map file beside the base (a second file to keep in step); no anonymous holes (zero pages charged to each guest) |
| Cost | One `stat` a restore; at most 64 MiB of control-process memory by construction, a few KiB a template in practice |
| Failure | A `stat` or seek error fails the restore before the load; a list the VMM finds wrong refuses the load |
| Evidence | DR-476 (amended for Cloud Hypervisor); M-269, M-270 |
| Qualification | A test that a list out of order, overlapping, empty-run or past the end refuses the load; the burst of 1,000 creates of one template on each backend |
| Reversal | A kernel call that maps a sparse file's holes as anonymous memory in one mapping |

## Difficulties

| Problem | Why it is hard | What went wrong in sandbox-lab | The answer | Test | Residual risk |
|---|---|---|---|---|---|
| MM-D1. A consistent cut of device writes | Device queues mark pages from their own threads while a harvest reads the record | The harvest scanned the record and then cleared it: 16,094 of 32,768 marks were lost in a test, so a target ran with stale pages | Take and clear each word atomically; commit used rings before the harvest | A test that a page another thread marks during harvests is in one set | Cloud Hypervisor's first round clears with a plain reset, justified by its later pagemap scan |
| MM-D2. An unanswered harvest | A harvest may still be written after its timeout | A harvest past 2 s was treated as not applied, and its late set overwrote the next one | An unanswered harvest is indeterminate; its directory is kept until it settles | A test that a harvest with no answer keeps its file for the set written late | — |
| MM-D3. Large guests with scattered writes | The cost of a run grows with memory; the base's mapping lock is taken about three times a run | At a cap of 1,024: 25 to 34 GiB copied and 11 to 19 s seals at 64 GiB; a burst of idle checkpoints asks more runs a second than one base passes | MM-2; restores mapped in pieces; data runs told (MM-8); runs kept whole in a publication | Cap tests; the pieces bench; the layered burst | A burst of 1,000 restores over one base still spends about 100 ms of each load on the base lock for 186 pieces (M-273); the stop still costs about 15 us a run (M-30); real tenants' write patterns unknown |
| MM-D4. Pages given back during rounds | A removal record covers the whole run | — | No round and no stop after rounds records a page as given back; a freed page reads its older content on the target ([node/memory/README.md](../node/memory/README.md)) | The rounds differential | A per-round removal record needs a watermark of the removal journal (not designed) |
| MM-D5. A transient seal failure | A seal may meet a transient preparation error | A transient error ended the sandbox | Three seal attempts for a retryable preparation | A test that a pause whose preparation fails once seals on a later attempt | — |
| MM-D6. Memory density | Every charge a restore makes counts to a guest's cgroup | Zero pages of holes charged 940 MB to one restore; a page cache double charge killed guests; a second reconciliation removed every idle flat image | Holes mapped as anonymous memory; direct I/O; reconcile once | Catalog and restore tests | Issues 526, 528 and 530 open |
| MM-D7. Why tests missed these | Single-thread harvest tests, each operation once, one delta root, one fault point | The defects above passed sandbox-lab's tests | Guest-written stamps checked after every capture and restore, a rounds differential with a multi-queue drive, kill points ([implementation/acceptance.md](../implementation/acceptance.md#rounds-differential)) | The guest self-check | Until those run, a lost page is found only when a guest reads it |
