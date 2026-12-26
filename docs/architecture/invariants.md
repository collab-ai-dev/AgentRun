# Invariants

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The safety rules that more than one component must keep, each with the failure it prevents, how AgentRun enforces it, and the test that fails when it breaks |
| Owner area | architecture |
| Depends on | [lifecycle/README.md](../lifecycle/README.md), [control-plane/anchors.md](../control-plane/anchors.md), [node/store.md](../node/store.md), [implementation/test-strategy.md](../implementation/test-strategy.md) |

## How to read a row

| Column | Meaning |
|---|---|
| Rule | What is always true |
| Prevents | The failure the rule prevents |
| Enforcement | `check` (code refuses a violation), `construction` (no path produces one), `gate` (a build or test gate fails) |
| Test | The test of [implementation/test-strategy.md](../implementation/test-strategy.md) or the scenario of [implementation/acceptance.md](../implementation/acceptance.md) that fails when the rule breaks |

The three principles rank above every rule here. A rule that blocks a faster, more available or
denser design is reversed through [decisions/register.md](../decisions/register.md).

## Identity and ownership

| ID | Rule | Prevents | Enforcement | Test |
|---|---|---|---|---|
| ID-1 | A sandbox ID is never reused. Its tag is a routing hint and never decides an owner. | A stale or forged tag claiming a sandbox | construction | Model: owner resolution never returns an owner from a tag alone |
| ID-2 | One ID has one spelling; the parser refuses upper case, signs and wrong lengths; a value above 2^128 - 1 names no sandbox. | Two keys for one sandbox | check | Vectors `identity/sandbox-id.invalid.json` |
| ID-3 | A tag names at most one admitted node, and a node bears one tag. | A stolen tag drawing another node's traffic | check (unique tag binding in the store; redraw only before acceptance) | Store test: a second node with a bound tag is refused |
| ID-4 | A sandbox that is not on its tag's node has an anchor. | A moved sandbox answering `404` | construction (every birth mints for its node; every move writes the anchor first) | Model of moves: every reachable state off the tag node has an anchor |
| ID-5 | A tenancy rises only on a Resume write, by one, and is never given twice. | Two owners at one tenancy | check (anchor transition; overflow refused) | Interleaving model of resumes |
| ID-6 | The anchor names a sandbox's next owner before any node restores it. | A run that no durable record names | construction | Kill-point test: API server killed between the anchor write and the restore |
| ID-7 | Every copy of an owner is ordered by one rule over (tenancy, owner, sequence); sequences of two nodes are never compared. | One race resolved two ways | check (one ordering function; the Redis scripts) | Vectors of the ordering; model of late copies |
| ID-8 | The directory holds hints only, never a terminal state; a removal wins a tie. | A terminal entry shadowing a tombstone | check | Directory model |
| ID-9 | A tenancy-zero roster entry is published only when its ID bears the node's bound tag; a restored entry only after the anchor names that node at that tenancy. | A compromised node claiming another node's sandbox | check | Fact consumer test with a forged roster |
| ID-10 | Only a node's control API, by a decoded answer, or the anchor can make a sandbox absent; a data-plane `not_here` is a hint. | A live sandbox turned into `404` | check | Resolution test with a guest-forged `421` |
| ID-11 | Owner ingress marks its `not_here` with a header that it strips from every guest response. | A guest forging `not_here` | check | Ingress test |
| ID-12 | Tenancy and execution are internal; no public request takes either. | A caller acting on a run the sandbox left | construction (contract) | Contract check of every request schema |
| ID-13 | A ticket is signed, a directory entry published and a kill sent for a sandbox a node answered only when its ID passes the fence: the caller's tenant, the answering node's bound tag, and for a sandbox the attempt started the ID that the operation and the node's incarnation derive. | A compromised node handing a tenant the key to another tenant's sandbox, or ending a sandbox by naming it | check (placement engine, create boundary, ticket issue) | Property test: random node answers never pass; create tests with a foreign tenant, a foreign tag and another sandbox of the tenant |

## Terminal state and liveness

| ID | Rule | Prevents | Enforcement | Test |
|---|---|---|---|---|
| T-1 | Public `410` comes from a durable tombstone, or from the ended row of the node that ended the run by a kill or at its deadline; timeouts, silence and missing hints answer `404` or a retryable `503`. | A false permanent loss | check | Acceptance: V17 (a partition answers `503`, never `410`) |
| T-2 | Correctness paths never infer termination from a liveness or placement view. The two allowed uses: quota and fairness drop a silent node; a pending restore may pass an unavailable target. | Ending a partitioned node's sandboxes | construction | Model: no transition to a terminal state reads liveness |
| T-3 | Node loss writes a tombstone only when all five reap criteria hold, and the store checks the fence again in the writing transaction. | An observer's blindness looking like mass death | check | Reap test with a blind observer; the round's ratio gate |
| T-4 | A paused sandbox and idle warm stock never expire by the reap. | Losing paused state | check | Reap test |
| T-5 | A kill of a sandbox whose pending target cannot be reached answers `503`, never a tombstone. | A late restore running with no anchor | check | Kill test with an unreachable target |

## Archived resume and obsolete runs

| ID | Rule | Prevents | Enforcement | Test |
|---|---|---|---|---|
| R-1 | A reachable target settles its own attempt; a reader that only wants to reach the sandbox never fences and never writes the anchor. | A reader failing a healthy first caller | check | Settle model |
| R-2 | A resume fences an attempt with no record only after `restore_fence_after_ms`; recovery only after the lease has passed; a kill at once. | A fence that beats the first request | check | Settle model with delays |
| R-3 | A run that the target's roster shows restored at the exact owner and tenancy is confirmed, never reverted; `killing` and `quarantined` are not restored states. | Reverting an acknowledged run; releasing the only archive | check | Settle model |
| R-4 | An unavailable pending target may be passed over only by an exact compare-and-set on owner, tenancy and operation; the archive and the tenancy high-water mark stay. | Undoing a later resume | check | Interleaving model |
| R-5 | A fence refuses every restore of the sandbox at that tenancy or below until the latest lease the node admits. | A delayed restore starting after its attempt was settled | check | Acceptance: V18 (a late restore after a fence) |
| R-6 | A restore request names its target instance; a node refuses any other. | An old request after a host's power loss | check | Restore test across a reboot |
| R-7 | Obsolete-run cleanup needs positive evidence and acts on the exact instance, tenancy and execution. | Stopping the current run | check | Reconciler test with an unreachable node |
| R-8 | A pending-restore read and fence never take the sandbox's lock; a restore is journaled before any fetch or VM work. | A fence waiting out a whole restore | construction | Fence latency test during a slow restore |

## Create

| ID | Rule | Prevents | Enforcement | Test |
|---|---|---|---|---|
| C-1 | Every create attempt has its own sandbox ID, derived from tenant, operation and target instance, carrying the target tag. | Two sandboxes of one ID | construction | Vectors `identity/derived.valid.json` |
| C-2 | Each attempt carries its caller's remaining budget as a duration; the node ends it if it is not ready within that budget. | An abandoned sandbox living its whole TTL | check | Create test with an expired budget |
| C-3 | An attempt whose outcome is unknown keeps its quota charge until its node answers or its budget passes. | Exceeding quota past a silent node | check | Quota test with a silent node |
| C-4 | Lateness is the request's `not_after`, checked at receipt and in the admitting transaction on the node's clock; no decision reads an ID's time. | An issuer's clock deciding admission | check, gate (a code rule refuses a reader of the time hint other than resolution's `404`/`503` choice) | Gate in CI |
| C-5 | A cancel is recorded before it is answered, and the transaction that admits a run reads it. | A create starting after its cancel | check | Acceptance: V03 |
| C-6 | Incarnation fencing is the first step of the node's create path. | A stale scheduler reaching admission, the store, networking or a VMM | check | Create test with a stale instance |
| C-7 | A node writes a sandbox row only in the transaction that admits it. | Unwinding work for a refused attempt | construction | Create test: a refusal leaves no row |

## Pause and archive

| ID | Rule | Prevents | Enforcement | Test |
|---|---|---|---|---|
| P-1 | An archive commit is one store transaction: artifact ready, objects indexed, anchor `Archived`, operation completed. | An anchor naming an archive that is not ready | check | Store test |
| P-2 | Only the anchor's owner at its tenancy, or the node bound to the ID's tag when there is no anchor, may commit an archive. | A node archiving another node's sandbox | check | Store authorization test |
| P-3 | A commit is idempotent by its artifact; commit and abandon of one attempt are exclusive. | Two live copies after a lost answer | check | Acceptance: V23 |
| P-4 | Only the archive commit writes a recovery binding. | An ordinary snapshot becoming recovery content | construction | Contract check: no other request carries the field |
| P-5 | A node leaves an archive only on a decoded `committed`, `superseded`, `deleted` or `abandoned`. | Unarchiving a committed checkpoint | check | Archive client test with transport and credential errors |
| P-6 | A local resume never makes a second instance: it resumes only from `paused`, under the lock, after it settles a commit in doubt. | A running sandbox under an `Archived` anchor | check | Acceptance: V24 |
| P-7 | A kept copy is never resumed as a local pause; only a restore that names the anchor's tenancy uses it. | An unassigned second run | construction | Restore test |

## Node restart and durability

| ID | Rule | Prevents | Enforcement | Test |
|---|---|---|---|---|
| N-1 | A process restart never kills a sandbox a caller was answered about; a running guest is adopted; an unprovable outcome is quarantined. | Upgrades costing tenants their sandboxes | construction | Kill-point tests of the control process |
| N-2 | A `creating` or `restoring` row found at restart is ended and recorded as cancelled. | A create nobody owns | check | Restart test mid-create |
| N-3 | Recovery never restarts an interrupted restore; one with no VM to adopt is ended with no effect. | Skipping the instance, lease and refusal checks | check | Restart test mid-restore |
| N-4 | No synchronous persistence barrier protects node-local state against host power loss. | Latency for a failure the design accepts | gate (a code rule refuses file sync calls outside an allowed list with reasons) | CI gate |
| N-5 | A node holds no tenant policy; each request carries what the node needs. | A stale cached policy; a node acting as a policy authority | construction | Contract check of node requests |

## Data plane and credentials

| ID | Rule | Prevents | Enforcement | Test |
|---|---|---|---|---|
| D-1 | One ticket format with one verifier; a ticket binds a sandbox, never a node or a run. | Verifiers that disagree | construction | Vectors `tickets/` |
| D-2 | Issuing a ticket reads no owner, calls no node and writes no directory. | Tickets unavailable while a node is down | construction | Ticket test with no node |
| D-3 | Owner-node ingress is the only place that wakes a paused sandbox. | An implicit migration | construction | Ingress test |
| D-4 | Control-plane processes never carry guest, data-plane or artifact bytes. | A byte bottleneck and a single point of failure | gate (dependency rule: no control-plane crate depends on a node crate) | CI gate |
| D-5 | The node-identity and node-control credential directions never mix; the ingress and the warm controller each hold a credential scoped to their routes. | One leaked credential reaching every route | check | Route authorization test |

## Stores, leases and quota

| ID | Rule | Prevents | Enforcement | Test |
|---|---|---|---|---|
| S-1 | State is layered by rebuildability: runtime on the node, irreplaceable state in the control store, rebuildable views in Redis or memory. | Losing an owner or a tombstone with a view | construction | Store boundary gate |
| S-2 | Redis loss never assigns an owner, a quota authority or a terminal state; an unreadable deadline row fails closed. | A lagging Redis reaping early | check | Derived-state tests with Redis down and rolled back |
| S-3 | Every lease-controlled side effect carries a monotonic fence checked where it lands. | An old holder that wakes from a pause | check | Acceptance: delayed collector delete; delayed reap |
| S-4 | Approximate quota is not physical safety; node capacity is the hard admission point. | Overselling a host | check | Admission test past quota skew |
| S-5 | Quota and fairness count only what live nodes report; a node the plane cannot see holds nothing; no admission waits for a complete view. | One silent node stopping every create | check | Quota reconcile test with a silent node |
| S-6 | An ordinary create opens no store transaction. | A store round trip on the create path | construction | Create test with the store down |

## Artifacts

| ID | Rule | Prevents | Enforcement | Test |
|---|---|---|---|---|
| A-1 | Artifact state moves forward; the one step back is `purging` to `deleting` when a collector gives up a condemnation and no origin holds a purge; nothing moves an artifact back to `ready`. | Reviving a condemned object | check | Collection model |
| A-2 | Only a collector holding its origin's fenced tenure deletes an origin object, only after every admitted node acknowledged the condemnation, and each delete names one physical copy. | Deleting an object a node still reads, or a republished copy | check | Acceptance: V19 |
| A-3 | An artifact's owner and publication are in its ID and never change; a denial looks like an absence. | Leaking other tenants' artifacts | check | Read authorization test |
| A-4 | A write that spans stores starts from one immutable selected result; every projection is installed conditionally from it. | One checkpoint under two names | check | Acceptance: V11 |
| A-5 | The collector computes its roots from every referrer, devices and holds included. | Deleting layers a resume reads | construction | Collection model with devices |

## Warm stock

| ID | Rule | Prevents | Enforcement | Test |
|---|---|---|---|---|
| W-1 | Idle warm stock belongs to its node; nobody holds its ID; a take is a create's own attempt under the create's operation; after a take nobody answered the create goes on under an operation of its own. | A lost node owing callers for stock | construction | Warm model |

## Local data paths

These rules come from the copy-on-write review of sandbox-lab and hold for every disk and memory path.

| ID | Rule | Prevents | Enforcement | Test |
|---|---|---|---|---|
| L-1 | A shared dirty record is taken and cleared atomically, one word at a time. | A mark lost between scan and clear | construction | Concurrent producer test on the dirty record |
| L-2 | Every reconcile is idempotent and derived from the on-disk state. | A second reconcile deleting its own slots | check | Reconcile called twice in one process |
| L-3 | Room is accounted by filesystem; a full root refuses with its own retryable error. | Relief deleting checkpoints on the wrong filesystem | check | Relief across several filesystems |
| L-4 | A shared device tells its members and refuses new joins before it stops; its teardown never waits on member closes. | New restores joining a dead device | check | Shared device failure while members hold it |
| L-5 | A request that times out stays indeterminate and keeps its unique resources until the VMM answers; a multi-step mode switch commits its record last or rolls back. | A late answer overwriting the next set | check | Late harvest answer after a timeout |
| L-6 | A sealed object is never unsealed or reused while another chain links it. | A "sealed" file that changes | check | Held VM that runs again |
| L-7 | Every stored metadata object carries CRC32C, and every error is classified retryable or not. | Silent damage shifting every later page | check | Vectors with a bad checksum |
| L-8 | A restore never waits for background work: run caps are applied at capture time. | Restore latency that depends on a fold | construction | Restore test at the run cap |
| L-9 | Memory pressure never pauses or touches a running sandbox; the node reports it and placement steers away. | One tenant's pressure stalling another | construction | Pressure test |
| L-10 | A running process's files are never rewritten under it; a fold or a rebase installs new files and switches by rename or by a writer change while paused. | Corrupting a running reader | construction | Fold during reads test |

## Failure behavior

| Failure | Rules that keep it safe |
|---|---|
| A node partitioned from the control plane | T-2, T-3, R-4, R-7, S-5 |
| An API server dies between the resume write and the restore | ID-6, R-2, R-5 |
| A replica's directory or Redis is stale | ID-7, ID-8, ID-10 |
| A compromised node lies about what it holds | ID-3, ID-9, ID-13, P-2 |
| The admin worker loses its tenure during a reap | T-3, S-3 |
| A process restarts mid-create or mid-restore | N-1, N-2, N-3, C-5 |
| A collector stalls past its lease | S-3, A-2 |
| A crash between two store commits of an encode | A-4 |
