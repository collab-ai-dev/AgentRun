# Reader audit

| Field | Value |
|---|---|
| Status | Record. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | Two readings of the design by a reader with access to `docs/` alone: the findings, the fifteen questions an implementer asks, the worked traces, the assumptions the reader had to supply, how each was checked, and what was fixed or left open |
| Owner area | validation |
| Depends on | [validation/checks.md](checks.md) |

## The reading

On 2026-11-16 a separate reader, given only this directory and no access to sandbox-lab, read it as an implementer would (contracts, the node store, the disk and
memory formats, artifacts, lifecycle) and reported the defects that would block or mislead an implementer. It also recomputed every identity derivation vector
from [contracts/identity.md](../contracts/identity.md); all matched. Each finding below was checked by reading both places it names, and against sandbox-lab's
code where the fix needed a fact.

## Findings

| # | Finding | Disposition |
|---|---|---|
| 1 | A block zeroed and then rewritten would read as zero after a writer's reopen | **Fixed**: a writer's map rebuilds allocation first, then recorded zeros on unallocated blocks only ([node/disks/format.md](../node/disks/format.md#hole-unwritten-extent-owned-zero)) |
| 2 | The roster entry's tenant bytes contradicted the identity page; the 73 bytes had no layout | **Fixed**: a byte table, state codes and units ([contracts/fact-plane.md](../contracts/fact-plane.md#roster)), checked against sandbox-lab's encoder |
| 3 | Node error codes without a public mapping; refusal phases named but not given | **Fixed**: every node code mapped ([contracts/errors.md](../contracts/errors.md#internal-codes)); phases per refusal ([node/admission-and-capacity.md](../node/admission-and-capacity.md#typed-refusals)) |
| 4 | Archived resume as `202` in one page and synchronous `200` in others | **Fixed**: synchronous `200`, or `503 restoring` past the caller's wait |
| 5 | A node-ended sandbox read as `404` in one page, `410` in others | **Fixed**: `410` while the ended row lasts, then `404` |
| 6 | A local pause's seal said to write the recovery binding | **Fixed**: only the archive commit writes it |
| 7 | Data-plane codes outside the closed code table | **Fixed**: one data-plane table, and the error body names both tables |
| 8 | Codes used but defined nowhere (`not_capturable`, `template_unavailable`, `wire_mismatch`, `settle`, `not_held`, `conflict`, `ambiguous`) | **Fixed**: a public code `not_capturable`; internal rows for the rest |
| 9 | Chain documents (canonical JSON) list fields in prose, with no key names | **Fixed** (second developer round): every key, its type and order, and the encoding ([artifacts/formats.md](../artifacts/formats.md#chains)) |
| 10 | The assembly digest's field widths and encoding are not given | **Fixed**: its exact input ([artifacts/formats.md](../artifacts/formats.md#assembly-digest)) |
| 11 | The ZFile record leaves bytes undescribed and the CRC's coverage unstated | **Fixed**: every byte and each CRC's coverage ([artifacts/formats.md](../artifacts/formats.md#zfile)) |
| 12 | A generation ZFile's entry count caps it at 1 TiB against a 2 TiB guest | **Fixed** as the source behaves: the cap and the refusal of a compressed base above 1 TiB are stated |
| 13 | Protobuf messages of the wire contracts carry no field numbers | **Fixed**: [contracts/schemas/](../contracts/schemas/) |
| 14 | Resize fields named differently in the lifecycle page and the API | **Fixed**: the API's `vcpus_resize`, `mem_resize` map to the VM's shape fields |
| 15 | Two keys for the create wait; an idempotency retention key that exists nowhere | **Fixed**: `placement.create_wait_timeout_secs`; retention by the owner's store |
| 16 | A tenant default TTL the tenant policy does not hold | **Fixed**: the API servers' default lifecycle (3,600 s), checked against sandbox-lab's configuration |
| 17 | Migration verbs and request body mismatched between pages | **Fixed** for the body, the deadline's meaning and the prefetch and hold verbs |
| 18 | No state let a fresh copy pass the ready transition | **Fixed**: the ready transition inserts `present` rows for new copies and refuses a reused copy not `present` |
| 19 | A 4 MiB manifest inside a 4 MiB root; `version` read "before the body" | **Fixed**: a body that would pass 4 MiB refuses the publication; `version` is the body's first key |
| 20 | Roster sequences minted in several shards could reach consumers out of order | **Fixed**: the cursor never passes a minted stamp not yet published ([node/store.md](../node/store.md)) |
| 21 | Every base hole against only the 256 largest mapped anonymous | **Fixed**: only holes of 2 MiB or more, the 256 largest, checked against sandbox-lab |
| 22 | The list of control store writers missed forks, replicas, templates | **Fixed**: the list names every writer off the hot paths |
| — | A fork child's `slot` and an own pause's attempt number were undefined | **Fixed** ([contracts/identity.md](../contracts/identity.md#how-a-sandbox-id-is-born)) |

## What remains

Findings 9 to 13 were fixed in the second developer round ([developer-review.md](developer-review.md#what-remains)), from the source's encoders. Their
byte vectors are owed at M0 with the other portable formats' ([vectors/README.md](../vectors/README.md#owed-at-milestone-m0)).

## The second reading (2026-11-30)

One reader, given only `docs/` and the brief, read the design once more after the node and VMM round, answered the fifteen questions
below from the pages alone, and wrote the worked traces of [worked-traces.md](worked-traces.md): one sandbox from template build to
deletion, three failure variants (a control process restart during a capture, a lost publication commit reply, an old collector
delete after a republication) and a running migration. It recomputed every vector of `vectors/identity/` and the owner-lease vector
from the pages; all matched. Where it had to supply an answer, it recorded an assumption. This is one reader and one pass, not a
validation by an independent team.

Each assumption was then checked against sandbox-lab's code by a read-only pass, and the page that owns the mechanism was repaired.
The traces were brought to the repaired pages: every ID that a repair changed was computed again, and each step that had no answer
now names the page that gives it.

### The fifteen questions

| # | Question | Answering sections | After the repairs |
|---|---|---|---|
| 1 | What starts first on an empty host, and what makes the node ready? | [node/README.md](../node/README.md#boot-from-empty-directories), [node/control-process.md](../node/control-process.md#start-order) | Answered; readiness is the serving phase, and an R1 node runs no remote process |
| 2 | What does each developer implement first? | [implementation/milestones.md](../implementation/milestones.md), [architecture/crates.md](../architecture/crates.md#the-crate-table) | Answered: every crate names its milestone, and every milestone its crates; crates of one milestone build in parallel |
| 3 | What is authoritative for a sandbox at each stage? | [lifecycle/README.md](../lifecycle/README.md#two-authorities), [control-plane/anchors.md](../control-plane/anchors.md#the-anchor) | Answered |
| 4 | Where does each identifier come from, and what prevents its stale reuse? | [contracts/identity.md](../contracts/identity.md#identity-table) | Answered: rows added for the archive attempt, operation-made artifacts, a handoff's pause, the build recorder, a standalone fork child, the backend ID, the tools release, the offer and the condemnation; grammars for holds and deltas in [node/disks/chains.md](../node/disks/chains.md#chain-directories) |
| 5 | What bytes does a partial disk write produce, and how are they recovered? | [node/disks/format.md](../node/disks/format.md#a-partial-write-over-an-inherited-block), [node/disks/chains.md](../node/disks/chains.md#recovery) | Answered |
| 6 | How does a local checkpoint keep its sharing through repeated resumes? | [node/memory/layers.md](../node/memory/layers.md#mapping), [node/disks/chains.md](../node/disks/chains.md#holds) | Answered; the release of the checkpoint a guest resumed from is in [lifecycle/delete-expiry.md](../lifecycle/delete-expiry.md#checkpoints-nothing-claims) |
| 7 | Which process owns each input while an encoder, an upload or a VM uses it? | [artifacts/publication.md](../artifacts/publication.md#input-holds), [node/remote-process.md](../node/remote-process.md#backings-and-their-records) | Answered; the control process encodes layered memory, the remote process disks and full images |
| 8 | What happens if the control process dies before an asynchronous record write? | [node/store.md](../node/store.md#write-path), [node/restart-and-adoption.md](../node/restart-and-adoption.md#inventory), [implementation/fault-injection.md](../implementation/fault-injection.md#kill-points) | Answered: every kill point now states its required state |
| 9 | How does another node restore with no private knowledge? | [artifacts/README.md](../artifacts/README.md#what-a-restore-trusts), [lifecycle/create.md](../lifecycle/create.md#cluster-side-managed-cell) | Answered; the API server's read of a snapshot's descriptor is stated (one store read, kept 5 s) |
| 10 | What can a delayed request still change after a cancellation or a transfer? | [architecture/invariants.md](../architecture/invariants.md#failure-behavior), [lifecycle/migration.md](../lifecycle/migration.md#lost-replies-and-late-restores) | Answered; a replica commit after its release is settled before the release is sent |
| 11 | What prevents an old delete from destroying a replacement copy? | [artifacts/collection.md](../artifacts/collection.md#the-delayed-old-collector) | Answered |
| 12 | What bounds an overloaded process, and what does its caller see? | [architecture/hot-paths.md](../architecture/hot-paths.md#overload) | Answered in one table per process |
| 13 | Which host and profile combinations are supported? | [vmm/host-qualification.md](../vmm/host-qualification.md#supported-hosts) | Answered in one matrix of architecture, virtualization and backend |
| 14 | Which numbers can the team start with, and how do they tune them safely? | [inventories/settings.md](../inventories/settings.md), [operations/configuration.md](../operations/configuration.md#tuning-a-setting) | Answered: one key name per setting, and a tuning procedure |
| 15 | Which test fails when each invariant breaks? | [architecture/invariants.md](../architecture/invariants.md), [implementation/acceptance.md](../implementation/acceptance.md#acceptance-vectors) | Answered: every invariant names an existing scenario or vector (V23 and V24 added) |

### Assumptions and their repairs

| ID | What the reader had to assume | Repair |
|---|---|---|
| A-1 | How a cell snapshot with `publish` is staged, driven and readied | A cell snapshot is a `fork` operation with no children, always published ([lifecycle/snapshot-fork.md](../lifecycle/snapshot-fork.md#snapshot-and-fork-source); D-64) |
| A-2 | The class a restart-ended create answers | `host_fault` with no VM recorded, `ambiguous` with one ([lifecycle/create.md](../lifecycle/create.md#dedup-across-a-restart)) |
| A-3 | Whose address `data_plane` is | The owner's; a ticket renewal names none ([contracts/api/sandboxes.md](../contracts/api/sandboxes.md#the-record)) |
| A-4, A-5 | Whether a resume waits for an encode; which captures are Diff | Only a held handoff capture is a Diff; a resume settles a pending encode first ([node/memory/README.md](../node/memory/README.md#memory-forms-of-a-checkpoint)) |
| A-6 | When a resumed-from checkpoint goes | [lifecycle/delete-expiry.md](../lifecycle/delete-expiry.md#checkpoints-nothing-claims) |
| A-7 to A-9 | Release and collection of a deleted snapshot | The origin node is told once; references by kind; the age runs from the upload ([artifacts/collection.md](../artifacts/collection.md#node-side-collection)) |
| A-10 to A-15 | Identity of a handoff, a migration, an archive attempt, an execution generation, an operation-made artifact | Rows of [contracts/identity.md](../contracts/identity.md#operations) and vectors |
| A-16, A-17 | The recovery gate of a capture; the seal's commits | [node/restart-and-adoption.md](../node/restart-and-adoption.md#adoption-evidence); two commits, node database first |
| A-18 | Setting key names | One name each ([operations/configuration.md](../operations/configuration.md#retention-and-the-create-wait)); D-63 bounds the control store's operations |
| A-19, A-20 | An operation name and a vector file name | Fixed in the first round of this reading |
| A-21 | Spellings of a node class, a release, a backend ID, a hold, a delta | Grammars stated |
| A-22 to A-26 | Recovery holes the design marked itself | Each kill point states its required state ([implementation/fault-injection.md](../implementation/fault-injection.md#kill-points)) |
| A-27, A-28 | Tests named by invariants; overload answers | Scenarios linked; the overload table |
| A-29, A-30 | Host and profile support; a paused, replicated sandbox after a host loss | The matrix; it comes back running from its last replica ([product/semantics.md](../product/semantics.md#recovery-point-freshness)) |
| A-31 to A-33 | A snapshot descriptor's read; a registered template's copies; a snapshot route's resource | Stated; the registration binds copies; the resource is the artifact ID |
