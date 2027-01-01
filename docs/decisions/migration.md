# Migration: decisions and difficulties

| Field | Value |
|---|---|
| Status | Informative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The architecture-defining decisions of moving a sandbox between nodes (pre-copy rounds while the guest runs, a held source and one store transaction, peers only, abandonment as the store's word, replicas restored only on positive evidence), and the analysis of the problems that cost most to get right |
| Owner area | decisions |
| Depends on | [decisions/README.md](README.md#how-to-read-a-record), [lifecycle/migration.md](../lifecycle/migration.md), [lifecycle/protection-and-host-loss.md](../lifecycle/protection-and-host-loss.md) |

Evidence is sandbox-lab's records DR-305, DR-310, DR-356, DR-453, CP-DR-79, CP-DR-81, CP-DR-128, CP-DR-140 to CP-DR-142 and CP-DR-156, and its
issues 082, 133, 310, 311 and 422.

## Decisions

### MG-1. Pre-copy rounds while the guest runs; the target fetches each round before the stop; no CPU throttle

| Field | Record |
|---|---|
| Problem | A running handoff's stop must not grow with the memory the guest wrote since its base |
| Baseline | Rounds harvest the pages written since the round before while the vCPUs run; the target fetches each round over the peers before the stop; the stop captures the rest ([lifecycle/migration.md](../lifecycle/migration.md)) |
| Alternatives | An online snapshot for each round (freezes the guest each round; device guests cannot take it); soft-dirty bits; the target polling the source, or the source calling the target (no credential for it); **post-copy** (a failure after the switch is unrecoverable; other platforms make it opt-in); Cloud Hypervisor's native migration (a shared disk path, host vsock dropped); memfd guest memory; auto-converge (declined by the owner on 2026-11-12); encoding a round while the target fetches the one before (built, not kept) |
| Cost | One generation a round (folded at 64); the source's CPU and network; a harvest about 0.35 ms at the median on a 256 MiB guest |
| Failure | A round that the target did not take stays on the source and comes with the next one; only the last one decides the move, before any stop. A round that the source cannot take gives the journal back, and the plan says whether the move ends there or the stop captures every page |
| Evidence | DR-356, CP-DR-140, CP-DR-141; 75 rounds and the last set equal a full snapshot byte for byte (issue 082) |
| Qualification | The migration drills with stops measured, and the rounds differential |
| Reversal | Guests writing 512 MiB/s or more that need stops under 200 ms; post-copy only where the bytes left are durable |

### MG-2. A held source, one store transaction that archives and assigns, abandonment as the store's word

| Field | Record |
|---|---|
| Problem | At most one live run of a sandbox, with no coordinator, and a failed move costing only an unpause |
| Baseline | The source holds its VM paused; one store transaction archives the checkpoint and assigns the target; the target holds the closure and its room before the commit; a failure settles by an abandonment the store answers; the source never runs again on `refused` alone ([lifecycle/migration.md](../lifecycle/migration.md)) |
| Alternatives | Archive first, then resume (the sandbox is `Archived` through the publication); a coordinator (a single point of control); a commit wait growing 2, 4, 8 s |
| Cost | The source holds the VM's memory until the commit; **a control store outage stretches the stop**, because the abandonment is asked every second with the guest stopped; losing both source and target loses the sandbox |
| Failure | A held VM whose resume goes unanswered is ended and the sandbox quarantined; a seal that fails after the stop leaves the row pausing until its deadline |
| Evidence | DR-305, DR-453, CP-DR-79, CP-DR-81, CP-DR-142 |
| Qualification | The migration drills, held and running; the store outage drill of [implementation/fault-injection.md](../implementation/fault-injection.md) |
| Reversal | A tenant who needs durability before the commit |

### MG-3. Peers only

| Field | Record |
|---|---|
| Problem | A move's bytes must not cross the durable origin on the stop's path |
| Baseline | The target imports the closure from the source over the peer transport ([contracts/peer-transport.md](../contracts/peer-transport.md)) |
| Alternatives | The origin route: a stop of 1,553 to 2,306 ms for guests that wrote 768 and 1,024 MiB, where a stop over the peers with rounds was 12 to 38 ms (CP-DR-156, issue 130 run 23, 2026-11-10) |
| Cost | Both nodes must be up for the move |
| Failure | A move whose source or target fails before the commit abandons |
| Evidence | CP-DR-156 (the origin route removed 2026-11-11) |
| Qualification | The migration drills |
| Reversal | None |

### MG-4. A target's restore over a filled part, and target ranking by the base it holds

| Field | Record |
|---|---|
| Problem | The stop includes the target's restore after the commit, about two thirds of it (M-31) |
| Baseline | The target places each round into a part over the base and fills it from the base, so its restore maps local files; placement ranks targets that hold the base decoded first ([lifecycle/migration.md](../lifecycle/migration.md)) |
| Alternatives | A restore over a memory device (the after-commit part 65 ms at the median against 36 ms over a filled part, M-31) |
| Cost | A round's placement takes tens of milliseconds and the first round up to seconds, all before the stop |
| Failure | A failed placement or no disk room removes the part, and the restore takes the device |
| Evidence | DR-460; issue 422 evidence of 2026-11-12, measured with no other node on the host |
| Qualification | The migration drill with stops measured |
| Reversal | None |

### MG-5. Replicas restore only on positive evidence

| Field | Record |
|---|---|
| Problem | A host loss must not give a run that may still live a second owner |
| Baseline | A replica restores only when its node's incarnation is withdrawn (a new incarnation registered, or an operator's retirement), never on a lease ([lifecycle/protection-and-host-loss.md](../lifecycle/protection-and-host-loss.md)) |
| Alternatives | A lease row in the store; a lease on the reap master's stream (a keepalive's arrival is unsafe to count from, and VMMs outlive the control process); counting threads that ran (timer ticks make every guest look busy) |
| Cost | One online-snapshot stop for each busy period; each round re-encodes every page written since the restore; about 167 commits a second for 10,000 busy sandboxes at a 60 s period (design goal, not measured) |
| Failure | A silent node is never restored: an operator must retire it. A paused replicated sandbox restores running from its last replica; a run that ended just before the loss, its release unanswered, is restored |
| Evidence | CP-DR-128, DR-310, issue 133: 2 s from retirement to running at tenancy 1 (M-32) |
| Qualification | The host-loss drill |
| Reversal | A round that extends the previous replica's chain instead of re-encoding |

## Difficulties

| Problem | Why it is hard | What went wrong in sandbox-lab | The answer | Test | Residual risk |
|---|---|---|---|---|---|
| Downtime | Everything that can run while the guest runs must not run in the stop | The stop was about 2.2 s: a queue, a single-thread encode and the disk's base inside it; a residual encode took 111 to 336 ms | Publication turns of the stop's own class and a frame pool; the extent map and in-place reads for the residual encode (1 to 73 ms); filled parts at the target | The stop drills | The VMM's write is still in the stop; a guest writing 512 MiB/s stalls 0.2 to 1.6 s; no quiet-host measurement above 1,000 MiB/s |
| Split brain | Source and target can both be alive and the store slow | — (the design closed it) | Fences: the tenancy, the target's instance, the fence where a restore lands; abandonment as the store's word | Handoff recovery tests | A store outage stops the guest for its length; losing both nodes loses the sandbox |
| A device write between harvests | See [decisions/memory.md](memory.md) MM-D1 and MM-D2 | Lost marks; a late set over the next | Atomic take; indeterminate harvests | Harvest tests | Cloud Hypervisor's first round |
| Chain depth | Each move adds rounds and one generation | Memory chains hit their depth limit at about the 31st capture before folds in place | The generation that would pass 64 takes in the newest 32, in a round, a stop or a publication | The chain model | Folds cost round time |
| Rollback windows | A crash or a failure after the stop leaves state on both sides | A held VM took back a writer another chain links | Two windows stated in [lifecycle/migration.md](../lifecycle/migration.md); a held VM never takes back a writer another chain links | A test of the held VM and a linked writer | A seal failure after the stop waits for the deadline |
