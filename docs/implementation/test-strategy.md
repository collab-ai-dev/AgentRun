# Test strategy

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | Test levels and where each runs, the rules every test keeps, the models that check state machines, interoperability tests of formats, the simulator, and how results are reported |
| Owner area | engineering |
| Depends on | [architecture/workspace.md](../architecture/workspace.md#tests), [implementation/acceptance.md](acceptance.md), [implementation/fault-injection.md](fault-injection.md) |

## Levels

| Level | Runs on | Proves |
|---|---|---|
| Unit | Linux and macOS, every change | Functions and state machines in isolation |
| Vectors | Every change | Every format and contract encodes and decodes as its vector says, from the `fixtures/vectors/` copy checked against its manifest ([vectors/README.md](../vectors/README.md#the-copy-in-the-implementation)) |
| Hostile bytes | Every change (256 inputs of each kind), nightly (5,120) | Every decoder of bytes a guest, a client or a tenant's image sends ([Hostile bytes](#hostile-bytes)) |
| Contract | Every change | Every route answers what its description says; every enum value has a producer and a consumer |
| Model | Every change | State machines against a reference model ([Models](#models)) |
| Simulator | Every change (short), nightly (long) | Deterministic interleavings of the control plane and nodes under faults and scale |
| Integration | Linux/KVM hosts | Processes together: a node, a cell of nodes, real VMMs |
| Acceptance | Linux/KVM hosts, per release | The scenarios of [acceptance.md](acceptance.md) |
| Regression gates | Per change of the sentry or the switcher | [sentry/gates.md](../sentry/gates.md) |
| Performance and density | A quiet Linux/KVM host, per release and per change that names a hot path | The benches of [benchmarks.md](benchmarks.md); a figure counts with its authority |
| Deployment failure drills | A cell of real hosts, per release | Process, host, store and network failures of a deployed cell: the acceptance scenarios that need units, a store and real partitions |

A drill allocates its own names (a sandbox ID tag, template and tenant names under a prefix of its run), its own devices (ublk and loop devices it
records as it makes them), its own network planes (a hub and transit pool of its own) and its own cleanup records, and removes only what its records
name: it never stops, deletes or reconfigures a process, table, route, mount, device or lock another run made.

The regression runner runs the drills in lanes, each drill in a slot of planes it claims. In a drill every node keeps a small stock (8 network
slots, 64 devices, and at most 8 VMM processes made ahead with their leaves) instead of the depths a node keeps alone on a large host
([vmm/README.md](../vmm/README.md#process-pool): 2,254 idle processes for each node), so a drill takes of its host what its own sandboxes need,
alone or beside others; a depth a drill sets lower stays. `--pool-stock` names another stock, and `shipped` keeps the shipped depths, for a
measurement on a host that runs nothing else: a figure from one stock is never compared with one from another.

Every step of a drill comes to one of four things, and the drill's last line counts each: `RESULT passed: 41 passed, 0 failed, 3 unported,
1 skipped`.

| Verdict | The step | The drill |
|---|---|---|
| `PASS` | Ran, and the product did what the step says | |
| `FAIL` | Ran, and the product did not; or could not run and no list names it | Fails |
| `UNPORTED` | Did not run: AgentRun lacks what it needs, and `scripts/unported-steps.tsv` names the step and the open issue | Passes; the regression runner reports it as `PARTIAL`. A strict run (`ACC_STRICT=1`, `scripts/regression.sh --strict`), the one before a release, fails |
| `SKIP` | Did not run: this host or the options of the run leave it out | Passes |

The list can only shrink. A listed step that passes fails its drill until its line is removed, and a line whose issue is closed, or whose step
no drill names, fails `scripts/verify.py`. The steps that fail in a run and did not fail in the report of its base (`--base`) are the
regression; the counts are not.

`scripts/regression.sh` runs every drill of its list in lanes, the longest first where `--base` has their times, else those with the most nodes;
what measures the host (the single-node populations and the cell's burst) runs alone. Its test fails for a mode of the cell drill that no entry of the list uses
and no line gives a reason for. The two drills over PostgreSQL need `--store-postgres` with a database of the caller's, and are skipped without it.
`--changed COMMIT` runs only the drills that the changed files can break, by a table in the script, and every drill for a file the table does not
name: it serves while one works on a part. Before a branch lands, and before a release, the whole list runs.

A drill gives the host back what it took of it. A ublk device outlives the process that served it, since the next process of its node takes it
back, so a drill that kills a node starts that node's remote process once more at its end; a device that a record of the node still names then
fails the drill. The runner lists the host's devices before its first item and after its last one, and its row `devices` fails where one that the
run made is left and nobody holds it.

`scripts/kubernetes-acceptance.py` runs what is shipped for Kubernetes: it builds every image from the container file, starts a cluster of its own in a container, applies the
manifests with their placeholders filled in, and asks for what they promise: every replica ready within 60 s, no failed request while the ingress, the API servers and the store are
rolled out, the listeners that a policy closes, a replica that stands still out of its Service within 30 s, the desktop's page and socket through its proxy, and the store's nightly copy.
A stand-in registers as the cell's node, so it needs Docker and no KVM; it is not in the runner's list.

`.github/workflows/night.yml` runs each night what a change has no time for: a thousand seeds of each simulated workload with
`scripts/seed-sweep.py`, the property tests with 5,120 cases each, and the store's tests on PostgreSQL 14 and 17, since
only 17 and later bound a transaction by themselves. The seeds move each night, since a fixed range finds nothing after its first pass. A seed that breaks an invariant turns the
night red; the run's artifact holds a page for it with the invariant, the command that replays it and the end of its trace, and the seed
becomes a test beside the fix. The property tests run in a bound of 12 GiB of memory: a program that takes more is ended alone and named in
the log, where a runner without memory would lose its log. What the budget left out is reported as not run. No job runs a guest: the drills run on a Linux/KVM host by
hand, with the regression runner.

A CI runner lacks what a node has, a VMM binary for one. `scripts/runner-skips.tsv` lists the skips of the privileged suites that it may have;
any other fails the job.

## Rules

1. **A test may not assert a defect**: a test that pins wrong behavior is a bug, and a fix starts with a failing test of the right behavior.

2. Concurrency is tested with more than one thread, each operation more than once, several roots and devices, and every fault point and kind the code has.

3. A test that needs Linux says why, and is marked on the smallest item.

4. A shared host runs tests in an acceptance slot of its own; nothing stops processes, tables, routes, mounts or locks a run did not make.

5. A number counts only from a host no other node shared; a shared-host number is an upper bound and says so.

6. A check that cannot run is reported with its cause, never as a pass.

7. **An intermittent failure is a defect until its order is captured.** A test that fails one run in N is run with the order of
its events printed until a failing run shows which order fails, and the fix starts from that order. A test is never loosened or
retried to pass: a range broker test that failed 5 runs of 15 on one host was a reader that lost a doubling of its window.

8. A performance regression of a commit runs only after that commit's CI and privileged Linux suites passed.

9. **A check states a value and its opposite**: before and after, with and without. A check that is only the absence of a log line, or that reads
back what the same guest just wrote, passes on a broken product. The change that adds a drill step says which break of the product it was seen to
fail on.

10. **Work that costs a round trip is counted by a test.** A restore that asks its origin for twice as much still restores, and no gate of
correctness sees it. The test `a_restore_asks_its_origin_for_what_it_always_did_and_for_no_byte_twice` holds one restore, and three at once, to
the requests, bytes and devices it names. A change that moves them changes the figures, and its commit says why.

11. **A guest that hangs is described while it hangs.** At half of a burst's bound, and again 2 s later, the harness reads the state and the
kernel stack of each thread of its VMM, the end of the VMM's log, and what the remote process has open for it (scenario
`further.34-guest-that-hangs`). After the teardown only a timeout is left.

## Hostile bytes

A decoder that takes bytes from outside the process's own trust has property tests over arbitrary bytes and over valid messages with bytes or
whole fields overwritten. They run with the unit tests, so every change runs them.

| Bytes from | Decoders |
|---|---|
| A guest's agent and its forwarded connections | The frames, control messages, forward and connect lines and boot arguments of the guest wire |
| A guest's network | The egress worker's DNS messages, ClientHello, protocol recognition, RPC records and NFS calls; the mount server's RPC records and NFS calls |
| A guest's disk | The host's ext4 reader, the overlay's records and the copy-on-write log |
| A tenant's image | Tar extended records, the EROFS readers |
| A published object | Layer files: LSMT records and index, ZFile records, jump table and frames, apart from it the frame index of a memory generation |
| A client of the public ingress | Tickets and forwarded metadata |

Each test holds: no input panics, in a build that checks arithmetic; nothing is read or taken outside the input; an allocation is bounded by the
input's length or by the format's own bound; a message read in pieces reads as the whole does; and what decodes encodes back to what decodes the
same, where the encoder exists.

## Models

| Model | Checks |
|---|---|
| Memory layers | Base, layers, runs, holes, joins, folds, remote and filled parts, pieces: every read of the model equals the read of the built mapping after random captures, folds and restores |
| Disk chains | Deltas, holds, pins, cuts, folds and rebases: the visible disk equals the model's after random operations and crashes between steps |
| Lifecycle | Each node state machine of [lifecycle/README.md](../lifecycle/README.md#state-machines): every command in every state, with crashes at every commit point |
| Anchors | The seven anchor transitions under concurrent callers and lost replies |
| One sandbox's protocols | An archived resume, a kill, a restore from a replica and a move from its commit on: every order of the steps of up to two servers, the settler, the nodes and the network over the store's own transitions and the rules that serve, with one or two answers lost, calls late, servers stopped or nodes cut off; and each of six rules left out in turn, which must break a promise. A fork is not in it: its order is drawn (`tests/forks.rs` of the simulator) |
| Collection | Condemn, deliver, decide, delete and republish, with delayed collectors: every order of events of one object with two copies, two nodes and two collectors, and each rule left out in turn, which must lose a copy; random walks of the collector over the store itself |
| Placement | The fair order against a decision that compares every tenant; the view kept in place against the view built whole |

## Interoperability

Each portable format is checked against an independent implementation where one exists: LSMT and ZFile layers against the upstream reader and writer (run as an unprivileged user in a chroot), EROFS
images against `mkfs.erofs` and the kernel's reader, OCI layers against `umoci`, the E2B facade against the pinned SDK's own tests, the agent wire against every agent with the wire scenarios.

`scripts/mount-store-test.sh` runs the mount server's volume over a real S3 server in a container: signatures, pages of a
listing, uploads in parts and conditional writes, by two servers of one prefix.

## Simulator

`agentrun-sim` runs a cell in one process with deterministic time and scheduling: deadline, node, churn, quota,
store, scheduling and warm workloads, each with faults (lost replies, silent nodes, nodes that leave for good, store errors, crashed replicas).

| Part | In the simulator |
|---|---|
| Placement engine, node view, claims, fault board, fairness, warm controller, admin worker, the store's logic; the node's placement actor (wait tickets, offers, their bounds, lives and refusals) | The production code |
| The rest of a node (its ledger, how long a start takes and whether it fails, its idle stock), the placement worker with its channels and timers, the API server's create path, the network | A model of each: a defect of the real one is found by its own tests, not here |

The actor runs over the ledger of the simulated node, with the settings a node starts with and the clock of the run. The
node's beat of 5 s is that of `agentrun-domain`. Creates arrive in an open loop at the rate asked for, whatever the cell
answers. Two settings change what a run measures:

- `--reports-at-beat`: nodes state their state at their beat only, where they otherwise do so at every change too. Every
  invariant holds in both. In a saturated cell (`scheduling`, 8 nodes, 60 creates a second for 120 s, seeds 1 to 3, the
  same arrivals in both) nodes that report at the beat only had 13 to 15 % fewer creates placed.
- `--service-us turn,answer,create,report`: how long a replica's engine holds its state, in microseconds: 5, 3, 10
  and 3 by default, as the scheduling bench measures it. Larger times let queues grow in a replica; with zeros an engine is
  infinitely fast.

Three searches need no cell. `restore-workload` lives archived sandboxes on three nodes over the store's transactions and the rule by which a
pending restore ends: confirms are lost, restores arrive late, nodes fall silent or start again, and the settler reads, asks and writes at
different moments. No two nodes may hold a run of one sandbox at an accepted tenancy, and no anchor may go back to its archive while its target
holds the run. The node in it is a model; three defects planted in that model are each found within 256 seeds. A search over many seeds is run in parts:

```sh
agentrun-sim --workload restore-workload --seeds 0..1000 --only-failures
```

A run of the whole cell that breaks an invariant is made small before anyone reads it. `--reduce DIR` takes away nodes, replicas, tenants, load,
message loss and faults, one at a time, and keeps what still breaks the same invariant under one of the twenty seeds of its block; a run draws everything from
one stream, so a smaller run may need another seed. It writes the run that is left as a file, which `--run FILE` replays, and the lines of its
trace that name the violation's sandbox, creates, node or tenant. The time a run settles in is never cut: a create that had no time to end would look
like a lost one.

```sh
agentrun-sim --workload churn-workload --seed 7 --reduce /tmp/reduced
agentrun-sim --run /tmp/reduced/churn-workload-7.json --trace
```

A run keeps its store in SQLite and its derived state in memory. Two flags put servers there, and the same seed must then do the same, to the digest:

| Flag | What it does | What it finds |
|---|---|---|
| `--store-url URL` | The control store is a PostgreSQL, in a schema that the run makes and drops | A statement that PostgreSQL answers otherwise than SQLite |
| `--redis-url URL` | Every quota and deadline call goes to that Redis too, through the production scripts | An answer or a counter that differs from the backend in memory: the invariant `derived` |

The run still does one call at a time, so transactions that meet each other are the subject of the store's own tests on PostgreSQL. Redis reads its own
clock: before each quota call the end of a counter's trust is set as far from it as the simulated clock says. A run deletes only the keys under its own
prefix and never flushes a database. The night runs a hundred seeds of each workload this way.

```sh
agentrun-sim --workload quota-dst --seeds 0..20 --redis-url redis://127.0.0.1:6379
agentrun-sim --workload store-workload --seeds 0..20 --store-url 'host=127.0.0.1 user=me dbname=test'
```

The admin worker's coordinators run over the same store in two tests of the simulator's package. In `tests/forks.rs` it is the fork coordinator: the production reconciler, and
the nodes it calls are a model. Requests are lost, or arrive minutes after their sender gave up; nodes refuse, fail and fall silent; workers die between
any two steps. Every fork ends; a child recorded as ready has exactly the one sandbox that the fork names, a rejected child has none, and the store
refuses no step as malformed. In `tests/builds.rs` it is the publications of templates, the startup builds and the toolkit builds, whose nodes also forget a work as their processes restart and
come back as another incarnation. A publication that completed made one version, every object of which its node stored, and one that failed made none and left no checkpoint; a toolkit
and its operation end alike; no source outlives its build. `AGENTRUN_TEST_SEEDS=0..1000` runs other seeds than the forty of every change.

`mobility-workload` does the same for handoffs, replicas and host loss, and `cell-workload` for the features of a cell. Every kind of invariant that a
run of the whole cell checks has a test that plants its defect.

A protocol of a dozen steps is walked whole instead of drawn. `tests/warm_orders.rs` takes a round of the production warm controller through every order
(some 6,000, in half a minute) in which its calls arrive and are answered while a caller takes stock, a node is lost or misses a beat, the worker dies, an
answer is lost, a call arrives late, the tenant is at its quota or the stock is old. No key has more stock than its count and what a renewal or a call of
unknown outcome adds, a kill names only stock that a list of the same round showed, it leaves the count unless stock went another way since that list, and the rounds after
it bring every key to exactly its count. `tests/orders.rs` does the same for the counter of a tenant's quota.

A counter of the approximate quota is checked in both directions: a tenant's sandboxes stay within its limit and margin, but for those that no reconcile
could count and those whose create went on to another node, until their kill is due; and after each reconcile its
counter holds no more than the sandboxes that lived when the rosters were read and the charges taken since. A kill gives its charge back in a run as
the API server does.

A run ends with no charge, no operation older than 10 minutes and no room of an ended offer. An attempt whose
replica crashed before its silent node spoke again is counted, not refused: its sandbox lives until its TTL
([lifecycle/create.md](../lifecycle/create.md#charge)).

## Reporting

Every acceptance or benchmark run records: the commit, the commit the binaries were built at and the VMM's source digest where it differs, the binary digests, the host (CPU, memory, kernel, shared or not), the configuration, each result, and each failure with its log. A report
that omits any of these is not evidence. A benchmark report also carries its **authority** (`not_authoritative`, `shared` or `exclusive`)
and the host's pressure stall at its start and end; how a number is measured, compared and counted is
[implementation/benchmarks.md](benchmarks.md#the-method).
