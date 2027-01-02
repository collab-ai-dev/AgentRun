# Benchmarks

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | How a number is measured and when it counts (authority, baselines, A/B in turns, noise floors, quiet hosts, sample counts, population design), the benches and what each decided, the runs still owed, the control store bench, the admin worker's rounds, the scheduling harness and the sentry's performance comparison |
| Owner area | engineering |
| Depends on | [architecture/hot-paths.md](../architecture/hot-paths.md), [provenance.md](../provenance.md#measurements), [implementation/test-strategy.md](test-strategy.md#reporting) |

Every bench lives in the bench crate (`agentrun-bench`) and reports as [test-strategy.md](test-strategy.md#reporting) says. **The
parameters this design states as measured were measured by the source's benches** (the M-rows of
[provenance.md](../provenance.md#measurements)); they are not measured again to be adopted. A bench runs again only to qualify
AgentRun's implementation against them, to answer an owed run below, or to reverse a value.

## The method

### Authority

Every report carries an **authority**, decided by the bench, not the operator:

| Authority | When | Counts for |
|---|---|---|
| `not_authoritative` | A debug build, a host that is not Linux, a nested guest, or a simulated VMM | Nothing but the run's own flow |
| `shared` | The host was not attested exclusive, no pressure stall information could be read, or the CPU or I/O stall in `/proc/pressure` exceeded the baseline's | An upper bound, labelled so |
| `exclusive` | The operator attested the host (`--exclusive-host`) and the stall stayed within the baseline's | A result |

`--require-authoritative` fails a run that does not count. **A quiet host is checked, not assumed**: the check looks for other
nodes, held acceptance slots and the node's kernel tables, and also for any other VMM process and for host pressure, because a check
that sees only nodes missed another session's VMs starting during a run. A bench that cannot run beside others (the TCP relay bench)
refuses while any VMM or node runs. A population waits for a quiet host before each cell: the harness samples the host's process
table every 30 s and starts the cell after four samples in a row show no other VMM, regression, test suite or population; a cell
records the other runs it saw at its start and at its end, and a run that saw one is `shared`. A bench of one claim calls its result authoritative only when the host was also attested; a
release build alone is not enough.

A milestone exit that names an M-row passes when its bench runs on the host its row names and reports its result with its authority; it
fails where the result is worse than the row's value by more than the population's noise floor on the same host. A figure on another host class
is reported and decides nothing.

### Baselines

A **baseline** is built from at least 10 exclusive reports of one level, one host and one commit. Each metric's band runs from its
lowest to its highest value, widened on each side by half that range, so the host's own spread sets the band. The host key is a
digest of the CPU model, the core count and the kernel's major and minor version, **and the level's concurrency**: a burst is
never judged against the sequential baseline. The metrics are wall p50 and p90 and the p50 of each named server-timing phase. The
baseline files live in the repository, one per host and level; a change meant to cost time replaces its host's file in the same
commit, so a regression is always a visible diff.

The baselines of the levels are judged by `agentrun-bench-baseline`. Of any other bench, `scripts/bench-compare.py baseline` makes
one file of at least 10 exclusive reports of one tree, one host and one set of arguments, and `scripts/bench-compare.py judge` names
each figure whose median over the new reports is worse than the baseline's worst run. Both refuse a report that is not `exclusive`.

### A/B in turns

**`scripts/bench-compare.py ab --base REV --bench "COMMAND"` is the daily tool.** It builds the bench of both trees, each into a target
directory of its own, and refuses a pair of programs that name the same tree or not the tree they should: a shared target directory
has handed one tree's program to the other. A round runs each program twice, A B B A and the next one B A A B. The two runs of one
program in a round should be equal, so the most they ever differ by is the noise of that figure on that host. A figure differs only
where the ratio of the arms is outside its noise, the same way, in at least four rounds of five; at least five rounds count. A round
in which other programs used more than 5 % of the bench's processors (`--cpus`, with the threads that share their cores) is dropped;
`--shared` keeps it, and the result says so. It ends with 1 when a figure is worse.

Two arms run **in turns on one host in one session**: A, B, B, A, or interleaved rounds whose first arm alternates, judged on the
paired difference. **Read the pair, not the column**: one binary's burst p50 ranged from 10 to 18 ms between runs (M-104), so two
columns from different runs do not compare. A result smaller than the noise floor is not a result:

| Population | Noise floor (M-104) |
|---|---|
| A 1,000-restore cell | Two cells of one shape differ by up to a quarter |
| A sustained burst | Two identical bursts on different days differ by about 10 %; runs of different days do not compare |
| The sentry comparison | Group means of two guest boots differ by 0 to 3 %, one case of one binary by 5.7 to 9 %; an A/B of two builds in one boot with sixteen rounds, eight in each order, stays within 1 % for an A/A |
| A cell of five bursts of 1,000 creates of an application template | Two cells of one arm differ by 1 to 11 % in their first burst's usable median and by 0.2 to 4 % in the median of their later bursts (M-319) |
| A cell whose startup checkpoint holds services still starting | 14 of 50 such cells ran slow in every burst, at 2.5 times the VMMs' CPU and twice their memory: a mode, not noise; of 16 cells built settled, none (M-295) |

A population of an application template runs **at least five cells an arm, the arms' cells in turns**, and judges the arms by the
order of their cells: an arm whose every cell beats every cell of the other has, for five cells against five, an exact two-sided p of
2/252. A cell keeps the mode of its first burst (fast or slow) for all its bursts, and cells next to each other differ, so one cell an
arm decides nothing.

### Evidence

A run counts only with its evidence committed beside the design it decides: the commit, the command, the host's state at the start
and at the end, the figures the conclusion rests on, and the analysis. Evidence stays small (tables and the few raw files a figure
needs, never whole logs). A shared-host figure is labelled an upper bound wherever it is quoted.

### Sample counts

| Measurement | At least |
|---|---|
| A p99 | Hundreds of samples: a p99 of 30 samples is the slowest sample or the one before it |
| A published population figure | 30 samples, with its cell's label |
| An exec latency on a quiet host | 1,000 samples |
| Idle density | Three runs, reporting the p50: the first run on a host has more page cache to give |
| A burst | More samples than the stock it drains: 256 samples fit in a process pool of 1,024 and measured the stock; 4,096 at 32 in flight measured its refill |
| The sentry comparison | 3 rounds and a warmup a case, the arms' order rotated each round |
| A burst of an application template | Five bursts of 1,000 a cell: the first burst is reported apart from bursts 2 to 5, which meet what the first left on the node |
| Lock and CPU profiles | A traced or profiled cell gives where time goes, never how long: its latencies are not quoted (usable 7.5-7.9 s traced against 2.7 s untraced) |

### Populations

1. **Two cases a burst**: the restore case ends when the agent took the hello (`Applied`); the read-back case has every guest read
its memory back, and holds the remote process's peak. A design that helps one can hurt the other.

2. **Cells are named** by memory form (device or part), distribution (none, heads, flat, full, filled), and distinct or grouped
checkpoints, so a figure always names the cell it came from.

3. **Every high-concurrency population records**, beside its latencies: the remote process's threads by name at the peak and at
rest; `KernelStack`, `Slab` and the remote process's resident memory; TLB shootdowns; the voluntary and involuntary context
switches of the remote process and of the vCPU threads; and, where these show a cost, restore p50 and p99 at device queues 4 and 2.

4. **Cache state is set, not inherited.** The harness drops the host's page cache **last before each burst**, after every step that
writes the template on the consumer (a push writes the template into the page cache, and a burst that meets it there is warm).
Before the drop it writes back each filesystem the run uses, one at a time: the scratch and its image, the store, and every data
directory of every node, a node's second and later disks included (pages a push wrote to a second disk and not written back stay
cached through the drop, and the burst meets them warm). A sync of the whole host waits on every block device, a guest's served
device among them. Each cell scrapes the consumer's control process and its remote process before and after the burst: the
control process alone counts its restores' reads of images ahead
([node/memory/layers.md](../node/memory/layers.md#catalog)), by started, left to a reading of the same image, and skipped in a burst. A cell also starts from a dropped cache: page cache that earlier cells left makes the burst
reclaim it as its guests fault in, and such a burst runs slower, not warmer (usable 8,543 against 5,340-5,393 ms, M-292's cells).
A "warm" flat cell is not warm (160 of 209 GiB of a 1,000-image cell were cached), a bench that reads its inputs whole measures
warm reads only, and a warmed arm's host memory a guest leaves out what the warming read, so it compares only with other warmed arms.

5. **Instrument traps**: a loop-device scratch has one queue of 128 tags, so at 1,000 guests it measured the loop (a population binds
a directory of the host's disk instead); `fsync` on a volatile overlay root writes nothing, and some distribution images ship
`force-unsafe-io`, so a write benchmark in a guest states both.

6. **A harness is verified by its flow first**, with a few guests; a population runs only after the harness's structure is right.

7. **The origin link caps no rate.** A delay emulator holds each packet for the whole delay and drops one that finds its queue full,
so its queue holds what the link carries in one round trip: the round trip in ms times 1,000 packets (12 Gbit/s), 1,000 at least.
netem's default of 1,000 packets carries at most 1.5 MB a round trip, about 50 MB/s at 30 ms, and drops a burst's packets (M-281):
every figure measured on such a link at a round trip above 1 ms is an upper bound of the link, not of the node. Every cell starts
with a fresh store whose descriptor tables, and those of any proxy in front of it, are grown before the first burst by 2,000
connections at once, each answered once. A cell records the emulator's queue limit and its drops.

8. **A burst arrives at once.** The client opens one connection for each request of a burst, or the one placement channel, before it
starts the clock, so every request is written within milliseconds. A burst whose connections are made inside it spreads 1,000
requests over 60 to 200 ms and answers sooner (create p50 204-228 against 440-639 ms); the two forms never compare.

9. **A burst of an application template names its end point.** Each create is timed from its call to: the node's answer; the guest's
agent ready (the settle frame of a placed create); the application's readiness probe answering; a command run through the
application answering; and the application's own service answering the ID of its template (**usable**). A service that answers
another template's ID is a failure class, `wrong_template`, that fails the run. Every call a create makes is kept as runs of
consecutive calls of one step that ended alike, at most 128 runs a create. One call's timeout is longer than the slowest step it
measures: a timeout inside the step makes the bench measure its own retries.

10. **An application template's startup checkpoint is built settled.** Its build waits until the image's process supervisor has
started every service and the guest has gone quiet (its vCPUs at most 10 % busy over 2 s), then 60 s, before its capture; a cell
names its settle in its label ([contracts/api/templates.md](../contracts/api/templates.md)).

11. **Every sandbox is a guest of its own.** After the idle window the bench writes a mark that names each sandbox into its guest,
reads the guest's CPUs, memory and clock, and once every guest holds its mark reads each mark back.

12. **A figure a guest is the host's, the stock's share taken out.** It is a host reading before the burst less one at the end of the
idle window, over the sandboxes created; the stock of empty VMMs changes size between the two and is counted apart. Other nodes
on the host are named.

13. **An instrument is verified before its figure is read.** A watcher matches a process by its process ID or its executable path,
not by its kernel name, which is cut to 15 bytes. A counter a figure rests on is seen to move in a smoke cell. The harness records
each block device's read-ahead at the burst, because a host tuning service may change it after the device is added.

14. **A run names its binaries.** A run may use release binaries built at an earlier commit only where no crate, contract, image or
third-party source changed between the two commits, checked by the VMM's source digest. A regression measurement starts only on a
commit whose CI and privileged Linux suites passed.

### Density under work

**The goal: on a full host a command takes at most 10 % longer in the guest than on the same host with few sandboxes, at the
median and at p99.** A full host's sandboxes are sold many times its memory and CPUs, so idle guests say nothing of it.
`agentrun-bench-density` runs the load, and its `compare` judges it.

| For | Baseline | What it gives |
|---|---|---|
| Recorded work of real agents (`--replay`) | 40 sandboxes, two for each of 20 templates, at the recorded pace, 6 windows of 600 s | **The verdict**: all kinds but `network`, by the guest's clock, at p50 and p99 |
| The bench's own mix (`--mix`) | 10 sandboxes over the full run's templates, all at work, the mix even, the full run's mean pause, 12 windows of 300 s without the first, each sandbox replaced after 30 commands | The memory of a sandbox, and a table of times by kind that is not judged: eight keys make no p99 |

1. **Only the count of sandboxes differs.** Same host, build, image, commands and pause. The pause counts by itself: a look around
takes 11.3 ms after a pause of 2 s and 11.6 ms after one of 10 s, on a host that is all but empty either way (M-395).

2. **No command is repeated in one old sandbox.** The guest keeps the names it met: a walk over all files takes 887 ms in a fresh
guest and 370 ms at its 49th time (M-395). A baseline's sandbox is replaced after 30 commands.

3. **A rare kind needs enough commands.** The p99 of 14 commands is their slowest one.

4. **The start is left out**: a run's first window, and the first 15 to 20 minutes of a full host.

5. **A report states its counts**: created against asked, commands, failures, replacements, refused creates. A run that held fewer
sandboxes than it was asked for fails, whatever its figures.

6. **Memory is that of the VMMs' leaves**, with the number of sandboxes and templates, and the host's available share beside it. Ten
guests of one template share less than a thousand do, so figures of different counts do not compare.

7. **A shared host gives a bound, not a result.** The report logs what else ran (`--others`), and `compare` leaves those calls out.

8. **One burst decides nothing.** A difference of 0.4 s between two settings in one burst each was gone over 8 to 16 of them.

9. **No swap, and no host setting changed for a run.** The report says what the host is.

10. **A run is checked for what it was**: the snapshot mode, the kernel, the image and its services, the settings the node says at its
start (`--node-log`).

Recordings are made from records of an agent's tool calls by `scripts/replay-recordings.py`; the records and the files of their
tasks have licences of their own and stay out of the repository.

**The interval decides, not the figure.** `compare` weighs each command of a recording once, however often it was played, and draws
the run's minutes again 2,000 times: `held` where the interval's upper end is within the limit, `exceeded` where its lower end is
above it, else `undecided`. A host's capacity is then a table, not a number: for each pace the largest count that held, with the
memory of a sandbox, the available share, the busy CPUs and the commands a second.

**One mechanism at a time.** Each is measured by a run without it (`--arm` names the run, and `parts` makes one table of the
reports). A setting of the node is a node of its own, with startup snapshots built under it: `scripts/density-populations.sh` makes the
node, the templates and the ladder of one such setting, and ends at the first step that the host does not hold.

**What a guest shares and what its VMM adds** is read from some VMMs closely, at each window's end: their proportional memory, the
images and memory images they map and how many of those only one of them maps, and what a VMM's leaf is charged beside its guest's
own pages and the page cache. The last is what the constants of `capacity.overhead` stand for
([node/admission-and-capacity.md](../node/admission-and-capacity.md#what-a-node-sells)): they stay goals until its p99 over guests of 1, 2 and 8
vCPUs and of 1, 4 and 16 GiB is measured, and the charge may then fall further than the leaf's limit, which has to hold the largest.

**Who works at rest** is asked of the guests themselves (`--guest-sample`): the programs of an image that still take CPU time or wake
up, over 30 s after each rest. A helper that asks ten times a second costs a full host more than its VMMs do
([control-plane/templates.md](../control-plane/templates.md)). KVM's own looks for work are counted beside it.

### Simulation

The scheduling harness and the origin models are **diagnostic, never a ceiling**. The harness's mock nodes run the production
placement actor with the production limits, not copies of them (tickets 256, 128 a scheduler and 64 a tenant; offers live
2,000 ± 200 ms; the event capacity), because a run with other bounds measures another system; its defaults are
32 nodes, 3 schedulers and an oversubscription of 1.0 (at most 8), and a report names each bound a run widens. What still differs
from production: the node ledger counts vCPU, memory and sandboxes only, and nodes answer from memory, with no VMM.

A run in **virtual time** (`--virtual-time`) answers what a policy does over long times: computing costs no time in it, so it shows
no rate and no saturation. A run in wall time shows both, with the nodes on the same host as the replicas. Before a figure is read:
the shortest live list, the largest backlog, the arrivals not sent, and the checks the report ends with (each create ended once, no
node oversold, what was admitted and not released is what the nodes hold). `--broken` breaks one part of the harness at a time, and
a test sees the check fail that must. A laptop lowers its clock when little runs, which reads as a slower scheduler: hold it up with
one busy process beside a wall-time run. A result bound to one origin's latencies (the startup floor's
adaptive figures) does not generalize to another origin.

## Catalog

What each bench measures, the host it needs, and the parameters its runs decided. Bench names are AgentRun's; the M-rows hold the
source's runs, and AgentRun's own where a row names its commit.

### Node lifecycle levels and bursts

| Bench | Measures | Host | Decided |
|---|---|---|---|
| Levels `warm`, `snapshot`, `template`, `exec` | A take of stock; a restore of the startup snapshot; a boot; an exec round trip. Targets 1, 50, 500 and 1.5 ms are design goals | KVM, release build | The per-level regression baselines |
| `snapshot --concurrency` (burst) | A closed-loop burst of restores | KVM, quiet | The refill concurrency 16 (M-44), the ready leaves (M-45), no in-kernel PIT (M-89), the Cloud Hypervisor stock (M-92) |
| `density` | Host `MemAvailable` given up by each idle sandbox, and what its VMM's leaf is charged where `--cgroup` names the node's group; only 2 vCPU / 2 GiB counts. `--density-start restore` measures restores of the startup snapshot, whose baseline is `density-restore`: a booted guest's judges no restored one | Linux | M-94 |
| `pause` | One guest paused with its memory, left for `--paused-secs` (5), resumed and asked for a command at once: the pause, the resume (the level's own figure) and the first command, each apart | KVM, release build | Whether a resume grows with the time paused; the other systems' resumes (below) |
| Exec levels | Exec at root, user, hardened and sandbox levels, in turn | Node | M-15 |
| Managed creates | Creates through the cell's API, paired with the network or not, refused creates counted | Cell | A toolkit's cost (M-12) |
| 1,000-restore populations | Restores from an origin on nodes that never held the checkpoint: memory form × distinct or grouped × size × round trip | Two nodes, KVM, an object store and a delay emulator, scratch on host NVMe | The restore concurrency 1,024, the process pool 1,024 / 2,048, the device stock 4,096 (M-77), kept devices (M-102), the hydration cap, the read advice gate 10 (M-53), read-ahead (M-59), playback (M-33), response pieces (M-78), base symlinks (M-88), start-wait reads (M-75), spare egress groups (M-64) |
| Churn | N slots create, exec, dwell 10 ± 5 s and delete; windows and residue | A fresh node for each N | The jail stock (M-46, M-47) |
| Admitted density | Restored guests until the node refuses | Lab host, no other node | The overcommit factors (M-43) |
| Application burst | Creates of startup checkpoints of 20 application templates over one shared base image, spread over them or all of one, sent at once on one node; each followed to usable; an idle window, then deletes and residue; per-guest cost by part; warmed `cold`, `first reads` or `whole` in turns | KVM, two data disks | The starts bound, the leaf weight until the guest answers, the VM and threads made ahead, read advice on root images, joined netfilter sends, no store sync (M-288, M-311, M-306, M-278, M-283) |
| Density under work (`agentrun-bench-density`) | Sandboxes that work: the memory of each by window, the time of each command, lives that end and are replaced, pauses beside the load, residue; two runs compared call by call | KVM; root, for the leaves | The limit is judged on recorded work ([density under work](#density-under-work)); no AgentRun run yet |
| Placed burst | Creates sent as a scheduler replica sends them, over one placement channel, timed to their settle frames; the consumer holds the checkpoint at `head`, `hot`, `full` or as settled forms | Two nodes | Placement workers by CPU count, one start bound, the ends' own channel, devices started ahead (M-287, M-290, M-301) |
| Cross-node application populations | A producer builds each template's startup checkpoint from its registration and publishes it; a consumer that never held it is pushed it at a level; origin 1 ms and 30 ms away; five placed bursts of 1,000 to usable | Two nodes, an object store, a delay emulator sized to its delay | The build over served devices that may fill nothing, `nopvspin`, the application settle (M-292, M-293, M-295, M-319) |
| Host probes | Kernel lock waits by class and process; KVM VM creates and their parts; `epoll_ctl` of the VMMs; VMM exit times; a histogram delta between two scrapes; a page-cache warmer | root, bpftrace | Diagnostic only: no latency of a traced cell is quoted |
| Parts of a start (`agentrun-bench-start-parts`) | Each part by itself, with no guest. `slots`: a network slot built, taken, recycled and swept in a namespace of its own, with or without others that change links; `processes`: a leaf made, a VMM process built for the stock, taken, spawned without stock and ended; `reads`: the read engine over an origin that answers late, for distant, adjacent, shared and held bytes, for fills, and for guests beside fills; `memory`: threads that touch a paged chain; `disks`: a VM's disk laid out and opened by depth, a delta encoded, an image decoded, a served disk read through the decoded cache; `devices`: `ublk` devices started, read, touched as mapped memory and stopped. All but `slots` and `processes` compare what they read with what was written | Linux and root for `slots`, `processes` and `devices`, a Firecracker for `processes`, userfaultfd for `memory`, the ublk driver for `devices`; else a temporary directory | Nothing yet: with its defaults a part is a check of some seconds. [Which command decides which default](#defaults-of-the-remote-process) |

### Control plane

| Bench | Measures | Decided |
|---|---|---|
| Scheduling harness | Production engines against mock nodes; offers on or off; virtual or wall time | Large creates (M-27), offers (M-66), fill levels and the large path (M-65), admitted operations (M-67), applier batches (M-28, M-68) |
| Placement | A choice over a sample against a look at every node, on one thread and on many | Sampling (M-25) |
| Placement concurrency | Threads, replicas, ingest, view and list | The view's memory (M-100) |
| Placement rounds | Whole engine rounds over simulated nodes; the time inside `place()` before its first wait | One call a create; fairness inside the engine (M-26) |
| Fact plane | Encoded sizes, the cost of a report, and the memory a replica keeps of a node | State reports (M-16, M-24) |
| Control store calls (`agentrun-bench-control store-calls`) | The store router over loopback on a real disk, SQLite and PostgreSQL, called by the API server's client: a sandbox's archive, resume, confirm and kill, reads of its anchor, polls of a registry at rest, resumes that race; by callers and by tombstones held | M-1, M-22, tombstone retention |
| Node store, node store burst | A commit beside readers; writer holds and waits | A shard a boot (M-42), the store build and background steps (M-52) |
| Owner lookup (`agentrun-bench-owner-lookup`) | The proxy's caches: a cell where no sandbox moved, those that stayed, and the mix; 1 to 64 threads | Padded shards (M-17), no lock on an empty shard |
| Ticket verify (`agentrun-bench-ticket-verify`) | The full check, a remembered ticket, one ticket on every thread, and more tickets than the table has places; 1 to 64 threads | The table (M-23, M-101); a shared lock and a use mark for each bucket. CI runs it with 1 and 64 threads: a remembered check may take at most 2.5 times longer beside the others than alone, once the processors are shared out |
| Public path (`agentrun-bench-hop`) | The public ingress and owner ingress over loopback, each on a runtime of its own whose processor time is counted: requests, the same to the SDK daemon's route, bulk data through 1 and 64 tunnels, a dial in clear, resumed and with a full handshake, and sessions that stand open and say nothing (`--cases held --sessions N --opening K`): opened in a second, the time of each, the processor time while they stand, and the memory of one, both hops, its client and its guest together. For the memory a run names one hop (`--hops tls`) | Kept mutual-TLS connections (M-69), the tunnels' copy; the SDK's route costs no more than another port (M-379) |
| Desktop (`agentrun-bench-desktop`) | The desktop gateway between a fake browser and a fake guest over loopback, on a runtime of its own whose processor time is counted: screen data of 1 and 16 sessions, input events alone and beside screen data at full speed, and the memory of 128 sessions | The buffers of the relay |
| Admission (`agentrun-bench-admission`) | A relay's place in a replica, taken and given back: the replica's bound alone, many tenants, one tenant, one sandbox; 1 to 64 threads | A count for each tenant and sandbox in padded shards: 0.15 µs a request |
| Head limit (`agentrun-bench-head-limit`) | The HTTP/1.1 server alone, without a socket: the library's own bound of headers and bounds of 128 to 512 | The bound of 256 headers on every hop: 0.2 µs a request, whatever the bound |
| Credential lookup (`agentrun-bench-credential-lookup`) | Who a token names, in a keyring of 10 and of 10,000 credentials, and a token of nobody; 1 to 64 threads | One table by digest: 0.18 µs, the same whatever the keyring holds (M-370) |
| Create cost (the ignored test `create_cost` of `agentrun-cp-api`) | A create from its bytes to its answer, less what the placement step held it; at 10 to 5,000 nodes, by kind of start | Profiles indexed when they are installed: 39 to 51 µs at the median, whatever the nodes (M-371). The goal is less than 50 µs for a create without stock |
| Facade cost (the ignored test `facade_cost` of `agentrun-cp-api`) | A read, a list of 100, a timeout and a create with 20 variables, from the bytes to the answer: native and through the E2B facade in turn, over one store and two nodes in the process | What the facade adds to a native call on one sandbox: 22 to 81 µs at the median; its list of 100 took no longer than the native one (M-378) |
| The SDK daemon's share (`r2.e2b.cost` of the acceptance suite, on real guests) | A create by restore and by boot, a pause and a resume, of a guest with the daemon and of one without it in two arms; the daemon's first call after each, and its later ones | What the daemon adds to each (M-377) |
| Control store load (`agentrun-bench-control store-load`) | The store's logic in the bench's process, over a store that is filled first: time, statements and reruns of each call, by callers ([below](#control-store)) | M-1, M-22, tombstone retention |
| Registrations (`agentrun-bench-control registrations`) | A cell after a power cut: 200 nodes register at once, 30 times, 16 at a time, while 3 API servers follow the registry in pages of 1,024; SQLite and PostgreSQL: the time of a registration and of a page. Each follower must hold the last registration of every node at the end | How many nodes one store takes |
| Version reports (`agentrun-bench-control version-reports`) | The commit of an archive and of a durable disk version, alone and while 100 nodes report the versions of 4 sandboxes each every second; SQLite and PostgreSQL. The store must hold the last list of every sandbox at the end | What the list of a tenant's versions costs the calls that a sandbox waits for |
| View (`agentrun-bench-control view`) | A replica's view of where every sandbox runs, at 10,000, 100,000 and 1,000,000 of them: its bytes for one, and the time to take in a change, to renew, find and remove one, and to walk over one | The view's memory (M-100) |
| Metrics (`agentrun-bench-control metrics`) | An increment of a counter, of a family by thread, of a sharded counter and of a histogram; 1 to 64 threads | The metrics layout |
| Stock replay (`agentrun-bench-control stock`) | Patterns of takes against the product's rule, which keeps a count, and a rule that follows the arrival rate: misses and idle unit-seconds. The patterns are generated from a seed, or read from a file of recorded takes; nothing else is random, so the figures are the same on every host | The stock rule stays |
| Template publish and start | Publication; a start from a snapshot or a boot; origin directory, S3 or external | Overlay roots, playback, the startup settle (M-60) |

### Network

| Bench | Measures | Host | Decided |
|---|---|---|---|
| Slot churn, conntrack, TAP datapath, hub hop | A slot's build, recycle and sweep; a rule a slot against a map; a hop's round trip | root, nf_tables, conntrack | The hub (M-10, M-46, M-47), shared conntrack deletes (M-62) |
| Egress load | Worker endpoint timings by family at 1, 10 and 50 guests | A real guest | The worker memory and the TCP budget (M-63), spare groups (M-64), Cloud Hypervisor offloads (M-93) |
| TCP relay | Splice against copy | Exclusive (refuses beside a VMM) | The relay path. In this repository the ignored test `the_cost_of_a_relayed_byte` of `agentrun-egress` reads the processor time of both |
| Policy (`agentrun-bench-policy`) | A document compiled from its JSON at 1, 32, 5,000 and 16,384 selectors; one connection judged by each, and by 1,024 rules of one selector; 1 to 64 threads | — | A rule is searched and not walked: a test holds 5,000 selectors to less than five times the cost of 32 |
| Spawn, cgroup spawn, VMM credentials, host command | A spawn beside held descriptors; a spawn into a leaf; credentials and Landlock; a command's deadline runner | root | Spawn into the leaf and its costs (M-51), the leaf's memory limit (M-48) |

### Disks, memory and remote reads

| Bench | Measures | Host | Decided |
|---|---|---|---|
| Local disk | Raw, QCOW2 and the delta engine in real guests of both backends; queues, allocate-ahead, segments, payload; fio | KVM, exclusive or labelled shared | Disk queues (M-82, M-83), allocate-ahead (M-79), segments (M-81), indirect descriptors (M-91), the direct payload (M-85), one submission a drain (M-86), the engine's idle cost (M-87), the guest's read-ahead (M-84), PCI (M-90) |
| Disk versions under load (`agentrun-bench-disk-versions io`) | Synced writes and mixed direct input and output inside a guest while versions of its disks are taken every 10 s and every second: the rate against the same guest without versions in the same round, percentiles, the longest request of each round, the time of a take, and the flushes that the guest sent. A run whose guests without versions have a longest request of 5 ms or more at the median is unsound: the host was busy | KVM, exclusive or labelled shared | How long a take holds a guest still |
| Disk versions, starts (`agentrun-bench-disk-versions start`) | Creates without a data disk, with an empty one, from a version on the node, from a version of the root, and from a version that only the origin has; each clone must show the mark of its version. With `--durable`, the time until a first and each later version is durable. The scenario `r1.measure.disk-versions` of the acceptance suite runs both parts short, on nodes of its own | KVM; an origin for `--durable` | What a start from a version costs |
| Local delta chain | Seal, attach and fold by depth | An ext4 filesystem for deltas | The tiered fold and the index (M-80), chain maintenance (M-35) |
| Run caps, mapped runs, layered guests | Run caps 1,024 to 65,536; a shared base against a copy each; pieces; joins | Linux, patched VMM | The run cap (256 a GiB, at least 1,024, the owner's choice), joins of 4, pieces (M-2 to M-7), a capture's direct writes (M-30) |
| Fetch paths | Fill, crowd, tail, stall and join over a simulated origin | A temporary directory | Hydration streams (M-34), the hedge ([decisions/remote.md](../decisions/remote.md) RM-4), the stall bound (M-74) |
| Miss window | Windows off and on by round trip | A temporary directory | The miss window (M-71), doubling (M-72), read-ahead (M-73), the class floors (M-70) |
| Codecs, CRC | Ratio, encode and decode by codec and level; CRC32C kernels | One pinned core | `zstd:1` for memory ([artifacts/formats.md](../artifacts/formats.md)), CRC32C folding (M-76) |
| Devices, prefault, served disk, realization | Device add, start and idle kernel memory; prefault reads; served reads; decode | root, the ublk driver | The device stock (M-77), kept devices (M-102), memory device queues (M-54, M-99), the decoded cache (M-97) |
| Residual encode, equal pages | An encode inside a handoff's stop; pages equal to their parent | A snapshot filesystem | Equal pages left out at the ends of a layered checkpoint's runs (M-61) |
| Capture writes, written pages | Direct against buffered capture; dirty log against pagemap | KVM | M-56, M-57, M-98, holes (M-58) |
| Guest reclaim | Re-reads after an idle; paced against always-on reclaim | KVM | The reclaim ages (M-49), the pacer (M-55) |

### Defaults of the remote process

Each default of the remote process that a measurement can decide, and the command that prints the figure behind it. Every option named is the
setting itself, so two runs that differ in it alone compare two values; `B` stands for `agentrun-bench-start-parts`. The figures count only under
the rules of [Authority](#authority), and a choice that a whole population must confirm says so.

| Setting | Command | Figure |
|---|---|---|
| The miss window | `B reads --steps far,row --delay-ms 10 --first-window-kib N` | `row` p50 and its requests, against what `far` takes longer |
| `remote_read.stream.max_window_bytes` | `B reads --steps row --delay-ms 30 --line-mib 500 --window-kib N` | `row` rate |
| `remote_read.stream.readahead_percent` | `B reads --steps row --delay-ms 30 --line-mib 500 --readahead-percent N` | `row` rate |
| `remote_read.hedge.quantile` | `B reads --steps far --reads 2048 --late-one-in 64 --late-ms 200 --hedge-quantile Q`, and with `--no-hedge` | `far` p99 and its requests. Fewer answers than `1 − Q` must be late, or a late one is what the quantile expects |
| `remote_read.body_stall_percent` | `B reads --steps far --reads 512 --stop-one-in 50 --no-hedge --body-stall-percent N`, and without `--no-hedge` | `far` p99 and its requests. The hedge meets most answers that stop before this bound does |
| `remote.demand_ceiling` | `B reads --steps far --threads 512 --line-mib 500 --demand-ceiling N` | `far` p50 and rate |
| `remote.background_budget`, the class floors | `B reads --steps fill,beside --fills 256 --line-mib 500 --background-budget N` | `fill` rate, against `beside` p90 |
| `remote.window_budget_mib` | `B reads --steps row --threads 64 --line-mib 500 --window-budget-mib N` | `row` rate |
| The hydration streams | `B reads --steps fill --fills N --fill-kib 4096 --line-mib 500` | `fill` rate |
| `remote.decoded_cache_mib` | `B disks --disk-mib 768 --decoded-cache-mib N` | `served-again` p50, and the blocks that came from the cache |
| `remote_memory.device_queues`, `remote_block.device.queues` | `B devices --queues N` | `random` and `touch` rate by threads, against `start` p50 |
| `remote_block.device.queue_depth`, `.max_io_bytes` | `B devices --queue-depth N --max-io-kib N` | `random` and `row` rate |
| `remote.device_ring_threads`, `remote.device_io_threads` | `B devices --devices 64 --ring-threads N --io-threads N --delay-us 500` | `random` rate by threads |
| `remote.memory_read_ahead_kib`, `remote.image_read_ahead_kib` | `B devices --read-ahead-kib N --delay-us 500` | `touch` p50 and rate |
| `pool.ublk` counts and marks | `B devices --at-once N` | `start` and `stop` p50: what a device that no stock has costs a start. How many are wanted at once only a burst tells |

No command decides the others. `remote_memory.playback_budget_mib` is decided by a restore of a guest larger than the budget. The deadlines
(`remote_read.guest_read_deadline_secs`, `remote_block.device.worker_stall_secs`) and bounds (`remote.chain_index_mib`,
`remote_block.lower_device.max_devices`) are limits that a sound host never meets: no speed follows from them.

### Guest and VMM

| Bench | Measures | Host | Decided |
|---|---|---|---|
| Tools boot | Tools drive formats and transports, rotated | KVM, warm cache | No default changed |
| KVM guest (`agentrun-bench-kvm-guest`) | One guest without a node: workloads, secondary page tables, the end of its VMM, restores whole and over a layer in 1 to 4,096 runs, one start's optimization left out at a time (`--without`), and many restores at once (`--together`); PVM against hardware KVM; extra boot arguments. The report names the KVM module | KVM, no other guest | `i8042.dumbkbd` and the agent's accept (M-96), mitigations |
| Paths into a guest (`agentrun-bench-guest-paths`) | `commands`: one short command over a connection that is kept and over a new one, the latter split into ticket, connection and command; what a user, a terminal and a hold on all that it starts add. `transfer`: MiB/s each way through the agent's files, a port stream and, where the host gives the guest an address to dial (`--nic-listen`), its network card; the processor time of the node and of the VMM for each GiB | On the node; `agentrun-bench-guest` linked statically | M-11 |
| Vsock device (`agentrun-bench-vsock-device`) | The loads that guests put on a VMM's vsock device, one after the other on a guest of one program that the bench boots itself: a message on one stream and on many, messages that all reach the device at once, as many streams as the device takes and one more, bytes each way over one stream and four, messages beside streams that move bytes or whose guest does not read, and a stream ended in every order. Each tells its bytes, its time, the guest's interrupts and the VMM's descriptors, and fails where a byte is missing, a message waits too long, or a stream or a descriptor is left. For each VMM after a change of its vsock device or of the guest's kernel | KVM; `agentrun-bench-guest` linked statically; no node | No default: it guards the device |
| Class isolation | A probe's latency beside neighbours by class | root, quiet | `cpu.idle` for best effort |
| Startup settle, overlay, freeze | A restored guest's first command and agent wait; overlay sync costs | Node | M-60, M-95 |
| Agent guard | An idle agent's footprint; a guest at its memory limit | KVM | M-103 |

### Further scenarios

The lifecycle bench has these levels: besides the four above, `pause`, `churn`, `managed-cell-warm`, `managed-cell-snapshot` and
`managed-cell-template` (the managed creates), `data-plane-exec-rtt`, `sandboxed-exec`, `host-resident-density`, and the rows
below. Its common defaults: 3 warm-up and 30 measured samples, 2 vCPUs, 2,048 MiB, a 60 s create timeout. The `template` level
reports which samples a pool served (`hit`, `miss`, `mixed`, `unattributed`, `unread`), and a sample whose source disagrees with
its level fails the run.

| Bench | Measures | Parameters |
|---|---|---|
| `template-batch-supply-rate` | Synchronous batch creates, in sandboxes a second | Batch 20; no target |
| `warm-fixed-arrival-rate-scan` | Takes of warm stock at fixed offered rates | Rates 25, 50, 100, 200, 400 a second; pool 4; 30 s pool wait; the control token |
| `virtio-fs-lifecycle` | A filesystem device's cold plug, first lookup, a busy unmount refused, the rebind at pause and resume, a lookup after a restore | The device tag; a 60 s busy hold |
| `snapshot-fanout` | Restores of one checkpoint up to the sample count, none torn down until all are built | The checkpoint; target 50 ms (a design goal) |
| `resume-local-memory` (and `resume-paged-memory` where a pager serves) | A rollback with memory on disk; pages faulted | The sandbox, the checkpoint, the remote process's metrics |
| `snapshot-restore-first-outbound-packet` | Time to the first outbound packet after a restore into another slot | A 90 s probe budget |
| Rule-per-sandbox sweep | Per-packet cost of one nf_tables table a sandbox against one static table with map elements, as a slope against live sandboxes | 1, 100 and 1,000 sandboxes; 20,000 round trips after 2,000; 2 s blasts |
| Reference upkeep | The cost of keeping a delta's references, and the next zero-write checkpoint's disk work | 1,024 MiB disk; deltas of 8 and 64 MiB; parent writes 0 and 16,384; 7 samples |
| Peer closure | A closure moved between range endpoints with no origin, optionally restored by a real VMM | 16 MiB disk, 4 MiB dirty, 4 MiB memory, no compression, 120 s; a retention drill, pre-copy, flat only |
| View directory | One change published to the API server's view, whole copy against sharded | 10,000, 100,000 and 1,000,000 sandboxes; 500 ms a measurement |
| Realized start | A flat start against a lazily read one | 5 creates |
| Guest mechanisms | A process wait and a loopback HTTP call inside a guest, alone | 200 samples after 20 |
| Filesystem I/O | One workload run alike on the host, in containers and in guests | 1,024 files; one worker; flush `persistent` or `ordering` |
| Host and container disk baselines | An fio suite over owned host files, and the same in a container | 10 s, 4,096 MiB, io_uring, XFS scratch |
| Publication populations | A checkpoint's publication time by guest memory, split into copy, encode and send, by image and by chain | 2, 4 and 8 GiB; 256 MiB dirty |
| Startup reclaim | What a startup checkpoint keeps of its build's page cache, shed and not shed | 1,024 MiB guest |
| Tracing companions | Guest fault waits and served-disk read latency; who holds `rtnl` in 10 ms slices; VM exits and faults in a restored guest's first milliseconds | bpftrace, sourced by the population runs; diagnostic only |
| Launch A/B | A baseline commit against the commit under test: jailed cold, jailed pooled, and managed warm where a cell is reachable | 30 samples; 10 warm samples after 1, 120 s wait |

**Harness facts.** A nested host is one whose `/sys/hypervisor/type` exists or whose `/proc/cpuinfo` names a hypervisor. The
stall is the change of `some total=` in `/proc/pressure/{cpu,io}` in parts per million, against the baseline's highest stall. The
snapshot level's phases are `vm_start`, `agent_connect`, `agent_handshake`, `agent_ready` and `total`; the template level's
`vm_start` and `agent_ready`. Against a baseline, `slower` and `missing` fail and `faster` passes. The host memory sampler reads
each VMM's proportional memory, anonymous and file, every second, and resets the remote process's peak. The 1,000-restore
populations also vary the root (`image`, `remote`) and the loss (0 and 0.1 %) with round trips of 1, 5 and 25 ms; the fetch
paths bench also runs `promote`, with defaults of a 30 ms first byte, 60 MiB/s, 256 MiB fills and 1, 4, 8, 16 streams.

### Guests of another system

No figure of AgentRun exists for a Windows, macOS or Android guest. Evidence (sandbox-lab): single readings on a shared host: a create from
a startup checkpoint in 0.15 to 0.43 s (Windows) and 0.08 to 0.16 s (macOS), a resume in 0.61 to 0.68 s and 0.84 to 1.79 s. They are taken with the
levels above; the defaults of the levels are for a small Linux guest, so a run names the guest's own shape, create timeout and command:

```sh
agentrun-bench --level pause --template NAME --vcpus 4 --mem-mib 8192 --create-timeout-secs 600 \
  --exec-argv 'C:\Windows\System32\cmd.exe' /d /c 'exit /b 0' --token-file FILE --exclusive-host --output REPORT
```

The bounds are design goals, set well above those readings so that a miss is a change in kind and not noise; the first baselines replace them.

| Figure | Level | Windows | macOS | Android |
|---|---|---|---|---|
| Cold boot, p95 | `template` | 60 s | 35 s | 25 s |
| Create from the startup checkpoint, p50 / p99 | `snapshot`, 300 samples, once with the page cache dropped before each | 300 / 600 ms | 200 / 800 ms | 120 / 300 ms |
| Resume, p95 | `pause`, at 5 s, 60 s and 10 min paused | 1.0 s | 2.0 s | 1.0 s |
| An exec, p50 | `exec` | 20 ms | 20 ms | 10 ms |

Beside them, for each system: the first command after a create and after a resume; the private memory of ten guests of one checkpoint
after 1, 10 and 60 minutes; the CPU of an idle guest, with and without a desktop connection; and the streams of the agent against the Linux
agent's. A report gives each step apart and no total. A build of another profile, which kill-point tests may use, is never compared with a release build.

## Owed runs

Each is a run the design names as owed; none is a precondition of building AgentRun. A run is filed with its command, the host it
needs (quiet, lab, cell), what it decides, what must exist first, and its state.

| Decides | Run |
|---|---|
| Regression detection | The first baselines (10 exclusive runs a level and host, and of each control-plane bench) |
| Burst defaults | 400 and 500 distinct restores; device spare buffers; playback floors at 16, 32 and 64; local resumes in a burst; the writer's hold histograms at 1,000 × 2; the cross-node application cells again with the page cache dropped before every burst, at 1 ms and 30 ms (no cell has run so; M-319's cells met the page cache their push left); a burst of more than 128 distinct checkpoints at the default started devices |
| Distribution (application templates) | The origin's requests by object (base image layers, memory chain, writable disk) through a first start 30 ms away, with and without the memory record held; why twenty templates held `hot` or `head` take 12 s to usable in their first burst at 30 ms where one template takes 4.2 to 4.5 s; every earlier figure with a round trip above 1 ms on a sized link |
| Guest path (bursts) | The Cloud Hypervisor burst whose last fifth answers its first vsock connection 0.35 to 1.3 s late (one burst in six); the 0.6 to 1.7 s of a create's answer no stage covers (one burst in six); the first command of a create, which takes about three quarters of its time to usable; a restore of a snapshot built with the reclaim stopped |
| Remote process at scale | The demand ceiling of 1,024 (needs an object store); an idle population of N backings; the window budget of 512 MiB against others |
| Density under work | The two baselines and a full host, for each VMM: the count of sandboxes that R1 names, and the budget of a sandbox at work |
| Admission and density | The start gate at 256, 1,024 and 2,000 restores; the memory brake; a disk filled by guests; NUMA placement; **a replay of agent tool calls at 1 to 32 rounds, which decides the CPU factor 20 and the 30 s page age** |
| Stops and handoffs | Snapshot and pause stops at 16, 256 and 1,024 MiB dirtied; a replica's round |
| Placement | An 8-node cell; offers and scheduler concurrency on fixtures with seeds; `results` against `alone` p99 |
| Distribution | Codecs, backends, origin delay and the miss window together; flat images at 25 ms round trip and 8 GiB; four consumers of one template; an external origin |
| Network | A churn of 300 for a host's IPv6 route; flows from a generator; the TAP queue on a quiet host; inline policy costs |
| Guest path | Exec levels on a quiet host; file transfer; the handshake's breakdown; a PML dirty log |
| Guests of another system | The first figures of each ([above](#guests-of-another-system)): whether a resume pays for cold memory, and whether it grows with the time paused, which decides a read-ahead of a sandbox's own capture and what a guest's clock is told |
| Disks | The Cloud Hypervisor random-write gap; trims and the trim budget; cold Cloud Hypervisor density; peers over HTTP/2 against QUIC |
| AgentRun's own additions | The CRCs of the delta formats on the capture and restore paths ([D-14](../decisions/register.md#deviations-from-sandbox-lab)); the build's optimization level and link-time optimization |
| Every shared-host figure this design quotes | A quiet-host rerun before it is published as a result |

## The admin worker's rounds

What a round of the admin worker costs grows with the cell. Two tests run every round over peers in memory and count the calls and the
bytes each peer gets, which no machine changes. A round's time is a simulated one: a call of the store or of Redis takes 1 ms, one of a node
or an API server 5 ms, and what the worker computes takes nothing. A node that never answers holds a call until the worker gives it up.

| Axis | Small | Large |
|---|---|---|
| Nodes, of which never answer | 20, 0 | 2,000, 40 |
| Sandboxes, one in ten of which moved once | 1,000 | 200,000 |
| Tenants with an approximate quota | 50 | 10,000 |
| Warm profiles of two sandboxes | 20 | 2,000 |
| Open startup builds; resumes that nobody finished | 10; 10 | 2,000; 2,000 |

Calls and time, on 2026-12-25 at `bdf83006`; the judgement of a new holder with the change of the same day that asks the silent nodes apart:

| Round | Small: store, Redis, nodes, API servers | Time | Large: store, Redis, nodes, API servers | Bodies | Time |
|---|---|---|---|---|---|
| Contacts, of a new holder | 2, 20, 0, 0 | 4 ms | 3, 2,000, 0, 0 | 226 KiB | 128 ms |
| Contacts, nothing changed | 2, 0, 0, 0 | 2 ms | 3, 0, 0, 0 | 222 KiB | 3 ms |
| Judgement, of a new holder | 22, 1, 30, 0 | 24 ms | 2,045, 120, 3,960, 0 | 1.5 MiB | 3.0 s |
| Judgement, nothing changed | 10, 1, 0, 0 | 11 ms | 29, 40, 0, 0 | 957 KiB | 54 ms |
| Judgement, the silent nodes silent for an hour | 11, 1, 0, 0 | 12 ms | 31, 80, 40, 0 | 960 KiB | 5.1 s |
| Moves, none open | 4, 0, 0, 0 | 4 ms | 4, 0, 0, 0 | 0 | 4 ms |
| Warm, of a new holder | 0, 0, 0, 20 | 4.8 s | 0, 0, 0, 2,000 | 135 KiB | 5.0 s |
| Warm, every profile empty | 0, 0, 0, 60 | 50 ms | 0, 0, 0, 6,000 | 662 KiB | 5.0 s |
| Warm, stock complete | 0, 0, 0, 0 | 0 | 0, 0, 0, 0 | 0 | 0 |
| Startup builds, until the last one ended | 105, 0, 50, 0 | 1.1 s | 20,008, 0, 10,000, 0 | 5.4 MiB | 3.0 s |

- **A cell at rest costs a few calls whatever its size.** What grows is the quota: a question about the sandboxes that moved for each 1,024 of
  them, and a write of the counters for each 256 tenants, every 30 s.
- **The two long judgement rounds wait for the 40 silent nodes.** A new holder asks the nodes that spoke lately about their resumes 16 at a
  time, and the silent ones beside them 64 at a time, for 2 s each: the first resume is settled after 8 ms and all of them after 2.7 s.
  Later the round waits once for the probes' 5 s, all at once. That wait has no lower bound here: on a stream that is held open one
  probe without an answer makes a node unreachable, so a shorter one would judge a slow node.
- The first warm round spreads its questions over 5 s on purpose. A warm create takes a node longer than 5 ms, so the time to fill a cell is
  that of its virtual machines and not the one of this table.
- **What a large cell's rounds take of a processor**, the worker's part and that of its peers in memory together, in a release build on an
  Apple M3 (medians of 3 runs, 2026-12-25): the first contacts 306 ms and the later ones 4; the judgement of a new holder 207 ms, 82 with
  nothing changed and 90 with nodes silent for an hour; the moves 0.5 ms; the first warm round 69 ms, one that finds every profile empty
  1.2 s and one with complete stock 14 ms; the 2,000 startup builds 237 ms.

The small cell runs with every test and has a fixed limit of calls for each round and peer (test
`a_round_costs_a_small_cell_no_more_calls_than_this`). The large one prints the table: `cargo test -p agentrun-cp-admin --lib
a_large_cell_keeps_its_periods -- --ignored --nocapture` (`--release` for the last column, the processor's work). Neither says what
memory a round takes.

## Control store

A bench of the control store's calls (anchor writes and reads, operations, the ready transition, condemnations) on SQLite and on
PostgreSQL, with concurrent callers, decides the store's throughput ceiling and its lock order's cost (M-1 is SQLite on a shared
host; M-22 compares SQLite and PostgreSQL on one disk).

`agentrun-bench-control store-calls --backend sqlite` measures a file of its own in `--dir`; `--backend postgres --postgres-bin DIR`
starts a server of its own there with the server's own durability and stops it at the end, and `--postgres-url-file` names one that
runs. A call is timed from its sending to its decoded answer. **A refused call is counted and never timed**: a store that refuses more
would look faster. Every round sends the same calls, so both databases must accept and refuse the same numbers, and the run ends with
1 when an answer is not the one its call must get. `--tombstones 0,100000` measures the same calls in stores that remember so many
ended sandboxes. `--planted-us` holds each call in the store, which shows that the timed interval contains it.

The first numbers (M-360), in microseconds at the median, are of a laptop that also ran other work, so they decide nothing about a
server and set no budget. Each is the middle of three runs, with their lowest and highest:

| Call | SQLite, 1 caller | SQLite, 16 callers | PostgreSQL, 1 caller | PostgreSQL, 16 callers |
|---|---|---|---|---|
| Read of an anchor | 71 (51-75) | 570 (352-616) | 448 (259-464) | 595 (489-637) |
| Poll of a registry at rest | 65 (44-79) | 717 (358-727) | 364 (341-438) | 702 (563-707) |
| Resume | 186 (147-219) | 3,132 (2,927-3,177) | 599 (590-908) | 1,130 (984-1,136) |
| Confirm | 327 (244-361) | 3,193 (3,007-3,368) | 1,176 (1,136-1,844) | 2,177 (1,961-2,358) |
| Archive | 545 (385-612) | 3,722 (3,382-3,877) | 2,089 (1,929-2,921) | 3,466 (3,383-3,565) |
| Kill | 191 (151-218) | 3,218 (2,901-3,356) | 562 (542-875) | 1,100 (959-1,112) |

One caller is served faster by SQLite, since its call crosses no second process. Of 16 callers PostgreSQL serves a resume, a confirm and
a kill in less time, since SQLite has one writer at a time. With 100,000 tombstones in the store no call was slower
by more than the spread between equal runs. Both databases accepted and refused the same calls in every run.

`agentrun-bench-control store-load` takes the same databases and drives the store's logic in its own process, so a call is one
transaction and nothing of HTTP. `--tombstones`, `--active`, `--archived`, `--objects`, `--templates` and `--nodes` fill the store
first; the size to report for a cell is 1,000,000 tombstones, 200,000 active and 50,000 archived anchors, 10,000 templates and 5,000
nodes. The report names each call with its rate, p50, p99, p999 and maximum, the fewest and the most **statements** of a transaction
(each is a round trip, so a server further away costs a call that many of them), and the transactions that ran again. A call that
fails makes the run unsound.

| Case | What one caller repeats |
|---|---|
| `anchor-read` | Reads the anchor of a sandbox that runs |
| `anchor-write` | Kills a sandbox that was never archived: one tombstone |
| `life` | A pause's operation, its archive, a resume on another node, the confirm, the kill |
| `archive-sizes` | The archive commit of 1, 30, 200 and 1,000 objects in turn |
| `template-read` | Reads a template by its name |
| `polls` | What API servers and workers ask all the time while nothing changes: the place of the policies, the node watch, the open operations |
| `collection` | One caller: the tenure, a condemnation of `--candidates` objects (1,000), its decision after the nodes claimed half, the purge |
| `mixed` | 4 callers of `life`, 16 readers, 10 pollers and a collector at once |

On the same laptop, under load (M-361), 16 callers ended 893 (857 to 948) lives a second on PostgreSQL and 122 (61 to 131) on SQLite, where
one caller ended 135: SQLite's one writer is the ceiling. SQLite's archive grows with the objects it names, 209 ms for 1,000 of them
against 38 ms on PostgreSQL, and holds every other writer for that time. The view, the metrics and the stock replay have their first
numbers in M-362 to M-364. One store took 10,200 registrations of nodes a second on PostgreSQL and 14,300 on SQLite with three followers
(M-365): at such a rate 5,000 nodes that all come back at once take half a second, which nobody has measured with so many.

## Turnover

What a cell keeps for every sandbox it ever had (an entry of a map, an open stream, a row, a slot) shows after thousands of creates, not
after the few of a drill. The acceptance scenario `r2.churn` holds a population that turns over: each slot creates a sandbox, runs one
command, keeps it for a while and ends it. One life in 20 pauses, one in 50 archives and resumes, one in 100 forks four children, one
caller in 200 leaves before its answer, and a replica restarts. The cell is three simulated nodes, two API servers, the admin worker and the
store in one process, so it runs without KVM.

Every gauge that counts something, the rows of every table, open descriptors, VMMs and resident memory are sampled, and a line through
the samples after the warm-up judges each (the median of the slopes between them, so that one late sample moves nothing). Memory may
end at most 2 % above where its line starts, and descriptors 10 %. No count may grow; one of a node may move by half the population, since the
scheduler divides that anew all the time, and so may the VMMs, since a fork adds four and a sandbox whose caller left lives on for 15 s. A table that keeps a sandbox after its end until the
collector prunes it is reported and not judged. Then the load ends, and within 120 s nothing may be left of it.

`agentrun-bench --level churn` is the same for one node with guests that are real: `--population` slots, each guest kept 10 to 15 s, 600 s for its
figures and `--duration-secs 3600` for what grows. It reads the sizes from the node's metrics, so memory, descriptors and network
namespaces are read by whoever runs it on the host. Scenario `r1.churn` runs it against one node for 40 s.

With real guests every life begins with a cold boot, which costs the host's time: on a nested host (6 CPUs, aarch64, M-373) bare Firecracker
VMMs of 512 MiB end 0.34, 0.41, 0.52 and 0.50 boots a second when 1, 2, 4 and 8 start at once, and the level's creates come at the
same rate with a median of 1.9, 3.3, 9.3 and 21.6 s. So `r2.churn` holds 6 sandboxes for 120 s there instead of 24 for 30 s, and
both ask only that each slot turned over.

A run in the tests lasts half a minute: it finds a leak of a count, and says of memory that it is too short to judge. Memory and descriptors are
judged from 16 minutes on, since a scheduler keeps an operation for ten minutes after its end and a node its end for fifteen, and only if ten
more follow. A soak is the same run made longer:

```sh
AGENTRUN_CHURN_SECS=3600 AGENTRUN_CHURN_POPULATION=300 AGENTRUN_CHURN_REPORT=/tmp/churn.json \
  cargo test --release -p agentrun-bench --test acceptance -- r2.churn --exact
```

## The head of a report

Every bench but the levels, the cold cell and the codecs opens its JSON report with one head: `build.commit`, the tree the binary was
built from (`AGENTRUN_BUILD_COMMIT` at its build), the binary's hash and profile, the commit of the tree the run was started in and
whether that differed, the command, the host, the load and the pressure at the start and at the end, other VMMs, nodes and benches
seen, and the authority with its reasons. `metrics` names each figure once, with its unit and which way is better: the names are the
same in every run with the same arguments, and `scripts/bench-compare.py` reads nothing else.

## Scheduling scale harness

`agentrun-bench-scheduling` has five commands, each of which writes a JSON report:

| Command | What it runs |
|---|---|
| `cell` | A single-process cell: independent production placement workers compete against production node actors with mock execution ledgers and local channels (state encoding and decoding, delayed views, asynchronous readiness, capacity release), at up to 5,000 nodes and 10 replicas, under an open-loop load. Faults: nodes that go silent with their connections open, all at once or one by one, for a while or for good; nodes that answer no call; nodes that join; late answers; faults; a broken change report |
| `round` | One replica's engine at a steady rate, with one node that never answers and one answer in a hundred ten times late: the engine's share of a core, the time inside `place()` before its first wait, and the messages |
| `placement` | One placement's parts on one thread: the choice of a node, the census, a report applied, the node list, a round beside 500,000 ended operations, a restore's plan, a fork's layout |
| `threads` | Choices, takes and reports of many threads at once |
| `facts` | What a replica keeps of each node, the size of a report, and its cost |

The workloads that count, each a set of `cell` arguments:

| Workload | Finds | Passes when |
|---|---|---|
| Turnover: 100 nodes turned over many times in virtual time, loads 0.94 to 5, offers on and off | Whether tickets, offers and fill levels help | Above load 1 offers place more than without them |
| Large creates: the same at 1,000 nodes and 1,000 tenants, loads 0.9 and 0.95 | Starvation of the largest shape | No create times out |
| Production shape: 5,000 nodes, 10,000 creates a second for 360 s, 1 % of nodes lost for good | What a lost node costs | At most 1 of 3,600,000 creates fails |
| Correlated loss: the same with 20 % of nodes silent at once for 60 s | Recovery | At most 11 fail; at least 8,000 ready a second in the worst 5 s |
| One tenant near its limit: 5,000 nodes, 1,300 creates a second of one tenant with 128 admitted, 20 % of nodes silent for 60 s | Charges that leak | Every create is ready |
| Fragmentation: 384 creates of 1 vCPU, then two of 48, on 8 nodes of 64 | Fill levels | Levels 100/100 place neither large create, 0/90 one, 20/100 both |
| Burst: far more creates than the cell takes, for a few seconds | The view collapse | Every node stays live |

Its results are diagnostic ([Simulation](#simulation)).

One set is recorded as an example: 1,000 nodes of 64 vCPUs, 3 replicas, 200 tenants and creates of 1 vCPU for 30 s, of which the first 10 s are not
counted. A start takes 10 ms and each way of the link 1 ms, so a create needs at least 12 ms. Medians of three runs, with the lowest and the highest:

| Creates a second | vCPUs sold | Ready a second | p50, ms | p99, ms | Cores, engines and replicas' runtimes |
|---|---|---|---|---|---|
| 10,000 | 32 % | 10,000 | 16.5 (15.6 to 17.6) | 42 (24 to 84) | 1.1 and 3.9 |
| 20,000 | 32 % | 20,000 | 24 (22 to 41) | 77 (74 to 256) | 1.6 and 7.1 |
| 10,000 | 90 % | 10,000 | 16.4 (15.6 to 17.4) | 24 (20 to 91) | 1.2 and 4.1 |
| 20,000 | 92 % | 20,000 (17,900 to 20,000) | 30 (21 to 40) | 97 (92 to 2,380) | 1.6 and 7.3 |

No create failed or ran twice, and no node was taken for silent in any of the twelve runs. The host was a laptop of 8 cores that also ran other
work, and the replicas, the nodes and the load share it: at 20,000 a second their threads were busy for more than 8 cores' worth of time, so that rate says
as much of the host as of the design. One run at that rate fell behind for some seconds, went over to offers and caught up; why was not looked into. The
spread between equal runs is larger than the difference between a cell a third full and one nine tenths full, so nothing is claimed about that. The numbers
set no budget (M-366).

## Sentry performance comparison

The comparison measures the sentry against native execution and against gVisor (systrap) over a fixed set of cases. It is performance,
not the functional gate of [sentry/gates.md](../sentry/gates.md), and it never stands in for that gate. Its numbers and the parameters
they chose are in [sentry/costs.md](../sentry/costs.md).

**Cases**: 320 in 12 groups, each defined in [sentry/bench-cases.toml](../sentry/bench-cases.toml) (its command, setup and cleanup,
server and client, parser, metric, unit, direction, timeouts and further figures; the file's header defines every field): micro 30 (lmbench, `perf bench`, sysbench, two controls: memory bandwidth and CPU), file 9 (fio `psync` on
`/work`), server 9 (redis-benchmark, ab and wrk against nginx, netperf, iperf3), workload 21 (shell loops, interpreter starts, git, tar,
ripgrep, find, ls, du, cp, sqlite, pip, npm, a parallel build), concurrency 13, oversubscribe 28 (8, 16 and 32 processes or threads
inside one sandbox), nas 16 (NFSv3 cached and uncached, and FUSE, each served by rclone inside the guest by the case's own setup, mounted
with the options of the guest agent's live mount), overlay 5 (an overlay of a work-disk lower layer and a tmpfs upper layer), start 2,
idle 2 (the metric is the memory of one instance, in MiB; its CPU, wakeups and threads are figures beside it), gvisor 46 (rows of 25
of gVisor's 26 benchmark programs, one row for each benchmark that a case picks), and calls 139 (one common system call or a small
pair a case, run by a static C program N turns; the figure is one turn in ns). Each case names its metric, unit, direction and
parser, or takes the defaults that the file's header gives. A run takes three more inputs, each optional: without one, its group is
left out of the plan. `--gvisor-bench` is the directory of gVisor's built programs (below). `--nas-tools` is a static rclone and
fusermount3; the cases' `needs` names the rclone version, so a run of another version measures them again in every arm.
`--call-sweep` is the static sweep program (`cc -O2 -static`); the run refuses a build whose list of cases is not the group's, and
marks its version; a new case or call raises the version.

**gVisor's benchmark programs** are `test/perf/linux` of gVisor at the commit of [bench-cases.toml](../sentry/bench-cases.toml),
built without Bazel:

1. Copy `test/perf/linux` and `test/util` of the checkout into an empty work directory, with a stub of Bazel's runfiles:
`RunfilePath(path)` answers the path's last name below the directory of the built programs.

2. In a container of Ubuntu 26.04, install `g++`, `make`, `cmake`, `python3`, `libabsl-dev`, `libgtest-dev`, `libgmock-dev`,
`libcap-dev` and `linux-libc-dev`. Ubuntu ships Google Benchmark only as a shared library.

3. Build Google Benchmark v1.9.1 from its release archive (SHA-256
32131c08ee31eeff2c8968d7e874f3cb648034377dfc32a4c377fa8796d84981), `Release`, its tests off, and install it.

4. Read the `cc_binary` and `cc_library` rules of the two directories' `BUILD` files: each rule's name, its sources (`.cc`, `.c`
and `.S`, none of `arm64` or `aarch64`) and its dependencies. Each `cc_binary` of `test/perf/linux` takes the sources of every
rule it reaches through dependencies inside the two directories, less `test/util/test_util_runfiles.cc`, plus the stub.

5. Compile each source once with `-std=c++17 -O2 -g0 -w -fpermissive -I. -D_GNU_SOURCE -DGTEST_HAS_PTHREAD=1 -pthread` and
Google Benchmark's headers; link each program `-static` with Google Benchmark's static library, every static `absl` library in
one group, `-lgmock -lgtest -lcap -lpthread -lrt`. Go on past a failed target.

6. The result is 26 programs. Their digest is part of the baseline's key.

**Guest**: one QEMU microvm of 4 vCPUs and 8 GiB, preallocated, booted `console=ttyS0 rdinit=/init aspace=on ia32_emulation=off panic=1 quiet loglevel=4` plus the run's extra arguments (part of the baseline key); each vCPU on its own physical core of one NUMA node (never CPU 0, the
least busy, none another run holds); `/work` a 32 GiB file in the host's RAM, trimmed each round; the guest kernel under test.

**Arms**: `native` (a shell running the case), `sentry` (the same under the sentry, `--confine /run/sentry-root --bind / / --bind /work /work`, a `--bind P P` for each
mount a case's setup made below `/work`, `--bind /dev/shm /dev/shm --uid 0 --gid 0 --cwd <dir> --exec`), `gvisor` (gVisor release 20261109, pinned by SHA-512, `runsc run` with `--platform=systrap --network=host --overlay2=none --directfs=true --ignore-cgroups --file-access-mounts=exclusive --host-settings=enforce`), `gvisor_nofp` (the same with
`--systrap-disable-fast-path`), `sentry_alt` (a second build, for an A/B), `sentry_ibpb` (the sentry with an IBPB at each switch of its address spaces, which a `prctl` before its start asks for), and `native_now` (the four `calibration = true` cases `null_call`, `stat`,
`open_close` and `fork_exec`, run natively in this boot whenever the native arm comes from the baseline).

**The gVisor bundle**: an OCI 1.0.2 `config.json` under `/run/bundles/<id>`: the root `/` read-write, uid and gid 0, the bench's
environment, all 41 capabilities in the four sets, `NOFILE` 1,048,576, no `noNewPrivileges`, host name `sentry-perf`; mounts `proc`, a tmpfs
`/dev`, `devpts`, `/dev/shm`, `sysfs` read-only, a recursive bind of `/work`; PID, IPC, UTS and mount namespaces and no network namespace;
run as `runsc --root=/run/runsc <flags> run --bundle <dir> <id>`. **Idle wakeups** are the change of the sum of
`voluntary_ctxt_switches` and `nonvoluntary_ctxt_switches` of every thread in the case's cgroup over the window, per second and instance.
**Tools** are the image's distribution packages, recorded in its manifest; the evidence ran lmbench 3.0-a9, sysbench 1.0.20, fio 3.36,
wrk 4.1.0, netperf 2.7.0, iperf3 3.16, redis 7.0.15, nginx-light 1.24.0, ab 2.4.58, ripgrep 14.1.0, sqlite 3.45.1, Python 3.12.3, Node.js
18.19.1 and npm 9.2.0, git 2.43.0, gcc 13.2.0 and perf of `linux-tools` 6.8.0. **Fixtures** (`/opt/bench`, `/work/lm`, the lmbench `hello`)
are made by the image build and by each case's own `setup`, which [sentry/bench-cases.toml](../sentry/bench-cases.toml) holds.

1. **Native and gVisor are a saved baseline** from another boot: a later run measures only the newest sentry and `native_now`. A case
that ran every round in an arm and failed keeps that failure as the arm's answer. A saved row keeps only what the report prints of
a round; a case's digest leaves out `calibration`, `geomean`, `more` and `client_timeouts`. A finished run made before the store
existed can be imported with its own key. The baseline's key holds the guest kernel, the
image, the measures' version, the guest's size, the rounds and warmup, the sample period, the extra kernel arguments, the `/work`
disk, the CPU model, the host name, the host kernel and the VMM's version, and for gVisor its flags and the digest of its benchmark
programs; each saved row also carries its case's own digest. A run on a newer switcher kernel may name the baseline's kernel. A
changed key re-measures every arm, which only the owner orders. A bench change that moves a result raises the measures' version.

2. A run saves its arms only when it finished and its host was at most 20 % busy at its start and at its end. **Busy** is
`100 * (1 - d(idle + iowait) / d(the sum of the first 8 fields of /proc/stat's cpu line))` over a 2-second sample.

3. **Operator rules, not code**: the two control rows must agree with the saved ones within 3 %, else the run is repeated;
`native_now` off the saved native by more than 3 % is reported beside the ratios, and the owner is asked before any run of every
arm. Every report explains `native_now` first. The report itself flags only a spread above 10 %.

4. Each case runs 3 rounds and a warmup, each run in its own cgroup with a `sync` before it. The arms' order rotates with the round;
with three arms or more it runs backwards in odd rounds, and two arms alternate which runs first.

5. A run **fails** a case on a non-zero exit, an unparsed value, a dead server, client errors (`Socket errors`, `Non-2xx`, failed
requests), or a process that outlives the cgroup's kill. An arm that fails its sanity run is dropped.

6. **A group's score is the geometric mean of slowdowns**: arm over native for lower-is-better metrics, native over arm for
higher-is-better, over the cases every arm finished, leaving out the two controls, the two direct-I/O fio cases, the two sleeps of zero time of `calls`, and `native_now`. **The group
`calls` is read by the time past native**, which the report lists in a table of its own: a call that the sentry answers itself costs
one round trip, about 500 ns, past native whatever it is, so its ratio says nothing. A case far above that floor is counted by a
tracer for what one turn asks of the guest kernel.

7. **An A/B of two builds** stays in one boot (`sentry_alt`), with an even number of rounds read by which arm ran first; sixteen
rounds, eight in each order, bound the arm bias at about 1 % (M-104); 48 rounds resolve about 0.3 % (M-251). Both builds come from
one tree, in one target directory of their own; a control build that holds the new code and never runs it separates code placement
from the change. Two switcher revisions cannot share a guest: alternate guests of each, each with its own native arm. Instructions are
counted as a run of 2N turns less a run of N, over N. Never compare absolute values across runs or hosts; direct-I/O
rows compare the sentry with native only (gVisor goes through its page cache); report p99 and the maximum beside a rate, and a
start as its time minus native's.

A run writes its inputs, the host's state at its start and end, the CPUs it pinned, the VMM command line, the baseline key, the
environment, the results, every output and sample, the host's CPU use, and the report. Lengths: the baseline of four arms took
3 h 24 min; a sentry-only run of the 320 cases 54 min (2026-11-27); `native_now` about 12 s (M-254).

Evidence: M-40, M-41, M-104, M-111, M-220 to M-224, M-251, M-254.
