# Sentry regression gates

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | What a change of the sentry, its switcher or its shared crates must pass before it lands: the parts of the final regression and their order, gVisor's syscall tests, the differential census with its run of a tenant with no root and its soak, the two fuzzers, the five runtime suites, the agent's drills, the lock order, the gate's inputs and acceptance rules, the driver, the saved baseline, and the procedure |
| Owner area | sentry |
| Depends on | [sentry/README.md](README.md), [sentry/switcher.md](switcher.md), [implementation/test-strategy.md](../implementation/test-strategy.md) |

## The rule

**A change of the sentry, its switcher, or the crates they share lands only after a full regression passes the gate**: gVisor's full syscall run, the whole census with
both runs of the dispatch fuzzer (the census's own fuzz on a new seed, and the fuzz workload alone on the default seed, [The fuzzers](#the-fuzzers)), the census of a tenant with no root, a soak of each census workload the change adds or changes, the five runtime suites, the agent's drills, and the order of the sentry's locks over a run of a build that records it. A subset is never reported as the regression. A switcher revision also passes its syzkaller run and its self-tests.
The gate is functional and reports no performance number; the performance comparison against native and gVisor is
[implementation/benchmarks.md](../implementation/benchmarks.md#sentry-performance-comparison).

A build, a boot or a started guest is setup, not a result. The regression is a result only when the gate prints
`SENTRY REGRESSION PASSES` for runs of one kernel and one set of builds. gVisor's syscall tests alone are no regression.
Evidence (sandbox-lab): historical record, 2026-11-14: a rebase passed gVisor's tests case for case, and the runtime suites and
the census found three defects those tests missed (a path that is not UTF-8, an `epoll` wait of more than 1,024 events, the order
of a child's end).

## The parts

The regression has seven parts, and an eighth (`census-soak`) where the change adds or changes a census workload that compares
its output. Each part is one or more QEMU guests ([The harness](#the-harness)). The names are those the gate prints.

| Part | What runs | Guest | Sentry build (role) |
|---|---|---|---|
| `gvisor` | Every case of [gVisor's syscall tests](#gvisors-syscall-tests) in the sentry, held to a native run of the same image | `min(nproc, 32)` vCPUs, 32 GiB | `gvisor-sentry` |
| `lock-order` | gVisor's full run again, with the sentry that records the order of its locks; the gate reads the orders and none of the results | As `gvisor` | `lock-order-sentry` |
| `census` | Every workload of [the census](#the-census), natively and in the sentry, with a dispatch fuzz of 600 s on a new seed | 4 vCPUs, 8 GiB | `sentry`, `fuzzer`, `oci` |
| `census-fuzz` | The fuzz workload alone, 600 s, with the fuzzer's default seed | 4 vCPUs, 8 GiB | `sentry`, `fuzzer`, `oci` |
| `census-one-user` | The census of a tenant with no root: each workload of the user, in a sentry that runs as that user with no capability | 4 vCPUs, 8 GiB | `sentry`, `fuzzer`, `oci` |
| `census-soak` | Each census workload that the change adds or changes and that compares its output, alone, for 30 rounds in both modes. No such workload, no such part | 4 vCPUs, 8 GiB | `sentry`, `oci` |
| `runtime <name>` | The test suite of each of `java21`, `go1.22`, `nodejs22.2.0`, `php8.5.11` and `python3.12.3` in the sentry, held to its native run ([The runtime suites](#the-runtime-suites)) | 16 vCPUs, 32 GiB | `sentry` |
| `agent-drills` | [The agent's drills](#the-agents-drills): the agent's own tests that start the real sentry as the agent starts it, in a census guest | 4 vCPUs, 8 GiB | `sentry`, `agent-drills` |

**The order**:

1. The driver checks the host and the inputs, builds the tree under test with its unit tests and its lint, builds the reference
where one is named, and boots the kernel once with each sentry build ([The driver](#the-driver)).

2. gVisor's tests run **alone**: the native baseline where the work directory lacks it, then the `gvisor` part, then the
reference's run where it is lacking. A loaded host ends some timed cases at their limit.

3. The `lock-order` part runs alone too.

4. The rest runs side by side, the longest first: for each runtime in the order `java21`, `go1.22`, `nodejs22.2.0`, `php8.5.11`,
`python3.12.3`, its native baseline where lacking, its test run, and its reference run where lacking; then `census`,
`census-fuzz`, `census-one-user`, `agent-drills` and `census-soak`. The driver starts the guests one second apart and holds
at most `min(available MiB / (runtime guest MiB + 2,048), CPUs / 16)` guests at once, and at least one.

5. The gate reads every part and prints its verdict ([The gate's acceptance rules](#the-gates-acceptance-rules)).

**The builds** come from one copy of one tree:

| Role | Build | Used by |
|---|---|---|
| `sentry` | The release build | The four census parts, the five runtime suites, the agent's drills |
| `gvisor-sentry` | The release build with the feature `report-refused-calls`: a call the filter refuses prints its number and ends the sentry with status 77, so the case fails and its output names the call. Without the feature the filter kills the sentry and leaves no trace | `gvisor`, its native baseline's guest |
| `lock-order-sentry` | The release build with the features `lock-order` and `report-refused-calls` | `lock-order` |
| `fuzzer` | The dispatch fuzzer | `census`, `census-fuzz` and `census-one-user`: each guest holds it and records its digest; the last runs no fuzz |
| `oci` | The OCI runtime, which two census workloads drive (`obs-oci-probe`, `oci-spec-probe`) | The census parts |
| `agent-drills` | The test binary of the agent's core crate | `agent-drills` |
| `reference-sentry`, `reference-gvisor-sentry` | The same two builds of the base branch's commit | The reference runs |

Each feature build has a build directory of its own: a build with a feature and one without would rebuild each other. The sentry,
the fuzzer and the `gvisor-sentry` run without their line tables; the full file stays beside each as `<name>.debug` with the same
build ID, for a dump of a run that hangs. The OCI runtime runs without its line tables and keeps no full file; the
`lock-order-sentry` and the agent's test binary run as built. A tree with no OCI runtime builds none, and the two census
workloads that drive it fail, each with status 2, which the gate counts as a regression. A census run without the runtime leaves
both out by name, and then no gate's census part can pass: its requested list is not every workload of the checkout. Such a run is
judged by its comparison alone (exit 0, zero regressions, and the fuzz's finished line). A build with the feature `trace-calls` costs every call and never builds a sentry of a
gate's run.

## gVisor's syscall tests

| Part | Rule |
|---|---|
| Source | gVisor at commit f146ea385 (2026-11-22), only its Linux syscall tests and test utilities: 14,753 cases in 262 test binaries ([Pins](#pins)) |
| Build | No Bazel: a generator parses the BUILD files of `test/util` and `test/syscalls/linux` into a Makefile (each `cc_binary`'s source closure over its dependencies, sources whose names hold `arm64` or `aarch64` dropped, the runfiles source of the test utilities replaced by a shim; absl, gtest, gmock, libcap, the kernel headers and libfuse3 from the build image's distribution packages), compiled `-std=c++17 -O1 -g0 -w -fpermissive -D_GNU_SOURCE -U_FORTIFY_SOURCE -D_FORTIFY_SOURCE=0 -DGTEST_HAS_PTHREAD=1 -pthread` and linked static with every absl archive in one group, gmock, gtest, libcap, pthread and rt, with two shims (runfiles map to `/gv/bin/<name>`; Google Benchmark becomes no-ops), in an `ubuntu:26.04` container (older absl is too old for the tests), into a 4 GiB ext4 image. **A test with a `main` of its own** (a source of the binary's own list holds a line that starts `int main(`) links without the test utilities' `main`: Bazel links that one only where nothing else defines one, and a static link of both is a duplicate symbol. Before this rule five binaries never built and never ran: `signalfd_test`, `processes_test`, `xattr_test`, `pidfd_test` and `sigreturn_test`. One list of flags in the mount test mixes an `int` and an `unsigned int`, which g++ refuses to deduce: the build casts the second element to `int` in the copy it compiles. `make -k` leaves out a binary that fails to build, so **the build's count of test binaries must be 262**; the one source that does not compile is an arm64 test of pointer authentication |
| Run | One QEMU microvm guest per mode, never both in one guest: `min(nproc, 32)` vCPUs and as many workers (32 by default), 32 GiB, a user network with `restrict=on` (eth0 10.0.2.15/24), `ping_group_range "0 2147483647"`, `protected_hardlinks=1`, `protected_symlinks=1`, `ulimit -n 65536`, `/tmp` a tmpfs of 8 GiB; the whole guest under 14,400 s, 6 boot attempts of 60 s each. Each binary's cases come from `--gtest_list_tests` (60 s); each case is its own process `<binary> --gtest_filter=<case>`, as uid 0, with the environment replaced by `PATH=/usr/sbin:/usr/bin:/sbin:/bin HOME=/root LANG=C` and its own `TEST_TMPDIR` and `TMPDIR`; `setgid_test` gets `--groups=1001,1002`. In sentry mode each case gets a fresh sentry (`--uid 0 --gid 0 --cwd /tmp`, binds `/`, `/tmp`, `/run`, `/dev/shm`, `/gv`). First pass: 30 s a case. Every failed case runs again with `max(2, workers / 4)` workers and 30 s, and **the second answer is recorded**. **One case has a limit of its own, 60 s in both passes**: `AlarmTest.Restart` of `alarm_test` reads a pipe that a thread closes after 30 s, so a limit of 30 s ends it on either side natively and always in the sentry, whose start adds to its time. Some binaries run each case in a network namespace of its own ([below](#cases-in-a-network-namespace-of-their-own)); binaries matching `_external_networking_test$` run last, after `ip route replace default via 10.0.2.2 dev eth0`, which is removed after them. A timed-out case is killed by process group (status 124); a skip is status 0, written apart |
| Results | `res/<mode>.tsv`: `binary`, `case`, `status`, `seconds`, sorted. `res/<mode>-skipped.tsv`: `binary`, `case`, the place and the condition of the skip (from gtest's `<file>:<line>: Skipped` lines, up to 300 bytes). `res/out-<mode>/<binary>.<case>`: the status and the output (the first 6,000 bytes and the last 2,000) of each case that still fails. The console gets `cases N binaries M`, `progress N failed M` every 500 cases, `first pass done, failed N`, and `recorded N still failing M skipped K`. A negative status is the signal that ended the test's process |
| Pass | A regression is native status 0 and sentry status not 0, for a case whose binary and name the known-failures list does not hold; a skip counts as a pass, logged apart; a case with no native result is no regression. A run whose `recorded` count is below its `cases` count is no whole run. **The gate counts every regression line**; rerunning a timed-out case alone is an operator's step after a failing gate, not a gate rule |
| Known failures | [known-failures/gvisor-syscalls.tsv](known-failures/gvisor-syscalls.tsv): one line per case, `binary<TAB>case` or `binary<TAB>*`; **24 whole binaries** (32-bit entry, cgroup, FUSE, io_uring, iptables, kcov, a tenant's overlay mount, raw and packet sockets, bind-to-device, netfilter, TUN/TAP) and **181 single cases** (POSIX ACL 74, mount 52, a write of `ip_local_port_range` 37, stat and `pivot_root` 3 each, `dev` and two UDP detach-filter cases 2 each, one each of AIO, capabilities, exec, ioctl, mount by descriptor, ptrace, netdevice and unlink), whose reasons the list's header gives by feature and by family. **An entry is added only with its reason, in the commit that shows the failure is a decision or a limit of the test guest; a defect is fixed, never listed** |
| The rebuild's unconfined form | Step S7 of the rebuild ([README.md](README.md#rebuild-order)) runs the same suite with the same binds and no `--confine`, against the known-failure list and an unconfined list: each of its lines names a case and its reason, a tenant `tmpfs` or `ramfs` mount (or `fsconfig` create) that answers `ENODEV`, or an inotify watch of `/proc` or `/sys` that answers `ENOENT`, since an unconfined sentry has no scratch tmpfs and no mount namespace of its own. The gate itself always confines; no gate part reads the unconfined list (the design's: the source's harness has no unconfined form) |

Of the 262 test binaries, the recorded run of the pin holds cases of 261: 24 that the list names whole (1,022 cases) and 237
others (13,731 cases). Evidence (sandbox-lab): historical record at the pin, 13,989 cases pass natively and in the sentry and none
regresses (M-213).

### What the pin found

The first run of the pin's tests held 84 cases that passed natively, failed in the sentry and were on no list. Ten were
differences from Linux, each now a rule of the sentry with a unit test. 74 were cases of features that the sentry refused then: a
tenant's overlay mount (67 cases of `overlay_test`, now listed whole), shared propagation (two cases of `mount_test`, listed) and
pidfds of a thread (five cases, which the sentry has served since). Evidence (sandbox-lab): historical record (M-214). A move of
the pin repeats this sort: each case that regresses is a difference to fix, or a feature that the sentry refuses, listed with its
reason.

| Case | The rule the sentry keeps since |
|---|---|
| `ExecTest.Setpgid` | The stop of a traced exec comes after the exec is counted, so the parent's `setpgid` of the tracee at that stop answers `EACCES` |
| `Signalfd.RtQueueDeliversPayload` | A read of a `signalfd` fills the fields of the signal's kind: a queued signal's value, a timer's fields, a child's status |
| `PidfdTest.Poll`, `PidfdTest.Epoll` | A pidfd's readiness hangs up (`POLLHUP`, beside `POLLIN`) at the reap of its process |
| `PidfdTest.SendSignalToZombieSucceeds` | `pidfd_send_signal` finds a zombie until its reap and answers 0 |
| `Processes.ExitThatOrphansGroupSignalsStoppedMembers` | The end of a process that orphans a process group with a stopped member sends the group `SIGHUP` and `SIGCONT` |
| `EpollTest.WatchOpenRandomDevice` | `/dev/random` and `/dev/urandom` are two devices; an epoll takes `/dev/random`, which is ready to read alone |
| `XattrTest.XattrInvalidPrefix` | A change of an attribute whose name no handler takes answers `EOPNOTSUPP` |
| `XattrTest.UnknownPrefixRequiresReadPermission` | A read of such a name checks the object's permission first (`EACCES`) |
| `MoveMountTest.MoveMountOwnMountNamespaceFile` | `open_tree` copies the caller's own mount namespace file; the copy attaches nowhere in its namespace (`ELOOP`) |

### Cases in a network namespace of their own

The runner starts each case of these binaries under `unshare --net` with `lo` up, **in both modes**, as gVisor's own runner
gives each such case a sandbox or a network stack of its own. In one shared namespace each of them spoils the cases beside or
after it, natively as well, and a spoiled native result takes its case out of the gate.

| Binaries | What a shared namespace does |
|---|---|
| Names ending `_isolated_test` | Cases bind fixed ports and leave them in `TIME_WAIT`, which a case beside them or after them meets |
| `socket_ipv4_udp_unbound_loopback_test`, `socket_ipv6_udp_unbound_loopback_test`, and their `_nogotsan` and `_netlink` forms | A socket bound to a group's address receives the group's datagrams whenever any socket of its namespace joined the group (`IP_MULTICAST_ALL` is on by default), so a case that expects none fails at random beside one that joined |
| `proc_net_test`, `socket_stress_test`, `socket_inet_loopback_nogotsan_test` | Cases set the namespace's local port range and never set it back (one leaves 78 ports, the port limit of the stress cases 51, another widens it again). With a narrow range each TCP case of the second pass fails with `EADDRNOTAVAIL` or hangs |
| `socket_ip_unbound_netlink_test` | Its cases take `::1` and `127.0.0.1` off `lo` and put them back as they end. Natively its TCP case hangs once `::1` is gone, the limit kills it before it puts `::1` back, and every later case sees `lo` with no IPv6 address. Four IPv6 multicast cases of external networking then skip where the guest kernel fails them, and read as native passes. In namespaces of their own those four fail natively (the guest kernel adds no multicast route to a loopback), so they say nothing of the sentry and no list names them |
| `socket_netlink_route_test` | Its cases take `lo` down, rename it and change its addresses, and put back at their end what they read at their start. A case that starts while another holds `lo` down reads "down" and leaves it so, and each later TCP and UDP case of the run fails |

Evidence (sandbox-lab): historical records of spoiled native runs, each fixed by its row above (M-218).

## The census

A differential workload run of **97 workloads**, **one round** in the gate: one guest of 4 vCPUs and 8 GiB with outbound network (user mode; nothing reaches in); each workload runs natively, then in the
confined sentry, as the same user (uid 1000 by default), under `timeout -k 10 900`. A workload is a script whose header sets its user, its modes (default both), its
comparison (default the exit status; `output` for 77 workloads), the steady-usage check, the binds it takes and whether it reaches the internet. The image is Ubuntu 24.04 with the programs and servers below, Kafka 3.9.1,
Gitea 1.22.6, Envoy v1.32.3 and LTP's `fsstress` pinned by digest.

**The image's contents**, all of which a workload may name:

| Part | What it holds |
|---|---|
| Distribution packages | `bash busybox coreutils grep sed findutils tar gzip ripgrep curl ca-certificates git openssh-client openssh-server python3 python3-pip python3-venv nodejs npm gcc make libc6-dev cargo rustc golang-go strace procps iproute2 util-linux less xz-utils`; for the servers `postgresql postgresql-contrib mariadb-server mariadb-client redis-server redis-tools nginx mosquitto mosquitto-clients openjdk-17-jre-headless openssl` |
| npm, global | `pnpm`, `@anthropic-ai/claude-code`, `@openai/codex`; Codex's package carries the bubblewrap binary that the probes of bubblewrap run (`.../@openai/codex-linux-x64/vendor/x86_64-unknown-linux-musl/codex-resources/bwrap` below the global modules) |
| Pinned files | Kafka in `/opt/kafka`; Gitea at `/usr/local/bin/gitea`; Envoy's binary at `/usr/local/bin/envoy` from its image; `fsstress` at `/usr/local/bin/fsstress`, built static in a stage of its own |
| Users | The base image's user of UID 1000 removed; `user` (UID and GID 1000, home `/home/user`, shell `/bin/bash`) with an ed25519 key that its own `authorized_keys` accepts and an SSH configuration that takes `localhost`'s key on first sight; the SSH host keys made; `/run/sshd` and `/srv` |

The workloads, their C sources, the sentry, the fuzzer and the OCI runtime are not in the image: each run puts them beside it. A
tool that a workload needs and the image lacks makes both runs fail (`native-fail`), which hides the workload's question: a change
of a workload that needs another tool changes the image in the same commit. The `rclone` and `fusermount3` of `binds=nas` come from
the run's inputs ([Pins](#pins)).

**The workloads** are listed in [census/workloads.tsv](census/workloads.tsv): each one's user (26 run as root), modes (91 both, 4 native
only, 2 sentry only), comparison (77 by output, 20 by status), the steady-usage mark (one), whether it reaches the internet (8), the binds it asks for (4), and
what it exercises. **The census is differential**: each workload's sentry run is compared with its own native run in the same guest, so a
rebuilt workload need not print what the original printed; only the 13 workloads that [census/known-differences.tsv](census/known-differences.tsv)
names must print the lines its expressions match ([census-probes.md](census-probes.md)).
By kind:

| Kind | Workloads |
|---|---|
| Programs | shell, root shell, PTY shell, curl, git over HTTPS, over SSH and local, Python, Node, gcc and make, cargo, Go, apt, Claude Code, Codex, process tools |
| Servers with checking clients | PostgreSQL, MariaDB, Redis, nginx, Mosquitto, Kafka, Gitea, Envoy with HTTP/3, fsstress |
| Probes | bubblewrap, mount, PID namespaces, user namespaces, network namespaces, chroot, lazy unmount, `..`, edge cases, non-UTF-8 bytes, attach, exit, view mounts, cgroup2, descriptors, threads, signals, I/O, memory, sockets, exec, limits, timers, credentials, what runtimes read about the machine, and the probes of each call family's arguments and of the kernel's rules ([census-probes.md](census-probes.md)) |
| Views | The matrix of mount flags (six binds of one tmpfs: read-only, no-exec, no-setuid, no-device and two plain), NFS and FUSE that the guest serves itself where the run is given the two server tools, an overlay of two file systems |
| From outside | Four workloads run natively alone: each starts sentries of its own and probes them from outside (the observability probes, the OCI runtime's probes, cgroup2). One runs in the sentry alone: what root in the sentry must not reach |
| Steady usage | A soak probe of 12 cycles whose resources must stay level |
| Fuzz | The dispatch fuzzer below, in the sentry alone |

**Probes print verdict lines**, compared with the native run as output (two ABI probes print `<call>: OK|<errno>` lines); any difference is a regression unless a line
matches an entry of [census/known-differences.tsv](census/known-differences.tsv) (50 entries over 13 workloads, each with its reason).

**A round more for the network**: a workload that reaches the internet (header `net=yes`: curl, git over HTTPS, apt, Python,
Node, Go, Claude Code, Codex) of which a run fails in the last round runs once more in each of its modes, as one round more of
that workload alone; the guest prints `=== AGAIN <name>`. A registry or a proxy that is slow for some minutes fails one run of a
pair and not the other, which says nothing of the sentry. The comparison reads both rounds: a sentry that fails in both while
native passes is a regression as before, and one that passes in one of them is `flaky`, which the gate names under its part.

**Steady usage** (the soak workload): each cycle of the workload writes a **mark** (a file the harness watches) and waits for the
harness's acknowledgement. Every 2 s, and 3 s after each mark, the harness samples the sentry's processes (those whose first argument is
the sentry's binary): their count, the sum of their open descriptors (entries of `/proc/<pid>/fd`), of their threads, and of their
`VmRSS`, and the guest's `MemAvailable`. Each mode of a steady workload runs in its own cgroup of a cgroup2 the harness mounts for the
run; each sample adds the cgroup's held memory, `memory.current` less `file`, plus `shmem`, less `slab_reclaimable` (from `memory.stat`).
Two checks, from the third mark on:

1. **The sentry's own growth** (native plays no part): from its third mark to its last, its descriptors may grow by at most 2, its
threads by at most 8, and its resident memory by at most 8 MiB plus a tenth of the resident memory at the third mark.

2. **Memory against native**: a least-squares slope over the marks of the cgroup's held memory and of the guest's `MemAvailable`; the
sentry's slope less `max(native's slope, 0)` may grow held memory by at most 512 KiB a cycle and shrink `MemAvailable` by at most
32 MiB a cycle.

A sentry run with fewer than 8 marks, a native run with fewer than 6 marks from the third on, or a mark with no cgroup sample fails.

| Verdict | When |
|---|---|
| pass | The sentry passed in every round, its output matched native where the workload compares output, and its use stayed steady where checked |
| flaky | The sentry passed in some rounds and not in others |
| REGRESSION | Native passed (or has no run) and the sentry never did; a native-only workload failed in a round; a sentry-only workload failed; an output line differs; steady use grew |
| native-fail | Neither passed in any round: no answer about the sentry. `flaky` and `native-fail` do not fail the gate; the gate names each such workload under its part, and both belong in the record of the regression |

A workload that compares its output and ran more than one round also has its native outputs held to one another. A note "the
native output of round N differs from that of round M" says the workload's own output moves from run to run on Linux itself. The
note changes no verdict.

### The census of a tenant with no root

The part `census-one-user` runs the census once more for a tenant whose start gives it no root
([confinement.md](confinement.md)):

1. Each sentry run starts the sentry with `--tenant-user 1000:1000` (the tenant's one user) in place of `--uid` and `--gid`, so
the sentry's own process is that user and holds no capability.

2. A workload of root does not run, in either mode: the guest prints `=== SKIP <name>`. The fuzz is root's, so it does not run.
71 workloads run.

3. **The guest checks the sentry from outside in each run.** While the workload runs, the sampler looks every 0.2 s for the
serving sentry until it finds one: a process whose first argument is the sentry's path, whose parent is a sentry too, and
neither of which is the maker of network namespaces. It reads that process's `/proc/<pid>/status` and writes the lines it read to
`res/out/<workload>.sentry.<round>.identity`, then a last line `ok` or `bad`.

4. The identity is `ok` only when `Uid:` and `Gid:` each hold `1000` four times (real, effective, saved, file system), each of
`CapInh:`, `CapPrm:`, `CapEff:`, `CapBnd:` and `CapAmb:` holds sixteen zero digits, and `NoNewPrivs:` is `1`.

5. A run whose identity is `bad` fails with **status 97**, whatever the workload said, and the console gets
`=== IDENTITY <name>: <the lines>`. A run too short for the sampler to see its sentry says "the sentry was not seen" and
checks nothing; the gate asks that at least one run of the part checked ([the gate](#the-gates-acceptance-rules)).

6. `res/meta` says `one_user yes`.

### The soak of a changed workload

A probe is made to give the same lines on each run. A probe whose own output moves from run to run, once in tens of runs, fails
the regression of a later change that never touched it. The part `census-soak` moves that failure to the change that brings
the probe.

1. **Which workloads soak**: each workload but the fuzz whose header says `compare=output` and that the tree adds or changes
since a named commit, the last whose regression passed (by default the reference's commit). A workload is changed when the
bytes of its script differ, or the bytes of a C source that the script names by its file name. A commit with no workload
directory makes every workload new. The driver can also be given the workloads by name. A workload that compares its status
alone reaches the network or the clock, and one round more of it says nothing new.

2. **The run**: those workloads alone, 30 rounds, in both modes, in one census guest.

3. **Pass**: each workload ran every round in each of its modes, and its verdict is `pass`. A workload that is `flaky` here
fails the part.

4. With no named commit and no reference the driver warns that no workload soaks, and the part does not exist. That is the case of
the first landing (a base branch with no sentry): it soaks no workload, and the rule of 30 rounds holds from the next landing on.
An operator who wants the first landing's probes soaked names them, or names a commit with no workload directory, which soaks
every workload that compares its output (77 workloads, 30 rounds, both modes).

Evidence (sandbox-lab): historical record, 14 final regressions of 2026-11-23 to 2026-11-27, of which 6 failed in one part for
a cause outside the change, 3 of them in a probe whose own output moved; a failure of one run in 24 shows in 30 rounds with a
chance of 72 % (M-217). The soak is no proof that a probe is steady.

## The fuzzers

**The dispatch fuzzer** runs inside the sentry, as root: it forks one child at a time until its time runs out; each child closes its descriptors 0 to 2, builds targets (a 32-page pool of random words with an inaccessible page after it,
path strings at the start of its first six pages, a set of descriptors of every kind, its pid and a pidfd of itself), starts 3 more threads with raw `clone` or `clone3` (always `CLONE_VM`, `CLONE_FS`, `CLONE_FILES`, `CLONE_SIGHAND`, `CLONE_THREAD` and `CLONE_SYSVSEM`, so the child's kill ends them; each of `CLONE_SETTLS`, `CLONE_PARENT_SETTID`, `CLONE_CHILD_SETTID`, `CLONE_CHILD_CLEARTID` and `CLONE_DETACHED` one time in 2, at a random address; a stack of 64 KiB), and each of the 4 threads makes 4,000 draws of a call number uniform in
[0, 470) (a skipped call, or a pinned one that loses its odds, makes no call) (never `rt_sigqueueinfo`, `rt_tgsigqueueinfo`, `fork`, `vfork`, `clone`, `clone3`, `reboot`; signal calls and `prlimit64` 1 in 16, aimed at itself), with arguments from 12
buckets (zero, all ones, small values, single bits, pool addresses and ends, kernel or non-canonical addresses, target descriptors, page multiples, path pages, random).
`ptrace`, `process_vm_readv` and `process_vm_writev` always aim at the child itself (an attach of the fuzzer would stop it, its children unkilled, and a write of another process's memory would change the fuzzer); the five timer calls get arguments the kernel
accepts one time in 2; three children in four ignore `SIGALRM`, `SIGVTALRM`, `SIGPROF` and `SIGUSR1`, and one in three of those arms `ITIMER_PROF`. **The oracle is
crash and hang only**: a sentry death fails the run; a child is killed at 2 s, and one not reaped 20 s later fails it. The gate takes two runs: the full census with a 600 s fuzz and a new
seed (the epoch second, printed as `fuzz: seed N`), and the fuzz workload alone for 600 s with the default seed `0x9e3779b97f4a7c15`
(printed as `fuzz: the default seed`). The fuzzer's own default length is 60 s, the census's 120 s; the gate gives 600 s to both.
The run with the default seed replaces the census's fuzz workload with one that passes the fuzzer no seed.

**The fuzzer's command line**: `agentrun-sentry-fuzz [--seconds N] [--seed N] [--hold-seconds N]`, each value an unsigned 64-bit
decimal (defaults 60, `0x9e3779b97f4a7c15`, 0). Any other word, or a value that does not parse, prints the usage line and ends with
status 2. It ends with 0 after its time, and with 1 when a child outlived its kill or a fork or its tally's mapping failed.

**The fuzz workload** (`fuzz`, as root, in the sentry alone) prints `fuzz: seed <seed>` first, the seed being `CENSUS_FUZZ_SEED`
where the environment names one, else the epoch second, and then replaces itself with the fuzzer, given `--seconds` of
`CENSUS_FUZZ_SECONDS` (120 where it is unset) and `--seed` of that seed. Its status is the fuzzer's. The workload of the run with the
default seed prints `fuzz: the default seed` and passes only `--seconds`.

**How the gate knows a fuzz's length and seed** (the design's; the source records neither): the census writes a line
`fuzz_seconds <n>` into `res/meta`, the length it gave the fuzz workload; the gate refuses a `census` or `census-fuzz` part whose
`fuzz_seconds` is missing or below 600, a `census` part whose fuzz output's first line is not `fuzz: seed <n>`, and a `census-fuzz`
part whose first line is not `fuzz: the default seed`.

**The fuzzer's draws, exactly** (so a seed means the same run): the generator is xorshift64 (`x ^= x << 13; x ^= x >> 7; x ^= x << 17`),
`below(n)` is `next() % n`. The parent seeds it with `seed | 1` and draws one `next()` as each child's seed. A child seeds its own
with `child_seed | 1` and draws, in this order: its pool (16,384 words); `below(4)`, where not 0 it ignores the four timer signals
and draws `below(3)`, where 0 it arms `ITIMER_PROF` with a timer's draws (below); for each of its 3 threads, the 5 option bits
(`below(2)` each, in the order listed above, 0 sets the option), the thread's seed (`next()`), the 3 addresses of the parent's tid,
the child's tid and the TLS, each by the argument draw below (`below(12)` and its bucket's own draws), and one `below(2)`, 0 for
`clone` and 1 for `clone3`; then its first thread's seed. Each thread runs `Rng(thread_seed | 1)`. A thread draws the call number `below(470)`; a skipped
call draws nothing more; then 6 arguments; a pinned call then draws `below(16)`, and makes no call where that is not 0; a timer
call then draws `below(2)`, and takes a timer's draws where that is 0. An argument is `below(12)`: 0 zero; 1 `u64::MAX`; 2
`below(64)`; 3 `1 << below(64)`; 4 `pool + below(131072)`; 5 `pool + 131072 - below(32)` (against the guard page); 6 one of
`0xffffffff81000000`, `0x0000800000000000`, `0x1000`, `0xffff800000000000`; 7 one of the 10 targets (`/proc/self/status`, `/dev/null`,
the `/tmp` directory, both ends of a pipe, both ends of a socket pair, an eventfd, a UDP socket, an epoll); 8 `below(16) * 4096`; 9 a
path page `pool + below(6) * 4096` (`/`, `/tmp/fuzz`, `/proc/self/maps`, `..`, `/dev/null`, `/usr/bin/true`); 10 and 11 a raw
`next()`. **Pinned** calls (`kill`, `tkill`, `tgkill`, `pidfd_send_signal`, `prlimit64`) run one time in 16, re-aimed at the child
(its pid, its tid, both, its pidfd, pid 0). **Re-aiming** overwrites drawn arguments and draws nothing: `kill` argument 0 the child's
pid; `tkill` argument 0 the calling thread's tid; `tgkill` arguments 0 and 1 the pid and the tid; `pidfd_send_signal` argument 0 the
child's pidfd; `prlimit64` argument 0 the value 0; `ptrace` argument 1 (the target) the calling thread's tid, every time, so every
request but `PTRACE_TRACEME` names its own thread group and fails; `process_vm_readv` and `process_vm_writev` argument 0 the child's
pid, every time. The other arguments of these calls stay as drawn. The **five timer calls** (`setitimer`, `timer_create`, `timer_settime`, `timer_gettime`,
`timer_delete`) get, one time in 2, arguments the kernel takes. A timer's draws: a slot `below(16)` of 64 bytes in page 8 of the
pool for the settings, the time `1 + below(4000)` us, then the call's own: `setitimer` with `which = below(3)` and an interval and a
value of that time; `timer_create` with a signal of `SIGALRM`, `SIGVTALRM`, `SIGPROF` or `SIGUSR1`, then a notification `below(2)`
(0 a signal, 1 none), then a null event where `below(4)` is 0, then the clock `below(4)`; `timer_settime` on id `below(8)`, flags 0,
an interval and a value of that time; `timer_gettime` and `timer_delete` on id `below(8)`. The other threads write the pool's
pages at random too, the settings among them. Its lines: `fuzz-never-ok: <numbers>` (30 a line) and
`fuzz: finished=N timed_out=N asleep=N calls=N ok=N`; a lost child prints `fuzz: seed 0x...: the child outlived its kill` and exits 1,
after the seconds of its option `--hold-seconds` (default 0), which keep the lost child in place for a look from outside. A
child that stops (it asked to be traced) is killed at once and counts as timed out.
`asleep` counts the children that timed out with every thread asleep (state `S` or `I` of each task): a share that grows from one
sentry to the next is a wake that some wait no longer gets. The tally of calls lives in a shared mapping at a fixed address far
from every address an argument can name (`0x1376543000`), because a child's own counts end with it.

**syzkaller on the switcher's interface**: on a KASAN and KCOV kernel with fault injection, focused on the switcher's functions, for at least 2 h and until their covered PCs stay flat for
30 min, with `panic_on_warn=1`; coverage still rising at 2 h extends the run in 30-minute steps up to twice the hours, then it stops and reports that coverage still rose. **In a first build** (no revision before it) a run counts when every switcher function has
covered PCs but these exceptions, each named in the record with the self-test that reaches it: the task's dying and exit hooks
(coverage cannot see them: the exit path ends the task's coverage before it calls them; `lifecycle`); the fork hook, unless the
enabled list holds a clone pseudo-call (`syz_clone` or `syz_clone3`; the list below holds none, and syzkaller describes no plain
`fork`; `lifecycle` and `page`); and the boot parameter's and the device's init functions, which run before any executor. **A run counts only when it reaches what its revision changed**: each function the revision adds or changes (the definitions and hunk headers of the
patch's diff from the revision before; an inlined function counts by its holder) has covered PCs, and each new request has inputs. A run that misses new code is a setup run: fix
the seed and restart, and the time counts from the restart. The run stops only while that coverage holds; two functions coverage cannot see (the task's dying and exit hooks) are named
exceptions, each with the self-test that reaches it. Each new function's coverage is recorded. A seed for an answered call needs a code page with a `syscall` at `rip`.

The run's guests have 4 vCPUs and 4 GiB each (one guest by default, two executor processes, no sandbox, coverage on, no
reproduction during the run) and boot with `root=/dev/vda rw init=/init aspace=on ia32_emulation=off net.ifnames=0 spectre_v2_user=on kasan.fault=panic panic_on_warn=1 tsc=reliable`. The manager weighs the functions whose names start
`aspace_` 10 to 1 against the rest of the kernel. The enabled calls are every call of the description
([switcher-kernel.md](switcher-kernel.md#tests)): the open of the device, every `ioctl` of the switcher, the placeholder's six calls,
the maps of the thread's pages, of the waiter page and of the pages of numbers, the prepare, the page enter, every request through
the page and the store of a number (below), plus `gettid`, `close` and `dup`. The source's runs enabled fewer and used no fault
injection ([decisions/register.md](../decisions/register.md), D-43). Without `ia32_emulation=off` no run gets past `CREATE`, and without the page enter and the requests through the page
in the list no run calls them.
**A run is effective** only when, about 10 minutes after its start, the count of executions rises, the manager's log holds no
panic, each of the requests `CREATE`, `MMAP`, `MUNMAP`, `MPROTECT`, `READ`, `WRITE`, `CLONE`, `STAT` and `KICK` and the page
enter has inputs, and the page enter, the load of the application's state at the enter (the part of an enter that cannot fail:
registers, bases, FPU), the exit to the sentry and the signal divert have covered PCs.
A function that the compiler renamed shows with a suffix after a `.`; look for it before calling a function absent.

**The verdict of a syzkaller run.** A run passes when all of these hold:

1. It was effective at about 10 minutes (the paragraph above), and its time counts from that start.

2. It ran at least the hours (2 h by default) and stopped by the rule above: coverage of the switcher's functions flat for 30
minutes, or twice the hours reached. A run stopped at twice the hours while coverage still rose passes on the other rules, and its
record says that coverage still rose.

3. At the stop every function that the revision adds or changes has covered PCs (or, in a first build, every function but the
named exceptions), and each request the revision adds has inputs. A run that misses one is a setup run, not a fail and not a pass.

4. It found no crash of the switcher: no crash report (a `KASAN:`, `BUG:`, `WARNING:`, a panic or a lock report that the manager
records) whose stack holds a function of the patch or whose title names one. A crash of another part of the kernel that holds no
such frame (the scheduler clock's warning on a loaded host is one) is recorded with its report and fails nothing.

A crash of the switcher fails the run and the revision: it is a defect of the patch, fixed with a self-test that reproduces it, and the
run is made again.

**The executor names a number slot of the pages of numbers.** Since the revision that replaced the table of files by pages of numbers
([switcher.md](switcher.md)), a file reaches the switcher's answers through a store in a mapped page, which no description of a
system call makes. The executor helper therefore has a fourth pseudo-call, `syz_aspace_number(fd, number, real, kind)`, with
`number` drawn from -1 to 1,040, `real` a descriptor, and `kind` from 0 to 2:

1. It refuses a number at or past 512 pages of 512 slots (answer -1).

2. It maps one page, shared and writable, of the address space descriptor at the offset of the pages of numbers (`0x20000`) plus
`number / 512` pages.

3. It stores slot `number % 512` as the sentry writes a slot: kind 0 names the descriptor `real` (`(real + 1) & 0xfffff`), kind 1
names a sink (`0xfffff`), kind 2 names nothing (the slot is 0). A slot that names something carries a serial number of the
helper's own in the bits from 20 up, one more at each store.

4. It unmaps the page and answers 0. The store stays: the page is the address space's.

The manager's list of enabled calls and its list of supported pseudo-calls must both name it, with the map of the pages of
numbers, and the corpus tool must be built with it before it packs a corpus. A run without the pseudo-call, or without a seed
that calls it before an enter that asks for a file answer, reaches no answer of a file. Evidence (sandbox-lab): historical
measurement: the first run of that revision covered 8 of the 50 addresses of the function that answers for a file, and the
second run, with the pseudo-call and seeds that use it, 45 (M-216).

The patch also carries 13 self-test programs (smoke, hardening, memory, fuzz, ABI, atomic, control, I/O, lifecycle, page, pressure, teardown, ELF), run on a
KASAN and lock-proving kernel and on the default recipe. They run in three boots: all 13 with `aspace=on ia32_emulation=off`;
the smoke program alone with 32-bit calls on, where `CREATE` must refuse (skipped on a kernel built without 32-bit emulation);
and the smoke program alone without `aspace=on`, where the device must be absent
([switcher-kernel.md](switcher-kernel.md#tests)). Each boot is a Firecracker guest of 4 vCPUs and 2 GiB with no disk, its programs
in the initramfs, booted with `console=ttyS0 reboot=k panic=1 pci=off rdinit=/init` and the boot's own arguments. The programs
are static, built from the patch's test files and its interface header alone with `-O2 -static -no-pie -Wall -Wextra -Werror`
(the threaded ones with `-pthread`; the ELF runner at a text segment of `0x10000000`, with the bare program it loads), and run in
the order smoke, hardening, ELF, memory, ABI, teardown, fuzz, I/O, atomic, page, control, lifecycle, pressure. A boot passes when
it reaches the end of its list within its time (900 s by default), no line of its console starts `FAIL`, the console holds no
kernel report (`BUG:`, `WARNING:`, `KASAN:`, `possible circular`, `Kernel panic`), and its programs answer status 0: all 13 in
the first boot, the smoke program in each of the others. A kernel whose configuration has no switcher is refused. The self-test named fuzz is a bounded, reproducible stress and no coverage-guided
fuzz: 4 threads with the seeds `0x50800001` to `0x50800004` of a 32-bit xorshift (`<< 13`, `>> 17`, `<< 5`), each 100 batches of
100 operations on a fresh address space; its draws and operations are below.

`scripts/aspace-selftests.sh --firecracker BINARY --kernel VMLINUX` builds the programs from the patch and runs the three boots.

**The test guest of the self-tests**:

| Item | Rule |
|---|---|
| Kernel | Its resolved configuration lies beside it and holds `CONFIG_ASPACE_SWITCHER=y` (else the run is refused); `CONFIG_DEVTMPFS` and `CONFIG_FUSE_FS` built in (the `page` program mounts a FUSE file system of one file through `/dev/fuse`, and the initramfs holds no module); the memory controller of cgroup version 2 (`pressure` makes a bounded cgroup and expects an OOM kill). `CONFIG_IA32_EMULATION=y` decides whether the second boot runs |
| Initramfs | A static busybox as `/bin/busybox` (a dynamic one is refused), the 13 programs at `/<name>`, the bare program `hello` beside the ELF runner, and `/init` |
| `/init` | Mounts `proc`, `sysfs` and `devtmpfs`, and raises the limit on open files to 65,536 (`lifecycle` holds 3,200 spaces). Then by the words of `/proc/cmdline`: without `aspace=on`, runs `smoke disabled`; with `ia32_emulation=on`, runs `smoke ia32`; else runs the 13 programs in the order above (the ELF runner as `elf /hello`). Before each it prints `=== RUN <program>`, after it `=== RESULT <program> <status>` (`/smoke-disabled` and `/smoke-ia32` for the two modes); then `TESTS_DONE` and `reboot -f`, which ends Firecracker |
| What the programs set up themselves | `lifecycle` writes `/proc/sys/kernel/core_pattern` (`/tmp/aspace-core.%p`), makes `/tmp` and raises `RLIMIT_CORE` to 8 MiB for its 12 dumps; `page` makes `/tmp` (mode 1777) and its FUSE mount point; `io` needs a writable root for its temporary file, which the initramfs gives |
| A boot passes | Its log holds `TESTS_DONE`; no line starts `FAIL` or holds `FAIL line`; no line holds `BUG:`, `WARNING:`, `KASAN:`, `possible circular` or `Kernel panic`. The first boot also holds exactly 13 `=== RESULT` lines, each with status 0; the second holds `=== RESULT /smoke-ia32 0`, the third `=== RESULT /smoke-disabled 0` |
| Modes the runner does not run | `hardening --snapshot` (a capture and restore of the guest around it) and `hardening --injected` (a kernel with a test-only injection): each is a drill of its own, outside the gate |

**The fuzz self-test, exactly.** Each thread maps 12,288 bytes with no access and makes the middle page readable and writable, opens
the device, and for each of its 100 batches makes a space with `CREATE`. Each operation draws, in this order, an address from the
table `0, 1, 0x100000, 0x101000, 0x101fff, 0x102000, 0x100000000000000, 0xffffffffffffffff, 0xfffffffffffff000` (`next % 9`), a
length from `0, 1, 4095, 4096, 8192, 0xffffffffffffffff` (`next % 6`), then the operation `next % 9`, then the operation's own
draws in the order of its fields:

| Operation | Request and draws | Must succeed |
|---|---|---|
| 0 | `MMAP` at the address and length: offset `next & 4095`, protection `next & 15`, flags `next & 15`, descriptor -1, padding `next & 1` | No |
| 1 | `MPROTECT`: protection `next & 15`, padding `next & 1` | No |
| 2 | `MUNMAP` | No |
| 3, 4 | `READ` (3) or `WRITE` (4) of the space's address and length, the local address the buffer plus `next % 12288` | No |
| 5 | `CLONE`, then a close of the copy | Yes |
| 6 | `STAT` | Yes |
| 7 | `MMAP` anonymous and fixed of 4,096 bytes, readable and writable, at `0x100000 + (next % 4) * 4096` | Yes |
| 8 | `ATOMIC` at the address plus `next & 4095`: operation `next % 7`, argument `next`, expected `next & 3` | No |

The batch closes its space. The program prints `PASS: 40000 randomized ioctls, 4 workers, seeds 0x50800001..0x50800004`.

## The runtime suites

| Runtime | Unit | What runs |
|---|---|---|
| Python 3.12.3 | module | Rebuilt `--with-pydebug` (and `sqlite3`, `dbm.gnu`, `dbm.ndbm`, `_uuid`, `zoneinfo` must import); each module of `./python -m test --list-tests` as `./python -m test -W -u all,-audio,-curses,-gui,-largefile --tempdir <tmp>/regrtest --junit-xml <x> <module>`; status 4 is a skip. **The image holds each file its tests would download** ([below](#the-python-test-data)) |
| Go 1.22 | package; batch | Each unit of `go tool dist test -list` as `go tool dist test -json -no-rebuild -run ^<name>$` with `GO_TEST_TIMEOUT_SCALE=2`; the files of `$GOROOT/test` but `bench/`, `stress/` and `*.dir*`, in batches of 100, through `go test -json cmd/internal/testdir -run=Test/(...)$` |
| Node.js 22.2.0 | test file | Each `test/**/test-[^-]*.js` as `python3.10 tools/test.py --timeout=180 -p tap <file>` with `NODE_TEST_DIR=<tmp>`; `sequential/`, `benchmark/` and `internet/` serially after the rest, `internet/` with `--timeout=360` |
| PHP 8.5.11 | batch of 200 `.phpt` | `make test` one batch at a time, `TEST_PHP_ARGS=-j<jobs>`, `NO_INTERACTION=1`; PASS, XFAIL and WARN pass, SKIP alone is a skip. Built with these 34 extensions, each of which must load: `bcmath bz2 calendar curl dba enchant exif ffi ftp gd gettext gmp intl ldap mbstring mysqli openssl pcntl pdo_mysql pdo_pgsql pgsql readline shmop soap sockets sodium sysvmsg sysvsem sysvshm tidy xsl zend_test zip zlib`, and php-fpm; MariaDB (127.0.0.1:3306, root/root, database `test`) and PostgreSQL (127.0.0.1:5432, `postgres/postgres`, `fsync=off`) run natively beside it |
| Java 21 (the distribution's OpenJDK 21; the evidence ran 21.0.13) | batch of 100 jtreg tests | jtreg of the version the test tree's `TEST.ROOT` requires (8.2.1+1 for the 21.0.13 tree), built from source; the test tree of the installed JDK's own tag (from the JDK's source archive, refused where the archive does not carry the commit that the tag names), its native libraries built into `/root/jdk-native` (an image whose native file does not build is refused); each batch works in `/var/tmp/jtreg` on the image's disk, where `O_DIRECT` bypasses the page cache; tests listed by `jtreg -dir:<jdk>/test/jdk -ignore:quiet -a -listtests -tl:200 :jdk_core :jdk_svc :jdk_sound :jdk_imageio` less the expression `(^(sun\/security)\|(java\/util\/stream)\|(java\/time)\| )`; run as `jtreg -agentvm -noreport -timeoutFactor:5 -verbose:summary -tl:200 -nativepath:/root/jdk-native` |

The images are gVisor's runtime images at their pinned commit (`images/runtimes/<runtime>/Dockerfile.x86_64`, which fix each
runtime's version: Go's patch release among them) plus the additions above, and one layer for the runner: `python3`, `iproute2`,
`util-linux` and `procps`. The image's working directory and environment, which Docker would give each test, go to files the guest's runner applies. One guest per suite and mode (16 vCPUs and 16 workers, so PHP's
`-j16`; 32 GiB, IPv4 out; the whole guest under 43,200 s); each unit as root in its own sentry with a time limit per
runtime (Python and Go 1,200 s; Java 5,400 s, jtreg with `-timeoutFactor:5`; Node.js `max(300 s, the file's --timeout + 60)`: 300 s for an ordinary file, 420 s for a
network test; PHP 1,800 s, one unit at a time); a failed unit reruns with `min(the unit's workers, max(2, workers / 4))` workers.
The runner lowers its soft limit of descriptors to 32,768, as gVisor's own runner does. A suite that lists no unit fails the run:
a run that ran nothing passes no gate by passing every test.

**A unit's scratch directory is named by its unit**: `TMPDIR` is `/tmp/rt/u<h>`, with `<h>` the first 12 hexadecimal digits of the
SHA-1 of the unit's name. The runner removes it and makes it anew before each run of the unit, and removes it after. The name is
the same in each run and each mode, so a test that matches its scratch path against a pattern answers natively as in the
sentry. A random name made one of Go's script tests fail at random: its path must not hold the text `v2`. The processes of
different sentries share their process IDs, so a suite that names its scratch by its process ID would share it between units.

**Skips in the sentry alone** count as regressions: a test that skips in the sentry alone hides what the sentry does not serve.
The list holds each test that fails or skips in the sentry alone by a decision or a limit of the test guest, with its reason. Each test is held to
a **saved native baseline**: pass, ran-in-sentry (skipped natively), skip-both, fail-natively, known (listed with its reason in
[known-failures/runtimes.tsv](known-failures/runtimes.tsv), `runtime<TAB>test` or `runtime<TAB>*`), regression, or
sentry-only (the native run has no result for it: no verdict, and no regression). A unit's own line (a Python
module's status, a Go package's) whose failed cases are each known is known. The comparison also prints
`now passes, remove from the list` for a listed test that passes in the sentry, and each category's count with how many of
its tests gVisor's own lists of excluded tests name; those lists only label the tests. **Native results are a saved
baseline; only the sentry is rerun** while the baseline's key holds: the kernel file's SHA-256, each image's path, size and modification time, the job count (gVisor's tests)
or the guest's memory (a runtime), and the runner scripts' bytes. The functional suites have no gVisor arm.

**The runtime list** holds 143 tests: 130 of Python (113 of UDP-Lite, 4 of vsock, 3 each of the terminal's flow control and of
`trusted.*` attributes, 1 each of dnotify and `clock_settime`, and the 5 of `test_smtpnet`), 6 of PHP, 5 of Go, 1 of Java and
1 of Node.js. Two reasons are limits of the test host's network, not decisions of the sentry: Node's `internet/test-dns-any.js`
asks public resolvers it names itself for `ANY` records, which they refuse at random, and Python's **`test_smtpnet`** connects to a
public mail server's ports 465 and 587 from the guest, where each case skips at random natively as in the sentry.

Results: `res/<mode>.tsv` holds `runtime`, `test`, `status`, `seconds` and a fifth field `skip` for a test that skipped itself
(status 0); `res/<mode>.reasons.tsv` holds why each skipped test skipped, as its suite says; `res/out-<mode>/<unit>` keeps the
output of each unit that still fails. Where the suite reports cases (Python, Go) a test is a case, named `module::Class.case` or
`package::Test`, and the unit has a line of its own with its exit status. A test its unit never reported takes the unit's
status: 124 at the time limit.

### The Python test data

CPython's tests fetch some files at run time: the codecs' mapping tables, the Unicode normalization test and the hash vectors.
A test looks in `Lib/test/data` first and fetches only a file that is not there. A fetch that fails, or takes past the tests'
60 s, skips the test, and the gate then counts that skip against the build under test. **The image holds each file, so no site
outside decides a test.**

The image's build takes each file from a cache when its SHA-256 matches, else from the public repository of the tests' data site
(`python/pythontestdotnet` at commit a226968296ab3054903aa4d0b453714310ebf3e7, directory `www/`), else from the site itself
(`www.pythontest.net`, over HTTP). It refuses a file whose digest differs, wherever it came from, and installs each file by its
own name, mode 0644, in `Lib/test/data` of the image's CPython tree. The image's manifest records the first 16 hexadecimal digits of
the SHA-256 of the list. The same step can write the files into an image that already exists, with `debugfs`, and reads each back.

| Path on the site | SHA-256 |
|---|---|
| `unicode/BIG5.TXT` | `f7f83d802c624a73d01b9c68d97b2a178a7608fde52f4f7d4bf2bb668c0a86d2` |
| `unicode/CP950.TXT` | `ed403857b05e07ecd5667c7eff6b25898cb1fefe2d06cfe718d82d631e6058b6` |
| `unicode/BIG5HKSCS-2004.TXT` | `ccb6fe7b243fe72fa76fc58e7e79c860f066cccc7de9ee5f08338407f48a0b77` |
| `unicode/CP949.TXT` | `f57e6fef9d1ed44f445e319a8e1b879ce6b6064520ab571c341e47b892e32abc` |
| `unicode/EUC-KR.TXT` | `5868184f682d9d61fb7a61385d187d248c19e2b48c9054da63a4e98c95aadbf8` |
| `unicode/JOHAB.TXT` | `298fcd7c904af23eb7e7f1c8e4b48080a4b4081e5d4ed2eac969a2d7492620b7` |
| `unicode/EUC-CN.TXT` | `dfbe6f9676f0c6336cbb3e0fdbfa513f1c0dd54de7ffa694731b1e8650a1acd5` |
| `unicode/CP936.TXT` | `b86f601c575e9ab457380b6f7abef03c75499cc6075bdc8b4b27f3f2de74bf6a` |
| `unicode/gb-18030-2000.xml` | `a0eccd5460cff9d5ea32194369971286c11af80fb1b09c4d9d77ff046e22b5cc` |
| `unicode/CP932.TXT` | `c9bc0b0cd42e0fbcb82a09635bb5abed86afbdd4abc9e76fa5716638217cb59f` |
| `unicode/EUC-JP.TXT` | `3570b41a22b542be3f8bd9e3624ce8df9460d1396f17ec8ba4c43615d32f5e15` |
| `unicode/SHIFTJIS.TXT` | `55d52f4e81e827582cc3f05184516b1f57342d5885e8e6c73db890f15372b65b` |
| `unicode/EUC-JISX0213.TXT` | `73a52d41ef6afb044bdebf1970a97ebb4872a8719eba3c550ad4049a18012efb` |
| `unicode/SHIFT_JISX0213.TXT` | `45d5d4ba821925e72740f4ae23130f17e6bbf5be6de1d501709a64a8a75a5c78` |
| `unicode/15.0.0/NormalizationTest.txt` | `fb9ac8cc154a80cad6caac9897af55a4e75176af6f4e2bb6edc2bf8b1d57f326` |
| `hashlib/blake2b.txt` | `c25304b55ea93f17394cbfb45142e8624dba0c4cb496b337cb27b0e127a8962d` |
| `hashlib/blake2s.txt` | `3404674e3c12f5ba31901867011b4201843475a9efbd1875eb76bd0cf3539f06` |
| `hashlib/sha3_224.txt` | `a8dabaf24a51e6ba7fa2fe97a5db16ff67b1bcc47ab7a43a584e339691581a8b` |
| `hashlib/sha3_256.txt` | `3957805a0a0c7c103f3c1be34d9993803a345c84e2582594e6e3396869de90fc` |
| `hashlib/sha3_384.txt` | `d2dcff0ef33719f3c04ebc68fac68e8ed65e7ee9abac53fbd156b50c23f85987` |
| `hashlib/sha3_512.txt` | `1901988801b718a2da551d024538964d8fd6844c490d4e4c69b1db5f55c70c59` |
| `hashlib/shake_128.txt` | `79b573c11d0e7ced041833a41998bbaab569f36ade48354a088e634521813e97` |
| `hashlib/shake_256.txt` | `19682db629598b99db52d3636fa738394559401bb64d8fb25d60c2df36a6fc43` |

The 23 files are those CPython 3.12.3's tests read: 14 mapping tables, the normalization test of the image's Unicode version
(15.0.0) and 8 files of hash vectors. One file is not there: the named sequences of Unicode 15.0.0, which neither the site nor
its repository holds; the test that reads it skips natively too. The same image step installs `g++`, the gdbm, SQLite and uuid
headers, the time zone data, `zip` and `unzip`, and rebuilds the same source tree in place.

## The agent's drills

The part `agent-drills` runs the tests of the agent's own code that start the **real** sentry as the agent starts it
([integration.md](integration.md#tests)). The unit tests of the agent run without a guest kernel that has the switcher, so these
five are marked to run only where one exists, and the regression runs them in a census guest.

| Item | Rule |
|---|---|
| Binary | The test binary of the agent's core crate, built with the tree under test. The census's runner takes it in the place of the OCI runtime for this run alone; its digest is the role `agent-drills` of the inputs |
| Workload | One workload, as root, natively alone: it copies the sentry under test to the path where the agent looks for it, names it to the drills by an environment variable, and runs each drill by its exact test name with a limit of 120 s |
| A drill that is gone | Before each drill the workload asks the binary for its list of such tests. A drill the binary does not hold, renamed or removed, would run no test and end with 0: it fails by name |
| The drills | A dead sentry leaves no bind and no control directory; a sentry that closes its connection is ended and cleared; a launch into the sentry keeps its OOM score adjustment; a mount reaches the sentry below the bind point and leaves it strictly; a tenant with no root runs in a sentry of its one user with no capability |
| Output | `=== <test name>` before each drill; the drill's own lines (those that start `drill:` or hold `DRILL PASSES`, a panic or an assertion); `status <n>`. Then the count of sentries the drills leave, which the workload ends |
| Pass | Each drill ends with status 0 and prints `DRILL PASSES`; the workload ends with 0 only then |

## Pins

| Input | Pin |
|---|---|
| gVisor syscall tests | gVisor source commit f146ea385 (2026-11-22): `test/syscalls/linux` and `test/util`. The shims and the Makefile generator target this commit; a move needs both checked again |
| gVisor runtime images and benchmark programs | The gVisor source commit of [vmm/host-qualification.md](../vmm/host-qualification.md#pinned-upstream-releases) (9ee2906f5, 2026-11-07): `images/runtimes` and the lists of excluded runtime tests. The pin of the syscall tests moved alone |
| gVisor runtime (the performance arm) | Release `20261109` (`release-20261109.0`), `gvisor.tar.bz2` for x86_64, SHA-512 `1a6b8f74c37b4931ef473f67ec1f601690855bedc52ac709f2fac965c69677aa0426ef44598d8eee1aed72cfdb9df87a2a5f352cb3348880fc61a7732bc10f2a` |
| Google Benchmark (gVisor's benchmark programs) | v1.9.1, SHA-256 `32131c08ee31eeff2c8968d7e874f3cb648034377dfc32a4c377fa8796d84981` |
| syzkaller | Commit 5cecaf1f6fc71be2d4f1998a5356a17869ac766e, with an integration patch for it ([switcher-kernel.md](switcher-kernel.md#tests)) |
| Python test data | The 23 files of [The Python test data](#the-python-test-data), each by its SHA-256 |
| Kafka | 3.9.1 (`kafka_2.13-3.9.1.tgz` from the Apache archive), SHA-512 `1ea204ba73411737a275429ca976d440f007ff0957b90b19be41dc5a4bae52617267769be9f0b5791714d0b3c4c760605bd426faea39edd90763585523fa2cfe`, on the distribution's OpenJDK 17 |
| Gitea | 1.22.6 (`gitea-1.22.6-linux-amd64`), SHA-256 `fd77f1a0273c85a0950207c1cfa6753a9fa57604e4ab1382484b191cc919ce15` |
| Envoy | `envoyproxy/envoy:v1.32.3@sha256:127e33c48c60be9a148cf9256d52e734ceda28aa344145023933116c7e524beb` |
| LTP `fsstress` | `ltp-full-20260930.tar.xz`, SHA-256 `b9837481134fa6eabce91c2fba57d96695f81360468f83e11e6982584ad4d29d`, built `gcc -O2 -static -Iinclude -DNO_XFS -D_LARGEFILE64_SOURCE` with `HAVE_STRUCT_FILE_HANDLE` and `HAVE_SYS_PRCTL_H` |
| NFS and FUSE server tools | A static `rclone` and `fusermount3`, given to the run in a directory and not pinned: the run's inputs record the SHA-256 of each. Without them the two workloads that need a server say so in both modes |
| Base images | `ubuntu:24.04` (census and performance) and `ubuntu:26.04` (test builds), by tag; distribution packages, `pnpm`, Claude Code and Codex are not pinned: each build records the versions it installed in its manifest, and a run cites that manifest |

The unpinned parts are why a baseline is never compared across images: an image change re-measures native.

## The harness

Every functional suite runs in QEMU guests on one Linux host with KVM:

| Item | Rule |
|---|---|
| VMM | `qemu-system-x86_64 -M microvm,rtc=off,pcie=on -enable-kvm -cpu host`; every disk `virtio-blk-pci` with MSI-X (a virtio-mmio disk lost its level interrupt) |
| Kernel line | `console=ttyS0 rdinit=/init aspace=on ia32_emulation=off panic=1 oops=panic loglevel=5` on the kernel recipe under test, and never `quiet`: an oops ends the guest, and every report of the guest's kernel reaches the console |
| Boot | A busybox initramfs mounts the image (a qcow2 overlay over raw ext4), copies the sentry and the runner in, and switches root; 6 attempts, each with a time to print `guest-ready` (60 s for gVisor's guest, 90 s for the others); a guest that never boots exits 3. A kernel fault during a boot is no hang of the initramfs: the run ends with 6 and makes no new attempt |
| Results | A separate ext4 results disk (8 GiB; the census's 4 GiB) read back with `debugfs`; a run is complete only when its log holds `GUEST_DONE` |
| What a run leaves | In its report directory: `run.log` (the guest's console), `res/` (the results disk's files), `exit-status` (the run's exit status) and `digests` (`<name> <SHA-256>` of the kernel and the sentry the guest ran, and of the fuzzer and the OCI runtime the census was given). The run removes an old `exit-status` at its start and writes the new one as it ends, also when a signal ends it (129, 130 or 143 for a hang-up, an interrupt or a termination). A run killed outright leaves none |
| A run's exit status | 0: the suite ran and its results are in `res/`. 2: a usage error. 3: the guest never booted. 4: the guest did not finish (no `GUEST_DONE`). 5: the suite's runner failed (the runtime suites: the guest prints `RUNNER_EXIT <n>`, and a suite that lists no unit fails it). 6: the guest's kernel reported a fault |
| Kernel faults in a guest's log | A report of the guest's kernel at the start of a line, or after the time stamp the kernel prints before it (with or without the CPU or task field), since a program's line on the same console may precede it. The words: `Kernel panic`, `Oops:`, `BUG:`, `WARNING: CPU:`, `general protection fault`, `KASAN:`, `Call Trace:`. As one extended expression: `(^\|\[ *[0-9]+\.[0-9]+\](\[ *[CT][0-9]+\])? )(Kernel panic\|Oops:\|BUG:\|WARNING: CPU:\|general protection fault\|KASAN:\|Call Trace:)`. **Each script that boots a guest, the host check's smoke boot and the gate hold the same expression**, and a test of the gate fails where one differs |
| Sentry | `agentrun-sentry --confine /run/sentry-root --bind / / --bind /tmp /tmp --bind /run /run --bind /dev/shm /dev/shm --uid U --gid G --cwd D --exec ARGV`; the native arm runs the same command on the guest kernel. A reference build may predate the option's name: each runner asks the binary's usage once and passes its older form, `--mount DIR:PATH`, to a binary whose usage does not name `--bind` |
| Guest network | gVisor's guest: a user network that reaches nothing outside the guest. A runtime guest: IPv4 out with a resolver and no IPv6, as a container on Docker's default network: `/etc/hosts` names for the loopback addresses, the host's `/etc/services` where the image has none, a default route (a multicast join answers `ENODEV` without one), and no duplicate address detection on eth0. The census guest: outbound, with the host's proxy where the run is given one |
| Host preflight | Linux x86_64 with `/dev/kvm`; at least 32 GiB available, a warning under 168 GiB (the census and the five runtime guests at once take 8 + 5 x 32 GiB; the driver bounds how many guests run at once) and under 32 CPUs; 60 GiB free in the work directory or a warning; QEMU 6.0 or later with `microvm` `pcie=`; `debugfs`, `mkfs.ext4`, `qemu-img`, `cpio`, `flock` and Python 3 that reads the gates; **the gate passes its own tests on this host**; static sentry, fuzzer and busybox (an ELF file with no interpreter segment); a kernel whose configuration has the switcher; images that hold what their runner needs; with a build, cargo, a C compiler for musl, Docker and the kernel's build tools; a smoke boot (2 vCPUs, 1 GiB, 120 s) that must print that it ran in the sentry as uid 0 and that the sentry's status is 0, with no kernel fault on its console |

## The gate's acceptance rules

The gate takes the inputs file of the regression, the gVisor run and its baseline (and optionally a reference: a **sentry** run of the base branch), the census run, the census fuzz run, the census of a tenant with no root, optionally the soak, each of the five runtimes' runs with
their native baseline, the lock-order runs, and the agent's drills. **Without a reference every regression line counts**, so the part fails on any; a base branch with no
sentry (the first landing) has no reference, and nothing is excused but the known lists. One `pass|FAIL <part>` line per part, then `SENTRY REGRESSION PASSES|FAILS`.

**Exit status**: 0 when every part passes, 1 when one fails or is missing, 2 on a usage error (a required input not named).

| Part | Passes when |
|---|---|
| Inputs | The inputs file names the kernel, the sentry, the `gvisor-sentry`, the `lock-order-sentry` and the fuzzer, each with whole digests |
| gVisor | Every regression line is a case the reference also fails |
| Census, census fuzz | The comparison exits 0 with zero regressions; the run's requested workload list is every workload of the gate's checkout (the fuzz run: only `fuzz`); a fuzz output holds its finished line; `fuzz_seconds` of `res/meta` is 600 or more and the fuzz output's first line names its seed as [The fuzzers](#the-fuzzers) says |
| Census of a tenant with no root | The comparison exits 0 with zero regressions; `res/meta` says `one_user yes`; each workload that is not root's and not native-only has a sentry line in the results; at least one run's identity file ends with `ok` |
| Census soak | Where given: `res/meta` names one or more workloads and two or more rounds; each named workload has that many result lines in each of its modes; the comparison exits 0; each named workload's verdict is `pass` |
| Each runtime | It was given, and every regression line is a test the reference also fails |
| Lock order | One or more runs of a sentry built to record the order it takes its locks (gVisor's full run at least) show no cycle of orders and no re-taken lock: a cycle is a deadlock two threads can meet, whether a run met it or not. A run with no order read, or no run given, fails the part ([architecture.md](architecture.md#the-lock-order-record)) |
| Agent's drills | The results hold the drill workload and each of its lines has status 0; the output holds one or more drills, and as many lines with `DRILL PASSES` as lines that start `=== ` |

### The inputs file

The driver writes one file that names the builds of the regression. Parts run one by one need a file of the same form.

| Line | Meaning |
|---|---|
| `commit <id>` | The commit of the tree under test, with `-dirty` where the checkout held changes. No part reads it |
| `kernel <path> <SHA-256>` | The guest kernel |
| `binary <role> <path> <SHA-256> <MD5>` | One line for each role of [The parts](#the-parts). The MD5 is there because the census records the MD5 of its sentry in `res/meta` |
| `census <path>`; `gvisor <image> root <root image> jobs <n>`; `runtime <name> <image> memory <n> MiB`; `nas-tools <dir> rclone <SHA-256> fusermount3 <SHA-256>`; `reference <id or none>` | The images, the sizes, the server tools and the reference of the run, for the record |

The gate reads the `kernel` line and the `binary` lines alone. A line whose digests are not whole (64 and 32 hexadecimal digits) is
left out, so its role is missing. The roles `kernel`, `sentry`, `gvisor-sentry`, `lock-order-sentry` and `fuzzer` are required;
`oci`, `agent-drills`, `reference-sentry` and `reference-gvisor-sentry` are needed where a part's digests name them.

### What every part must hold

The gate applies these checks to each part's run directory in this order, and the first that fails is the part's reason:

1. **No kernel fault.** `run.log` holds no line that the fault expression of [The harness](#the-harness) matches. The gate prints
the first five such lines under the part.

2. **The run ended with 0.** `exit-status` exists and holds `0`. With no file the reason is that the run did not end. With another
status the reason names it and what it says (2, 3, 4, 5 and 6 as in the harness; a status above 128 as signal `status - 128`).
**A guest that a signal stopped is named** in that reason: where `run.log` holds QEMU's own line
`qemu-system-<arch>: terminating on signal N`, with ` from pid P` where QEMU knows the sender, the reason adds "signal N from
process P ended its QEMU: the guest was stopped from outside". Such a guest was stopped by a person or by another run on the
host, and its failure says nothing of the change. A guest that ran out of its time has no such line and no such reason.

3. **The run ran the builds of the inputs.** `digests` exists and names the kernel and the sentry (the census parts but the
soak: the fuzzer too; the agent's drills: the OCI runtime's place too). Each digest it names must equal the digest of its
role in the inputs: the kernel; the sentry against `gvisor-sentry` for `gvisor`, `lock-order-sentry` for `lock-order`, and
`sentry` for the others; the fuzzer; the OCI runtime against `oci`, or against `agent-drills` for the agent's drills. A role
the inputs do not name fails the part. A digest that a part need not record is held only where its `digests` name it.

4. **The results exist.**

5. **A census records the sentry it ran**: the `sentry_md5` of `res/meta` is the MD5 of the inputs' sentry (the census, its
fuzz, the census of a tenant with no root and the soak; not the agent's drills).

**A native or a reference results file** that lies in `res/` of a run directory (one that holds a `run.log`) counts only when that
run passes checks 1 to 3: a native run for its kernel alone, a reference for its kernel and the base branch's build
(`reference-gvisor-sentry` for gVisor, `reference-sentry` for a runtime). A results file outside a run directory is taken as
given. A results file that is named and does not exist fails the part.

**A broken native baseline fails its part.** Count the cases that the native run fails and the sentry passes (status 0 and no
skip). The part fails when that count is above 20 and above 4 % of the native run's cases: the native guest broke for the cases
after one, each such case would say nothing of the sentry, and a broken baseline would excuse a regression. The baseline is made
again. Evidence (sandbox-lab): historical record, healthy baselines failed 237 and 309 of 14,418 cases this way (1.6 and 2.1 %)
and each runtime's failed 0; a native guest in which one case narrowed the local port range failed 1,927 (13 %) (M-218).

**A suite's comparison must agree with its lines**: status 0 with no regression line, or status 1 with one or more. Any other
end fails the part, as when the comparison broke on its input. **Every line that starts `REGRESSION` counts, whatever the
reason in its last parentheses**: `status N`, or `skips` for a test that runs natively and skips in the sentry. A line that
starts so and does not parse counts as a regression too.

**The reference**: a regression of gVisor's tests or of a runtime's suite that the reference run also fails passes, and the gate
names each one it lets pass. "Fails" there is a status other than 0, or a skip: a test that the reference skips fails there too,
and a skip that the reference runs is a regression. The census, its fuzz, its soak and the drills take no reference.

**Inputs and the lines each part reads**:

| Part | Input | Lines |
|---|---|---|
| gVisor | The sentry run's directory, the native results (`binary`, `case`, `status`, `seconds`), optionally a reference's sentry results | The comparison prints `pass natively and in the sentry: N; known failures: M`, `now passes, remove from the list: <binary>\t<case>` and `REGRESSION: <binary>\t<case> (status S)`. A reference excuses a case whose status there is not `0`; a case missing from the reference is new. The part's line names the count of cases in the sentry's results |
| Census, census fuzz | The run's directory: `res/results.tsv` (workload, mode, round, status, seconds, comparison, steady), `res/meta` (`kernel`, `sentry_md5`, `workloads`, `modes`, `rounds`, `proxy`, `no_proxy`, `cpus`, `one_user`, `fuzz_seconds`, `started`, `finished`), `res/out/<workload>.<mode>.<round>.out` | The comparison prints a header, then a line a workload (`<name> <verdict> <cells>`, a cell `n1:0 12s` or `s1:0 13s`), notes indented by 4 (`sentry peak: N descriptors, N threads, N MiB resident`), and `workloads N, regressions M`; exit 1 on a regression, 2 on an empty run. The fuzz's finished line is read from `res/out/fuzz.sentry.*.out`. The part's line names the count of workloads, each missing workload and the fuzz's finished line; under it, `flaky: <name> (<cells>)` and `no answer: <name> (<cells>)` |
| Census of a tenant with no root | As the census, and `res/out/<workload>.sentry.<round>.identity` | The part's line names the count of workloads, each missing one, and "the sentry was the tenant's user with no capability in N runs", or "no run checked the sentry's identity" |
| Census soak | As the census | The part's line names the workloads and the rounds, and each workload with fewer rounds; under it each workload whose verdict is not `pass`, and up to 20 of the comparison's notes |
| Each runtime | `<name>=<run directory>,<native results>[,<reference results>]` | `<runtime>: N tests (on gVisor's lists of excluded tests: M)`, a line a category, `now passes...`, and `REGRESSION: <runtime>\t<test> (status S)` or `(skips)`. A runtime that was not given prints `FAIL runtime <name> not run` |
| Lock order | One or more run directories of the lock-order build | `orders N between M classes of locks, from L lines`; on failure each `CYCLE` and `RETAKEN` with its sites, then `LOCK ORDER FAILS` |
| Agent's drills | The run's directory: the result lines of the drill workload, `res/out/agent-drill.native.<round>.out` | The part's line says `N of M drills pass`; under it up to five `status <n>` lines that are not `status 0` |

**The gate's own lines**: `pass` or `FAIL`, the part's name, the detail. Under a part, indented by 6: its notes, then
`regression: <group>\t<case> (<reason>)` for each regression the change brought, then `fails in the reference too: <group>\t<case> (<reason>)` for each one it lets pass. The order of the parts is: inputs, gVisor, census, census fuzz, census of a tenant with no
root, census soak, the runtimes, lock order, the agent's drills.

**The lock-order reader** takes each run's `res/lock-order.log`, whose lines are tab-separated: `edge`, the held class, the taken
class, where the first was taken, where the second was; and `retaken`, the class, where it was held, where it was taken again. A
class is the type name of the data that the lock guards, as the compiler names the type; a place is the caller's
`<file>:<line>:<column>`. A line of another form or another count of fields is passed over. Every sentry process of the runs adds
its orders to one graph, an order kept once with its first sites. The reader prints `orders N between M classes of locks, from L lines`, then one shortest cycle through each class that lies on one (`CYCLE of <n> locks:` and, for each order, the held class with
its place and the taken class with its place), then each lock a thread took while it held it (`RETAKEN: ...`), then `LOCK ORDER PASSES` or `LOCK ORDER FAILS`. The record's own unit tests define their classes in a module of their own; a cycle whose every class
name lies in that module (holds its path) is made on purpose and does not count. It exits 1 on a cycle or a re-taken lock, 2 where it
read no line at all, and 0 otherwise. The gate also holds each lock-order run to the checks
of every part, with the `lock-order-sentry` as its build, and fails a log that lies in no run directory: its build is unknown.

A run is **finished** when its results file exists and its `exit-status` holds 0; an unfinished directory of a baseline or a reference is moved aside, never
read. **Builds**: one commit gives three sentry builds (the release build, which the census parts, the agent's drills and the five runtime suites
use; the build that traps refused calls, which the gVisor run, its native baseline and its reference use; the lock-order build, which
reruns gVisor's full run for the orders), plus the fuzzer, the OCI runtime and the agent's test binary. The driver writes the SHA-256 of
the kernel and of each binary to the run's inputs. A baseline or reference is reused while its key holds: the SHA-256 of the kernel's
bytes, each image's path, size and modification time, the job count or the guest's memory, and the runner scripts' bytes.

**A part that ran again is named.** Where the driver ran parts again ([The driver](#the-driver)), the gate prints, before its last
line, `note  ran again with the same builds: <parts>; the gate of the runs before: <file>`. The note is no verdict. A pass after a
run again must never read as a pass of the first run.

**The design's gate also refuses** what the source's gate at its current state does not: a gVisor run limited to some binaries, a
runtime run limited to some tests, a fuzz shorter than 600 s or with the wrong seed, and a census whose results lack a workload
that its requested list names (the source's gate holds the requested list of `res/meta` to the checkout and reads the results of
the tenant with no root alone). The source's gate has taken up the other rules this design added before it: every regression
line counts whatever its reason, a part of another build or with no exit status fails, and a guest log with a kernel fault fails
its part ([decisions/register.md](../decisions/register.md#deviations-from-sandbox-lab), D-17).

### The gate's own tests

The gate ships with tests that lay out each part's run directory as its runner leaves it (a `run.log`, an `exit-status`, a
`digests` file and `res/`), run the suites' own comparisons on those results, and hold the gate's verdict. The host check runs
them on each host before a regression. They hold at least these cases:

| Group | What the tests hold |
|---|---|
| A whole regression | Runs of one build pass, and the last line is `SENTRY REGRESSION PASSES` |
| Builds | A part, a reference or a soak of another build fails; the census holds its MD5 and its fuzzer; the agent's drills hold their own binary; an inputs file without whole digests fails; each required input is required |
| Ends | A run that did not end with 0 fails, and so does a native run; a native results file made outside a run directory counts; a suite's comparison that breaks fails its part; a guest that a signal stopped names the signal and its sender, and one that ran out of its time names none |
| Regressions | A failed case is a regression unless the reference fails it; a test that skips in the sentry alone is a regression; a skip that the reference skips too passes; a skip that the reference runs is a regression; every regression line counts whatever its reason, a line of another form among them |
| Baselines | A native baseline that fails what the sentry passes fails its part |
| Census | The census of a tenant with no root holds its mode, its workloads and the sentry's identity; the census names a flaky workload and one with no answer, and a sentry that fails both rounds is a regression |
| Soak | A soak passes when each round of each workload passes, and fails on a workload that fails one round, on a round that did not run, and on a soak of one round |
| Drills | A failed drill fails its part |
| Run again | The note of a run again stands before the last line; a whole run prints none |
| Kernel faults | A fault fails its part; a program's line before a kernel report hides no fault; a table of lines that are and are not faults, which `grep -E` judges as the gate does; each script that boots a guest holds the gate's expression; each guest boots with `oops=panic` and `loglevel=5` and without `quiet` |

## The driver

One command runs every part and the gate, and its exit status is the gate's.

**Inputs**: a work directory; the guest kernel with the switcher under test; a static busybox; the census image; the image of
gVisor's tests and its root image (by default the census image, which holds `bash`, `python3` and `ip`); the five runtime images.
Optional: a label; the builds as files in place of a build of the checkout; the base branch's commit, or its two builds, as the
reference; results of runs made elsewhere in place of a baseline or a reference; the bound of guests at once; gVisor's job count
(default `min(nproc, 32)`); a runtime guest's memory (default 32,768 MiB); the fuzz's length (default 600 s); the proxy of the
census workloads; the directory of the server tools; the commit or the names of the soak, and its rounds (default 30).
A run that takes its builds as files must be given all of them, the agent's test binary among them: the inputs file names
each, and the drills run that binary. A run that lacks one of them stops before its first guest.

**The work directory** holds everything, and one run at a time holds it (a lock file; two runs would make the same baseline):

| Directory | Holds |
|---|---|
| `runs/<label>/` | This run: its log, `inputs.txt`, the copy of the tree and of the scripts, the builds, each part's report directory and output, `gate.txt`. The default label is the date, the time and the commit |
| `baselines/` | Native runs, each in a directory named by the key of its inputs |
| `references/<id>/` | The base branch's builds and its sentry runs, by the first 12 digits of its commit (or of a digest of the two given builds) and the same keys |
| Build directories | Cargo's, shared by later runs: one for the tree under test and one for each of its two feature builds; one for the reference and one for its build that traps refused calls |

**Rules of the driver**:

1. **A run reads only its own copy.** At its start the run copies the tree under test (every tracked and untracked file that is
not ignored) and the scripts the parts run: the census, gVisor's tests, the runtime suites, the gate and its tests, the
lock-order reader, the host check and the two helpers of the bind arguments. A run given its builds as files copies the
scripts alone. A change of the checkout under a run of hours reaches no part of it.

2. **Each file of a copy takes the time of the copy**, not its time in the checkout or the commit's; the reference's tree, made
from the commit's archive, likewise. The build directories serve the runs of every tree, and cargo takes a crate as built
while no source of it is newer than the build. With the old times, a run of another tree that built there after this
checkout's files last changed would hand this run the other tree's sentry, and the run would test it. Evidence (sandbox-lab):
historical record, 2026-11-23: a lint took another tree's crate from a shared build directory this way and failed, and the
copy's rule was added before any regression tested a wrong build; each run's build log and digest were checked.

3. **The build of the tree under test**: the unit tests of the sentry's crates for the musl target, the lint with warnings as
errors, the agent's test binary, then the builds of [The parts](#the-parts). The reference needs no tests and no lock-order
build.

4. **Each sentry boots once with the kernel** before any part: a sentry of another switcher revision than the kernel's fails there
in seconds.

5. **A key names what a baseline or a reference depends on**: the first 16 hexadecimal digits of the SHA-256 over the kernel's
SHA-256 line, each image's path, size and modification time, the job count (gVisor) or the guest's memory (a runtime), and a
digest of the bytes of the scripts the guest runs. A later run takes a baseline or a reference that a run before it finished,
and makes again only what its inputs changed.

6. **A reference run that did not finish is dropped**, with a warning: each failure then counts.

7. **A stop ends the run's own guests and nothing else**: on an interrupt or a termination the driver ends the processes whose
arguments name its work directory's runs, baselines or references, then its own process group.

**A run again of one part.** A part that failed for a cause outside the change runs again with the same builds, and the gate
holds every part once more, in place of a second whole regression.

1. The driver is given the label of the earlier run and the parts to run again (`gvisor`, `lock-order`, `census`, `census-fuzz`,
`census-one-user`, `census-soak`, `agent-drills`, `rt-<runtime>`), with the kernel, the images and the references of the first
command. It takes no new label and no new soak list.

2. It takes the tree, the scripts, the builds and the list of soaked workloads that the run made. Nothing of the checkout as it
is now reaches the run but the driver itself.

3. **It refuses a kernel or a build whose digests are not those of the run's inputs**, role by role. It also refuses a run whose
own copy of the gate cannot name a run again: that gate's pass would read as the pass of a first run.

4. It keeps each part's first run as `<part>.before-rerun-<n>` and the gate's first output as `gate.before-rerun-<n>.txt`.

5. It runs the named parts (a native baseline or a reference that is missing is made as in a whole run), appends them to the
run's list of parts that ran again, and runs the gate on every part with that list and the gate's output of the runs before
this one.

**Only these causes allow a run again**, each read from the part's own `run.log` and results, never guessed:

| Cause | How it is read |
|---|---|
| The guest was stopped from outside | The gate names the signal |
| A workload that reaches the network failed in both of its rounds | It passes alone in three rounds natively and in the sentry |
| A runtime test at status 124, or a soft lockup or an RCU stall | The host was loaded by another run |
| A test of a suite or a line of a probe that fails once | The same binary passes it in three runs of the part, and the reference or the native run shows the same failure once: a defect of the test, which gets its own fix or its line in the suite's list |

A failure with none of these causes is a defect of the change. A part that fails again after a run again is one too, whatever
the first cause was.

## Procedure

1. Check the host and each input with the host preflight, before the first build and again before the first run.

2. Use the default kernel recipe with the patch under test.

3. Start the driver from a checkout of the tree under test, in the background and in a session of its own, with the base branch's
commit as the reference. It tests and lints the sentry's crates for musl, then builds the agent's test binary, the sentry (release profile) with the fuzzer, the OCI runtime, a build that traps refused calls for the gVisor run, and a build that records the lock order;
the sentry, the fuzzer and the build that traps refused calls run with their line tables stripped, the full file kept beside each. It boots the kernel once with each sentry build, the reference's two among them.

4. The driver runs gVisor first and alone (the test run, then the lock-order run), then the census guests, the drills and the five suites side by side, as many at once as
the host's memory and CPUs hold.

5. It makes, or reuses while its key holds, each native baseline and each reference run of the base branch (or takes another run's result files as the reference).

6. Read the gate's output: one line for the inputs and one for each part, each regression under its part with its reason, and each failure that the reference has too.

7. A failing part: read its cause from its own log and results. A cause of the table above allows a run again of that part with the same builds.
Anything else is a defect: fix it with a failing test, then rerun everything.

8. Record the commit, the inputs file (the kernel's SHA-256, each build's SHA-256 and MD5 with its role, the images, the reference), the recipe digest, the label, the gate output and each failure the reference let pass.
Of a run again: the parts, the cause of the first failure with the lines that show it, and both outputs of the gate. Of a census: each workload the gate names as flaky or with no answer.

A new root image, kernel recipe or test image makes the native baselines and the references stale; the keys make them again. A
native baseline made on a loaded host fails more cases natively, and the gate holds those in neither direction: make it on a quiet
host. The parts need no quiet host otherwise, because the regression records no latency.

## Beside the gate

**The node drill** is a separate acceptance and no part of the gate. It starts a standalone node on a file system of its own,
with one template whose start runs in the sentry, on Firecracker and on Cloud Hypervisor, and proves through the node's API
alone that: a command runs in the sentry and sees the sentry's `/proc`, the tenant's tree and bounded `/run` and `/dev/shm`; a
request for another confinement is refused, not run outside it; a supervised command starts again after it fails; a command past
the workload's memory is ended alone and the usage counts it; a pause and a resume keep what runs inside the sentry; and a
template's startup snapshot restores a guest that still runs in it. Its options repeat the drill with each start option of
[integration.md](integration.md): the guest's CPU mitigations kept, the indirect branch barrier, the user namespace, no Landlock
file rules, no tenant root (each step then runs as the image's user, and a command of root must be refused), a random kernel
stack offset, and zeroed allocations. A switcher revision passes it on both VMMs before its recipes are published.

**The static check of coverage** of the matrix of mount rules runs in the repository's full verification, not in the gate: a call
that the sentry's table gains fails the build until the matrix makes it or the list of exemptions names it with a reason
([census-probes-mount-rules.md](census-probes-mount-rules.md#the-static-check-of-coverage)).

## Evidence

Evidence (sandbox-lab): the rebase regression on the switcher revision-17 kernel (2026-11-14) recorded all 14,418 gVisor cases with no sentry
death and passed 35 census workloads in both modes; its runtime reference, a run of 2026-11-13 on a revision-12 kernel, held 87,142 tests,
82,770 passing both ways, with four regressions left (a Go timing test, a PHP zero-copy send test, a Node thread-pool scheduling test, a Java
direct-I/O test) ([provenance.md](../provenance.md#measurements), M-20). At switcher revision 24 on 2026-11-16 the gate passed every part: gVisor's 14,418 cases; the census's 57 workloads with
both fuzz runs; Java 7,137, Go 12,028, Node.js 3,964, PHP 21,872 and Python 42,141 tests; and the lock order (56 orders among 47 lock classes, no cycle). The switcher's syzkaller run
of revisions 23 and 24 ran 138 minutes, 280,719 executions, covered 952 of 1,146 switcher PCs in 69 functions, and found no crash (M-38). At switcher revision 25 on 2026-11-17 the gate passed again with the census's 62 workloads and
the lock order at 57 orders between 48 classes; its syzkaller run ran 139 minutes, covered 978 of 1,172 switcher PCs, reached every function
the revision changed, and found no switcher crash (M-115).

At the new pin of gVisor's tests, on the kernel of switcher revision 29 (2026-11-23), the gate passed every part: gVisor's 14,753
cases, of which 13,989 pass natively and in the sentry; the census's 92 workloads with both fuzz runs; the census of a tenant with
no root, whose sentry was the tenant's user with no capability in 43 runs; the same counts of the five runtime suites; the lock
order at 66 orders between 51 classes; and 5 of 5 drills. The first run of the new tests found 84 cases outside the list: ten
differences from Linux, each fixed with a unit test, and 74 cases of three features the sentry refused then
([What the pin found](#what-the-pin-found); M-213, M-214). At switcher revision 30 (2026-11-25 to 2026-11-27) the gate passed
with the census at 94 to 97 workloads; from 2026-11-27 each of those regressions soaked for 30 rounds the one probe its change
added (M-215). The revision's second syzkaller run, with the pseudo-call of the pages of numbers, ran 2 h 50 min and was
stopped by hand while its corpus still grew: 347,740 executions, 978 of 1,193 switcher PCs covered, no switcher crash (M-216). In each of those regressions the reference excused the same two lines of Go's
`syscall` package (the package's own status, and a test of ambient capabilities that skips in the sentry); neither is on the
list, so a first landing, which has no reference, counts both. Qualification: the first full regression of this design decides
each: fixed, or listed with its reason. Evidence (sandbox-lab): historical measurement on the source's test host, 8 guests at
once: a regression that reused its baselines and references took 42 minutes, one that made them all 55, and a run again of the
census with a soak of 5 rounds 22, where the whole regression of that day took 52 (M-219).
