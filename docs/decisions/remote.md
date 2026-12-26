# Remote: decisions and difficulties

| Field | Value |
|---|---|
| Status | Informative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The architecture-defining decisions of the node's remote process and of artifacts (one remote process, chunks that cross once, permits, write-behind, miss widening and hedging, trust of origin bytes, the root's bootstrap bundle, peers on membership over HTTP/2, publication turns and collection), and the analysis of the problems that cost most to get right |
| Owner area | decisions |
| Depends on | [decisions/README.md](README.md#how-to-read-a-record), [node/remote-process.md](../node/remote-process.md), [artifacts/remote-reads.md](../artifacts/remote-reads.md), [artifacts/publication.md](../artifacts/publication.md) |

Evidence is sandbox-lab's records DR-82, DR-87, DR-127 to DR-133, DR-164, DR-165, DR-175, DR-194, DR-205, DR-217, DR-233, DR-379, DR-393 to
DR-395, DR-452, DR-456, DR-473 and CP-DR-38, and its issues 018, 073, 098, 101, 130, 182, 445, 452, 454, 546, 555, 557, 559, 560 and 561. Numbers are from its shared lab host.

## Decisions

### RM-1. One remote process for the node

| Field | Record |
|---|---|
| Problem | One scheduler and one cache for every backing; a guest's read never queues behind background work; the data path outlives a control process restart |
| Baseline | One remote process serves every guest's remote memory and disks, under one scheduler with demand outside every budget ([node/remote-process.md](../node/remote-process.md)) |
| Alternatives | A fetcher for each sandbox (fixed shares capped a lone restore, a pager held 136 MiB and paid a spawn); the data path inside the control process (a control restart would end guests); a central broker or block daemon (a node-local RPC on every fault) |
| Cost | Its blast radius: a dead remote process stalls every remote-backed guest until it is replaced |
| Failure | Guests whose bytes are local run on; devices recover under a new process ([decisions/ublk.md](ublk.md)) |
| Evidence | DR-82, DR-87 |
| Qualification | The restart drill of the remote process under remote-backed guests |
| Reversal | None |

### RM-2. No fetched chunk is kept in memory; a chunk crosses once

| Field | Record |
|---|---|
| Problem | Memory must stay bounded, and the same bytes must never cross the network twice |
| Baseline | A fetched chunk is written to the sparse cache; a flight is registered until its run is cached, and a second reader joins it ([artifacts/remote-reads.md](../artifacts/remote-reads.md)) |
| Alternatives | A resident arena of fetched chunks (it hid a double fetch); a lookup under the in-flight lock; a second look at every claim |
| Cost | 1 to 3 us more a repeated read |
| Failure | — |
| Evidence | DR-128 |
| Qualification | A test that a delivered flight is joined until its run is cached |
| Reversal | None |

### RM-3. Permits, write-behind and a window budget; demand outside every budget

| Field | Record |
|---|---|
| Problem | A burst of restores must not hold the remote process's memory in response buffers, and no guest read may wait for a disk write |
| Baseline | Permits instead of byte ledgers; fetched runs wait for their cache writes in a bounded write-behind; a window budget for widened misses ([artifacts/remote-reads.md](../artifacts/remote-reads.md#the-request-scheduler)) |
| Alternatives | A refilling byte budget; a place held until written; cutting a miss to the bytes it lacks (far slower on sequential reads) |
| Cost | A skipped write means a fetch again |
| Failure | — |
| Evidence | DR-164: a burst of 100 restores of distinct 1 GiB checkpoints held 34.7 GiB in the remote process at its peak, 96 % of it response buffers, and about 4 GiB after (issue 101) |
| Qualification | A test that a guest's read is answered before its write; the remote reads bench |
| Reversal | None |

### RM-4. Hedge one origin on silence; give up stalled bodies

| Field | Record |
|---|---|
| Problem | Tail latency against one slow origin |
| Baseline | A guest-blocking read with one source asks again once silent past the origin's p95; a stalled body is given up ([artifacts/remote-reads.md](../artifacts/remote-reads.md#hedging-one-origin)) |
| Alternatives | A fixed delay; hedging through the arbiter; hedging every playback read |
| Cost | At most 8 hedges held |
| Failure | — |
| Evidence | DR-131: with every 50th request 1.5 s late, p99 1,532.7 ms without and 74.3 ms with (issue 073, Xeon 8582C) |
| Qualification | The remote reads bench with a slow origin |
| Reversal | None |

### RM-5. A node takes what an origin sends under a name as its content; CRC only for local files

| Field | Record |
|---|---|
| Problem | No SHA-256 on a restore's path |
| Baseline | A restore hashes no payload an origin sends under a content name; local formats carry CRC32C ([artifacts/formats.md](../artifacts/formats.md#integrity)) |
| Alternatives | Hashing every document (about 1 s a GiB); CRC or xxh3 as a name (a guest controls the bytes; 32-bit names collide by chance at about 77,000 objects) |
| Cost | Raw objects carry no check; a corrupted range is found by a format check and read again from remote sources only |
| Failure | A bad span is withdrawn and read again; a differing local copy is renamed aside |
| Evidence | DR-379, DR-150, DR-455 (the owner chose "CRC is enough"); the tools drive is hashed again (amended 2026-11-11) |
| Qualification | Generation and format tests with corrupted ranges |
| Reversal | An origin whose bytes cannot be trusted under their name |

### RM-6. The publication root carries what a cold restore reads first

| Field | Record |
|---|---|
| Problem | A cold restore paid several round trips before its guest ran |
| Baseline | The root carries a bootstrap bundle of the documents and indexes a restore reads first, and names every object's copy ([artifacts/formats.md](../artifacts/formats.md#publication-root)) |
| Alternatives | A separate bundle object; base64 members in the body |
| Cost | A root is at most 4 MiB |
| Failure | — |
| Evidence | DR-233: at 1,000 restores the resolve fell from 4,837 / 22,954 ms (p50 / p90) to 739 / 5,339 ms (shared host) |
| Qualification | The cold restore bench |
| Reversal | None |

### RM-7. Peers trusted on membership, over HTTP/2 on TLS 1.3 with raw keys

| Field | Record |
|---|---|
| Problem | Nodes read each other's bytes with no token and no CA, sharing fairly |
| Baseline | A cluster member serves complete directories to members; HTTP/2 with raw Ed25519 keys; hints from the control plane ([contracts/peer-transport.md](../contracts/peer-transport.md)) |
| Alternatives | iroh over QUIC (link-watch rebinds, a heartbeat stall suspect, a carried subtree); CA identities; probing every member; a tracker-based peer-to-peer system (never weighed) |
| Cost | No tenant isolation between nodes; TCP head-of-line blocking; the transport is not measured after the change |
| Failure | A busy peer answers busy and holds nothing against it |
| Evidence | DR-217, DR-394, DR-395, issue 454 |
| Qualification | The peer read bench (owed) |
| Reversal | A requirement to isolate tenants between nodes |

### RM-8. Bounded publication turns; the root stored last; collection by acknowledged condemnation

| Field | Record |
|---|---|
| Problem | Publication must be bounded and committed atomically; no elapsed time may authorize a delete |
| Baseline | Publications take turns of their class; the root is stored last and is the commit; the collector condemns, acknowledges and deletes one copy at a time ([artifacts/publication.md](../artifacts/publication.md), [artifacts/collection.md](../artifacts/collection.md)) |
| Alternatives | A byte bound on publications; hashing chained files; TTL deletes; node claims stored in the store |
| Cost | An encode is one core; a handoff gets 16 turns |
| Failure | sandbox-lab's collector has no fence where a delete lands, and ships in `dry_run`; AgentRun adds unique copy keys ([D-2](register.md#deviations-from-sandbox-lab)) and, as sandbox-lab, ships in `dry_run`: an operator turns destructive collection on for each origin |
| Evidence | DR-142, DR-139, DR-152, DR-187, DR-306, CP-DR-38 |
| Qualification | The delayed collector delete scenario of [implementation/acceptance.md](../implementation/acceptance.md#delayed-collector-delete) |
| Reversal | None |

### RM-9. Playback installs pages and keeps its whole budget

| Field | Record |
|---|---|
| Problem | Whether turning playback down helps a burst |
| Baseline | Playback installs pages and keeps the built-in budget ([artifacts/remote-reads.md](../artifacts/remote-reads.md)) |
| Alternatives | Installs off (restore p50 5,182 to 7,045 ms); a 64 MiB budget (read-back p50 63,894 to 221,930 ms) (M-33) |
| Cost | The remote process peaks at about 6 GB at 1,000 distinct restores (M-33) |
| Failure | — |
| Evidence | DR-452 ("not offered again as a burst lever without a new mechanism") |
| Qualification | The 1,000-restore cells |
| Reversal | A new mechanism, measured |

### RM-10. A background read that leads with a peer waits for its place there

| Field | Record |
|---|---|
| Problem | A restore asks for a whole memory at once, a provider takes 8 reads of a node before its first answer, and every read past those went to the origin at once: a fork's child on another node read 9 % of its memory from the peer that held it |
| Baseline | The read waits for a place while the provider serves: 250 ms from its last served read, 1 s in all ([artifacts/remote-reads.md](../artifacts/remote-reads.md)) |
| Alternatives | More reads before the first answer (a provider's bound for all its consumers, spent on one); a fixed wait of 250 ms (33 to 50 % from the peer on a busy host) |
| Cost | Up to 1 s of a place in the scheduler's background budget; a read that waited in vain begins that much later |
| Failure | A provider that stalls costs each read 250 ms, one that failed costs none; a guest that comes to wait asks the origin at once |
| Evidence | M-375 |
| Qualification | `r2.fork.peer` on both VMMs |
| Reversal | A provider slower than the origin for whole memories, measured |

## Difficulties

| Problem | Why it is hard | What went wrong in sandbox-lab | The answer | Test | Residual risk |
|---|---|---|---|---|---|
| Tail latency of cold restores in bursts | The origin saturates; playback competes with faults | The resolve queued behind playback; `START_DEV` sat on `kernfs`; at 1,000 restores the restore p50 was about 6 s | Demand outside every budget; floors; the startup floor follows the origin; the root's bundle; stocked and kept devices | The origin populations | Quiet-host runs owed; the burst with the demand ceiling unmeasured |
| Memory and threads of the process | Every restore adds buffers, queues and threads | 34.7 GiB at 100 restores; 5,447 threads at 500; 19 GB at 1,000; the serving pool hit its 512 blocking threads | Write-behind; a piece pool; ring threads and one read pool; flights released before a read fetches | Owed population runs | Response buffers that outlive their requests (open) |
| Cache consistency | Flights, cancels and punches interleave | A chunk fetched twice; a cancelled flight's bytes written back; a short `UFFDIO_COPY` marked a whole span served; a punch during a read returned zeros; bitmaps had no CRC | A flight registered until cached; the write owns its flight; never punch a held entry; a CRC on every bitmap | Flight and span tests | Raw objects unchecked |
| Eviction under disk pressure | A burst needs room while the sweeper frees it | A hydration cap left a burst of 1,000 waiting forever; one directory store refused fills by its own measure | The sweeper never takes a held entry; disk watermarks; the control process decides fills | The disk-filling population (owed) | — |
| Blocking calls on async workers | A blocking call stalls every request on its worker | `pread` on the serving thread (p99 4,412 to 32 us after the fix); a netlink dump; device start, recovery and stop on the serving pool deadlocked | Non-blocking reads first, then blocking permits; a device call on a thread of its own; runtimes named explicitly | A test that an implicit runtime use panics | — |
| Peer trust | Providers serve many consumers | A provider took its permit before authorizing, and a silent peer held it 60 s; one index served hints and membership, so handoffs answered 503; one bad entry refused a whole index | Read the request, authorize, then admit; separate indexes; entries read one at a time | Peer tests | No isolation between nodes; peer bytes never hashed |
| Channel churn | The node channel changes often | 19 majors of the remote channel in seven weeks, each needing a node with no remote-backed guest | Fixtures for each version; a process refuses a live record of another major ([contracts/node-channels.md](../contracts/node-channels.md)) | Fixture tests | Every major drains the node |
| A warm that cannot see a closed cache entry | A hot fill closes its object when it ends, and a warm's look that never waits reads a closed entry as empty | A burst of a hot snapshot fetched its whole memory chain again (15.0 MB in 4 requests) | One look a closed object, shared by every warm of it, on 4 permits of its own ([artifacts/remote-reads.md](../artifacts/remote-reads.md#local-reads)) | A warm over an entry no broker holds open fetches only what it lacks | — |
| Counting a served device's work | A device kept started is handed from one backing to the next, and an image device had no unit of its own | A served image's device counted none of its requests; a claim the cache answered on its second look counted as a stream's run and halved a sequential reader's window | Every serve is a unit that counts only what its device answered since the serve began; a claim counts as a run only when it fetches ([node/remote-process.md](../node/remote-process.md#metrics)) | A device handed on counts each request once | — |
