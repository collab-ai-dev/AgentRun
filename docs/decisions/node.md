# Node: decisions and difficulties

| Field | Value |
|---|---|
| Status | Informative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The architecture-defining decisions of the node's control process (its store in boot-scoped shards, a capacity ledger beside the writer, admission without durable writes, restart with kept listeners, overcommit and pressure, incarnation and sequences, warm stock, resize), and the analysis of the problems that cost most to get right |
| Owner area | decisions |
| Depends on | [decisions/README.md](README.md#how-to-read-a-record), [node/README.md](../node/README.md), [provenance.md](../provenance.md#measurements) |

Evidence is sandbox-lab's records DR-03, DR-30, DR-31, DR-33, DR-45, DR-57, DR-58, DR-65, DR-67, DR-72, DR-77, DR-84, DR-98, DR-99, DR-160,
DR-169, DR-183, DR-191, DR-214, DR-275, DR-282, DR-355, CP-DR-40, CP-DR-64, CP-DR-65, CP-DR-69, CP-DR-86, CP-DR-108, CP-DR-143 and CP-DR-144, and
its issues 183, 402 and bugs 213, 468, 477, 482.

## Decisions

### ND-1. The node store: shards for one boot, one node database, no fsync barrier

| Field | Record |
|---|---|
| Problem | SQLite gives one writer a database: at 32 threads the writer was held 93 % of the time, and a hold doubled from 46 to 92 us; the hold was CPU work (tmpfs changed nothing) |
| Baseline | Sandbox rows in shards that live for one boot (`synchronous=OFF`), removed unread after a reboot; the node database (`OFF`) for artifacts, templates, identity and drain; at most 4 background step permits; bodies compressed outside locks; live rows held decoded in memory; SQLite built without its process-wide mutexes ([node/store.md](../node/store.md)). The holds of checkpoints and the records of disk versions are files beside their hard links and no rows: they end with the links, and they too live for one boot |
| Alternatives | tmpfs (the node can neither bound nor reclaim that memory, and a full tmpfs closes admission); moving paused rows between databases (two more holds and the store's most complex code); the node database at `NORMAL` with a checkpoint connection that syncs as its writer (its checkpoints were 60 of 335 syncs of a burst, each closing the volume's journal for every writer); no checkpoint while starts run (the log of a burst grows past 100 MiB); the store on a volume of its own (a deployment's choice the node cannot require) |
| Cost | A host power loss loses that boot's sandboxes, by design, and can leave the node database unreadable: the operator then removes the store and the node rejoins holding nothing. No commit and no checkpoint syncs a file: a checkpoint connection takes its writer's level |
| Failure | A shard of another boot or instance is removed unread |
| Evidence | DR-355: a create's median fell from 3.74 to 0.32 ms at 32 threads and from 39.5 to 3.93 ms at 256 (M-42); DR-03, DR-31, DR-65; DR-484 and issue 544: with nothing synced, journal commits in 10 s of a burst fell from 30-128 to 1-2 and the bursts answered 98.9 to 100 % of creates within 1,000 ms (M-283) |
| Qualification | The node store bench; a test that a create, a pause and a local resume hold the writer within their budget |
| Reversal | A product promise that sandboxes survive a host power loss |

### ND-2. One capacity ledger beside the writer; offers in memory; no async worker takes the writer

| Field | Record |
|---|---|
| Problem | A burst of restores queued the store's one mutex for 1 to 12 s; the writer was taken on the async runtime's workers |
| Baseline | Lock order writer, then ledger; an admission holds its room in flight until its commit; offers, releases and exits take only the ledger; one blocking budget of named terms bounds every blocking call ([node/admission-and-capacity.md](../node/admission-and-capacity.md#the-capacity-ledger)) |
| Alternatives | The ledger inside the store's lock |
| Cost | — |
| Failure | — |
| Evidence | DR-45, DR-57, DR-183, DR-191, DR-214, DR-275; issue 183; bug 213; ND-9 for the start bound |
| Qualification | Tests that room in flight counts against an offer until it ends; a lint that refuses the writer on an async worker |
| Reversal | None |

### ND-3. A start writes nothing durable before it is admitted; its failure paths are ownership guards

| Field | Record |
|---|---|
| Problem | A refused or failed create must leave no row, mount, network slot or reservation |
| Baseline | Guards give back the row and the reservation when dropped, and are kept only where a VM may exist ([lifecycle/create.md](../lifecycle/create.md)) |
| Alternatives | A durable intent before admission |
| Cost | None measured |
| Failure | — |
| Evidence | DR-67 |
| Qualification | Create failure tests at each step |
| Reversal | None |

### ND-4. A restart keeps its listeners, recovers in phases, and quarantines only on a sandbox's own evidence

| Field | Record |
|---|---|
| Problem | A control process restart must refuse no connection, decode as retryable for every client, and end no healthy guest |
| Baseline | Listeners pass through the service manager's descriptor store; every route answers `503` with `Retry-After` in its own contract's error shape until inventory ends; inventory, settling (16 guests at a time, 30 s), then serving; a VMM is adopted only under a verified owner lease ([node/restart-and-adoption.md](../node/restart-and-adoption.md)) |
| Alternatives | Closing listeners across a restart; one internal error shape |
| Cost | Recovery time grows with hung guests |
| Failure | The first `503` used the internal shape, which the SDK decodes strictly: users saw a decode failure. An interrupted create kept its network and stopped recovery |
| Evidence | DR-72, DR-77; bug 468 |
| Qualification | The continuity drill; the bug 468 regression test |
| Reversal | None |

### ND-5. Overcommit factors, a measured-memory start gate and four pressure levels

| Field | Record |
|---|---|
| Problem | Density: an idle restored guest uses a few MB of host memory, far below what it was sold |
| Baseline | Each logical CPU sells as 20 vCPUs and each MiB as 8; a start reserves `min(start_reserve, guest memory)` of measured headroom with one compare-and-swap; pressure ranks a node lower and never excludes it ([node/admission-and-capacity.md](../node/admission-and-capacity.md)) |
| Alternatives | No overcommit; a second ceiling; excluding a node under pressure |
| Cost | Working sets that grow can exhaust a node; the guard and pressure levels answer |
| Failure | — |
| Evidence | DR-160: 478 restored guests idled and ran tool calls on a 503 GiB, 240-CPU host; the 479th was refused for CPU at a factor of 4, so the factor became 20 (M-43); DR-84, DR-169, CP-DR-40, CP-DR-86 |
| Qualification | The density population |
| Reversal | Growing working sets (the node accepts factors from 1 to 16 for memory) |

### ND-6. Incarnation from the host's boot; sequences above a leased floor; the incarnation fence first

| Field | Record |
|---|---|
| Problem | A restart must never emit a lower revision under the same incarnation; a stale scheduler must never reach admission |
| Baseline | No database counter: sequences derive from the clock above a leased floor; the incarnation fence is checked before admission, the store or a VMM ([node/control-process.md](../node/control-process.md#node-identity)) |
| Alternatives | A durable counter on the hot path |
| Cost | — |
| Failure | — |
| Evidence | DR-30, DR-33, DR-58 |
| Qualification | Fence tests |
| Reversal | None |

### ND-7. Warm stock is a sandbox its node owns; a take is the create's own attempt

| Field | Record |
|---|---|
| Problem | Warm creates without a coordinator and without a stock ID anyone holds |
| Baseline | A successful take queues one refill on its own replica; the admin worker's controller is a level-triggered fallback; stock is built by one direct attempt at low pressure; one epoll thread watches idle VMMs; a frozen subset releases its running capacity ([node/warm-stock.md](../node/warm-stock.md)) |
| Alternatives | A controller-first refill (it waited a round, and one silent node stalled every tenant's refill; one- and two-node cells never held stock) |
| Cost | Approximate across replicas |
| Failure | Creates of one stock key in one round all went to one node (the drill failed 3 of 5 runs); a replacement went to a node a take had not emptied |
| Evidence | DR-98, DR-99, CP-DR-64, CP-DR-65, CP-DR-69, CP-DR-144; bugs 477 and 482 |
| Qualification | The warm acceptance of the cell; a test that a replacement goes where a take emptied before its report says so |
| Reversal | None |

### ND-8. A resize is a journaled operation that charges before a grow and gives back after a shrink

| Field | Record |
|---|---|
| Problem | Resizing must never oversell a host and must bound its cost |
| Baseline | A grow is refused while draining or above normal pressure; a resize takes at most 60 s; its maxima are named at create ([lifecycle/resize.md](../lifecycle/resize.md)) |
| Alternatives | Growing without a charge |
| Cost | Each maximum costs the host: a thread a maximum vCPU, bitmaps a GiB of the growable region |
| Failure | — |
| Evidence | CP-DR-108, CP-DR-143, DR-282 |
| Qualification | Resize tests |
| Reversal | None |

### ND-9. One bound on the guests a node starts at once, sized to the host's CPUs

| Field | Record |
|---|---|
| Problem | Three entries each had their own bound: the starts lane (32), the restore gate (1,024) and 16 placement workers. A node on 240 CPUs could run 240 placed creates beside 1,024 restores, and a placed burst ran 16 at a time while each create waited about a second for a place |
| Baseline | Every start of a guest but a startup build holds a place of the starts lane; the lane's built-in size is one place for each CPU, from 32 to 256, and placement workers number the same; the restore gate only counts admitted restores, and an admitted restore waits for a place holding no thread; a placement channel never drops a create's end, and a state report waits in a queue of one ([node/control-process.md](../node/control-process.md#threads-and-bounds), [contracts/placement.md](../contracts/placement.md#the-channel)) |
| Alternatives | Kept blocking threads (no gain at this bound, 150 to 400 MiB more); an engine that blocks no thread (saves 1 to 5 ms of CPU wait a create, answers a burst no sooner); a bound of 1,024 starts (the worst tail); 16 placement workers (a placed burst ran at a quarter of the speed) |
| Cost | 333 resident threads at 240 workers against 108 at 16; the control process held 175 to 229 MiB after a placed burst, against 109 to 158, and 351 to 511 MiB after a burst at 256 starts. The owner accepted a few hundred MiB. The two counts follow the CPUs, against the brief's rule of fixed defaults (conflict C-13 of [register.md](register.md)) |
| Failure | A full frames queue ends the channel; the scheduler asks for each create it has no end of |
| Evidence | DR-183 (amended 2026-11-22 and 2026-11-25), issues 548, 553 and 554 (M-287 to M-290) |
| Qualification | The placed-burst bench at 16 workers and at the built-in count; the restore-route burst |
| Reversal | A host whose creates' own timelines fall below the few milliseconds a thread waits for a CPU |

## Difficulties

| Problem | Why it is hard | What went wrong in sandbox-lab | The answer | Test | Residual risk |
|---|---|---|---|---|---|
| Node store writer contention | SQLite gives one writer a database | A mutex queued 1 to 12 s; the writer ran on async workers; the writer held 93 % of the time; a first shard design on tmpfs was rejected by the owner | ND-1, ND-2 | The writer budget test; the lint | Four permits not measured; a writer call through a trait is invisible to the lint |
| Restart continuity | Recovery time grows with hung guests | Connections were refused during a restart; a retryable `503` was decoded as a failure; an interrupted create kept its network and stopped recovery | ND-4 | The continuity drill | The stop's drain bound is a design goal |
| Warm stock herding | A refill races its own round | Creates of one key went to one node; a replacement went where a take had not emptied | Each pick counted before the next rank; takes since the last report counted | The warm acceptance | Approximate across replicas |
