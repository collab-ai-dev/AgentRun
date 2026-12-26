# Sentry: decisions and difficulties

| Field | Value |
|---|---|
| Status | Informative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The architecture-defining decisions of the sentry, the address space switcher and the sentry's OCI runtime, with their problems, rejected alternatives, costs, failures, evidence, qualifications and reversal conditions; the switcher's revisions; the ideas that were tried and not kept; the analysis of the problems that cost most to get right; what a re-implementation would most likely get wrong; and effort indicators |
| Owner area | decisions |
| Depends on | [decisions/README.md](README.md#how-to-read-a-record), [sentry/README.md](../sentry/README.md), [provenance.md](../provenance.md#measurements) |

Evidence here is sandbox-lab's issue 508 (the sentry, with its owner decisions D1 to D103, four security reviews and a review of the
arguments of every call), issue 529 (the OCI runtime), DR-464 (the sentry's approved costs, amended on 2026-11-17 and 2026-11-18),
DR-468 to DR-470 (its observability) and DR-478 (the guest kernel's hardening options). The page follows the source at switcher
revision 30, as the source stood on 2026-11-28; its first form followed revision 25 (2026-11-17). **Every performance number comes from one shared lab host
that is itself a KVM VM, running nested QEMU guests**: each is an upper bound, and gVisor always ran on its `systrap` platform (its KVM
platform needs `/dev/kvm`, which a guest lacks). No person has reviewed the switcher patch; the reviews were by models. An owner's
decision is stated in English with its date. A measurement after revision 25 names its evidence directory of issue 508 in words.

## Decisions

### SN-1. A user-space kernel in front of the guest kernel, on a carried guest-kernel patch

| Field | Record |
|---|---|
| Problem | Every guest process calls the guest kernel directly, so the VM is the only boundary in front of the VMM; guest root owns the guest kernel (it loads unsigned modules). A seccomp allow list cannot read an argument behind a pointer (a path, the flags of `clone3`, an `ioctl` structure), and runtimes need a large call set. Guarantee: tenant code reaches the guest kernel only through the sentry; the VM stays the boundary between tenants; the loss "must be as small as the design allows" (owner, D1) |
| Baseline | A Rust user-space kernel; each tenant process runs in an application address space of its own; a guest-kernel patch returns each system call, fault and signal of an application thread to its sentry thread with no scheduler pass ([sentry/architecture.md](../sentry/architecture.md)) |
| Alternatives | gVisor as it is, systrap (refused, D2, for its reported CPU and memory costs; measured later: its fast path spins a second CPU, 1.42 us of latency but 2.87 us of CPU a call; with four busy processes 4.11 us against the sentry's 1.21 us). A Rust sentry on systrap (its floor stays, with stub processes and shared queues). gVisor's KVM platform, Quark, or PVM inside the guest (each needs `/dev/kvm` or a hypervisor module in a guest that has neither). gVisor's SlimVM platform (read on 2026-11-23: its gain is a call of the sentry to the host kernel, which the switcher's sentry makes to the guest kernel already; a call of an application keeps two CR3 writes). A Starnix-style split of one address space into two page-table sets (a larger kernel change for the same result). LiteBox's one address space with call rewriting (no boundary, no `fork`). Seccomp user notification, bwrap, Landlock or seccomp in the guest (all share the guest kernel; notification costs a round trip a socket call and an `open`). The 2021 upstream proposal to run code in another address space (not merged) |
| Cost | Two kernel entries, two address-space switches and two FPU swaps a call; one more kernel call a pointer argument that the switcher's copy does not hold (SN-34); faults and clock reads stay native. One sentry process a guest and one thread a tenant thread. One Linux patch carried as long as the switcher is used. The sentry's rights by default: eight capabilities (five file capabilities and `CAP_NET_BIND_SERVICE` effective, `CAP_SETUID` and `CAP_SETGID` permitted); none for a tenant with no root (SN-23) |
| Failure | If the sentry ends, every process in it ends with 137; the agent kills the sentry's process group, clears its mounts and starts a new sentry for the next request; nothing falls back to running outside. The sentry ends one tenant process itself before the guest kernel's OOM killer would end the sentry (SN-24) |
| Evidence | Owner decisions D1 to D4, D12 and DR-464 (approved 2026-11-09). At revision 24: an idle sandbox 1.87 MiB against gVisor's 11.4 MiB, a start of `/bin/true` 4.6 ms against 27.7 ms (native 2.61 ms) (M-40). At revision 30 on an idle host: a null call 0.581 us against 0.0839 us natively, and an idle sandbox 1.95 MiB of its cgroup's memory against 0.246 MiB natively (run `pf1125a`, evidence `rev30-2026-11-25`) |
| Qualification | The regression gate ([sentry/gates.md](../sentry/gates.md)) in QEMU guests, and the node drill on Firecracker (45 steps, 53 with a tenant with no root) and on Cloud Hypervisor (44 steps) at revisions 29 and 30, which holds a pause, a resume and a restore of a template's startup snapshot. Owed: the census through the node and agent, and a fork of a sentry guest, which sandbox-lab never qualified |
| Reversal | None recorded. A quiet-host measurement, owed, is the open input |

### SN-2. The guest kernel keeps every resource it already manages

| Field | Record |
|---|---|
| Problem | Which resources the sentry rebuilds |
| Baseline | The guest kernel keeps scheduling, memory, time, the page cache, files, pipes and sockets; the sentry keeps identities, descriptor tables, the file-system view, signals, terminals, futex queues and `/proc`, `/sys` and `/dev` ([sentry/README.md](../sentry/README.md#what-the-sentry-serves)). The kernel holds the file boundary through `openat2` with `RESOLVE_BENEATH`, `RESOLVE_NO_XDEV`, `RESOLVE_NO_MAGICLINKS` and, since 2026-11-17, `RESOLVE_NO_SYMLINKS` (SN-22) |
| Alternatives | gVisor's model, which rebuilds the scheduler, a memory file, the page cache, a network stack, the vDSO and a file proxy (gofer) in user space: a gofer adds a round trip to each open, stat and rename, and a user-space network stack lost about half the request rate in a reference product's measurement |
| Cost | The kernel interface stays as wide as gVisor's `directfs` and `hostinet` modes. Structural consequences that later cost the most: one guest descriptor table for every tenant process (SN-5, SN-32 and the difficulty "Descriptor numbers"); the OOM killer sees one process (the sentry picks the victim itself at a soft limit, SN-24); CPU time and `ITIMER_PROF` are the sentry's own, driven by a watcher tick; `smaps` counts every page resident; a kick is no fatal signal, so a thread asleep in the guest kernel for a server needs a rule of its own (SN-27) |
| Failure | — |
| Evidence | Issue 508 design, section 1 |
| Qualification | gVisor's syscall tests and the census |
| Reversal | A measured gain from a sentry-side cache that keeps the kernel's decisions. A path cache is not decided: nothing is built; the recorded recommendation keeps the kernel's lookup. A kept answer of `readlink` under a guest-kernel count of name changes was analysed on 2026-11-27 and is not recommended ([Tried and not kept](#tried-and-not-kept)) |

### SN-3. One carried patch with static branches, paired with the sentry by revision

| Field | Record |
|---|---|
| Problem | The switcher must cost nothing where it is off, survive kernel tag moves, and never run with a sentry that disagrees about its interface |
| Baseline | One root-only device that exists only with `aspace=on`; every hook a static branch; logic in new files with one hook line a function; the sentry requires the exact interface revision; a tools release pairs each kernel with the drive's sentry by revision ([sentry/switcher-kernel.md](../sentry/switcher-kernel.md#carry-rules)). A change that adds to the switcher lands only with a gain that a measurement shows (owner, 2026-11-23; SN-31). A comment names each upstream function whose steps the patch repeats (34 names at revision 28; 33 names in 22 comment lines at revision 30), and the script of a tag move compares them |
| Alternatives | A PVM-style direct switch in assembly (deferred, D34: about 0.5 to 0.7 us a round trip as a design goal, against 6 to 10 hooks in the entry code, every entry mitigation repeated, no KPTI; the generic path measures 0.581 us at revision 30, inside that goal); a KVM-based FPU swap (the imported candidate needed `CONFIG_KVM=y`) |
| Cost | At revision 30: 48 added lines in 15 upstream files, 4,460 lines of new kernel code in 8 files, and 7,005 lines of self-tests and fuzz descriptions in 20 files (4,215 and about 6,090 at revision 25; 2,814 lines at the first revision). A revision costs its self-tests on two kernels, a fuzz run of two hours or more, the recipes of both backends, a final regression, and a sentry and a guest kernel that go out as a pair |
| Failure | A sentry of another revision does not start; a node refuses a sentry start whose pinned kernel names another revision |
| Evidence | D9, D10, D15, D46, D93; CP-DR-158 |
| Qualification | 13 self-test programs on a default kernel and on a KASAN kernel with lockdep (143 lines of PASS each at revision 30), each new case failing on the revision before; syzkaller by its coverage rule; a run of revision 27 under KCSAN (173 reports, none of the switcher's own data) |
| Reversal | The direct switch "only if the calls still miss the goal and a workload's call rate makes the difference count" (recorded condition) |

### SN-4. One sentry thread for each tenant thread; blocking in the guest kernel

| Field | Record |
|---|---|
| Problem | Scheduling tenant threads without a scheduler in the sentry |
| Baseline | Each tenant thread runs on its own sentry thread; a blocking call blocks that thread in the guest kernel; interruption by a kick or an eventfd, never a signal handler ([sentry/architecture.md](../sentry/architecture.md#threads)) |
| Alternatives | A pool or a run queue of the sentry's own (it rebuilds the guest scheduler); a signal to interrupt (a handler could lose a wake between check and block) |
| Cost | One sentry thread a tenant thread; one eventfd a thread that waits on descriptors, made lazily (D64) |
| Failure | A lost wake leaves a thread asleep: the park-word protocol (D64) is argued order by order and walked by a model test. A kick ends no sleep that only a fatal signal ends: SN-27 |
| Evidence | DR-464; D64 (a wake of a running thread costs no host call, from one) |
| Qualification | The no-lost-wake model test; the census's concurrency workloads |
| Reversal | None |

### SN-5. The call path: a shared page, carried calls, answered calls, pages of numbers

| Field | Record |
|---|---|
| Problem | At revision 12 a null call cost 1,198 ns against native 83 ns: the own instructions of the switcher's enter and exit 23.7 % (about nine tenths of them the frame copy), the mm switch and `task_lock` 18.5 %, the FPU 14.9 %, the enter ioctl 7.3 %, an interpreted filter 4.7 % |
| Baseline | Built in stages, **each landing only with a measured gain** (D40): a JIT for every seccomp filter; enter by a call number through an 8 KiB page pair a thread, checked against the sentry's text, and since revision 29 the only way in (SN-31); argument and result copies at the switch (SN-34); one carried call an enter; the switcher answering `getpid`, `gettid`, `sched_yield` and an uncontended private futex wake; the signal frame's FPU part in the kernel; requests through the page; a C-ABI FPU swap (D53, reversing D27); the GS base left to the sentry (D54); answers of `read`, `pread64`, `lseek` and `fstat` of a regular file and of a `write` to the sentry's `/dev/null`, from pages of numbers that the sentry writes with no request (SN-30; from revision 21 to 29 a table of files that requests filled after a file's 8th call, D75); a blocking socket write at the enter (SN-29) ([sentry/switcher.md](../sentry/switcher.md)) |
| Alternatives | A futex served in the kernel (D41: a wake with no waiter cost 722 ns against a null call's 689, and the tenant would reach the kernel's futex queues); answering a futex wait whose word changed (an 8-thread mutex 35 to 49 % slower); a faster futex compare through the page (6 % slower); a switch without `task_lock` (36 ns, not taken without an audit); a file entered into the table at its first call by requests (at revision 21 `rg -j4` put 25,800 files in the table, M-114; measured again on 2026-11-25: `rg` with one thread 8 % faster, with 16 threads 11 % slower, an open with its close 29 % slower, because the two requests, 0.88 us a file, run under the descriptor table's lock); the table's requests through the page (no gain, dropped twice); a directory in the pages and a stat of one name answered by the switcher ([Tried and not kept](#tried-and-not-kept)) |
| Cost | 8 KiB of kernel memory a sentry thread; one page of kernel memory a process that takes the pages of numbers, one page more for each later block of 512 numbers that it uses, and one page of pointers with the first such block; an enter the sentry's filter cannot see (so the switcher's text check stands alone); 3 us of spin a futex wait that then sleeps (D43; 5 us since, D-66); one page an address space that uses futexes |
| Failure | Each stage widened what runs in the kernel with tenant arguments; see the difficulty "Descriptor numbers" (D57) and the revision 21 double put |
| Evidence | Null call 1,198 to 685 ns (stages 1 and 2), 702 to 628 ns (D53), 629 to 583 ns over the revision-18 round (the GS base alone 578 to 546, D54), 0.604 to 0.582 us with the enter by `ioctl` gone (revision 29, evidence `rev29-2026-11-23`); `getpid` 698 to 75 ns (M-19); fio random reads 1.73 to 1.03 times native with the file table (M-41); `rg` with one thread 2.53 to 2.16 times native with the pages of numbers (runs `pf1124a` and `pf1125a`) |
| Qualification | The micro and file groups of the benchmark set against a saved baseline; the gate |
| Reversal | A stage that measures no gain on a quiet host |

### SN-6. Data moves once

| Field | Record |
|---|---|
| Problem | File data was copied three times through the sentry, at about a twelfth of native speed (a 1 MiB `pread` 11.7 times native) |
| Baseline | The switcher's `IO` request runs `read_iter`, `write_iter` or a socket message on the sentry's real descriptor with the application's pinned pages as the buffer ([sentry/platform.md](../sentry/platform.md#io-that-moves-once)). A `sendfile` between real files is the guest kernel's own call (SN-25) |
| Alternatives | A copy through the sentry; a file proxy |
| Cost | No new hook; a pin has no time bound (accepted; the sentry's real sockets never block, so no request holds its pins long) |
| Failure | Zero copy would let pages outlive a request: refused since revision 23 |
| Evidence | D17; a 1 MiB `pread` 11.0 to 1.67 times native at revision 5, and a 1 MiB transfer 1.63 to 1.13 times native after the call path's fourth stage (the call pins no page) |
| Qualification | The file group of the benchmarks |
| Reversal | None |

### SN-7. Each sentry thread wears its tenant thread's file identity

| Field | Record |
|---|---|
| Problem | File permissions must be decided as the kernel decides them, ACLs included, without reimplementing them |
| Baseline | Each sentry thread wears the tenant's filesystem IDs, groups and file capabilities before a call; root owns files through five capabilities; `CAP_SYS_ADMIN` is virtual ([sentry/files-and-paths.md](../sentry/files-and-paths.md#file-identity)). In a user namespace the capabilities count only over a file whose owner the tenant's range maps (SN-20). A tenant with no root has one identity, and no thread changes it (SN-23) |
| Alternatives | The sentry checks rights itself, as gVisor does (it would need the kernel's ACL and capability rules) |
| Cost | `CAP_SETUID` and `CAP_SETGID` permitted, effective only while a thread changes its file identity; the sentry's filter allows only the file-identity calls |
| Failure | A failed change kills the tenant process |
| Evidence | D8, D16, D18. The gVisor test pass rate rose from 88.0 % to 90.0 % with D16 |
| Qualification | gVisor's permission and ACL tests; the census probes |
| Reversal | None |

### SN-8. The sentry confines itself in an empty sealed root

| Field | Record |
|---|---|
| Problem | Landlock alone bounds nothing where a launcher passes its namespace's root: a hostile program read `/dev/vda`, opened a 0600 tmpfs file read-write and opened `sysrq-trigger` |
| Baseline | New mount, PID, IPC and UTS namespaces; an empty sealed root holding `nodev,nosuid` copies of each directory the launcher gave (SN-21), made by the sentry; one slave mount point for later binds; a read-only root and `/proc`; every unnamed descriptor closed at start; its own user, in a user namespace that its launcher made where SN-20 is on, joined after the sentry made its namespaces and sealed its root; Landlock, whose file rules are a template option, on by default; read access to its own process directory and to a fixed list of `/proc` paths only, each held by an open descriptor; a waiting parent that keeps `CAP_KILL` alone, with `no_new_privs` and a filter of six calls; a filter that accepts calls only from the sentry's text, takes the socket options of one table and refuses the `mmap` flags that no mapping of the sentry uses; a broker outside the confinement for network namespaces, tmpfs mounts and the copies of SN-22 ([sentry/confinement.md](../sentry/confinement.md#the-confinement)) |
| Alternatives | Hardening the launcher's own mounts (it changed the agent's namespace); `/proc/net` of a process-made namespace through a helper's procfs (built and reverted the same day: `/proc/self/root` let a broker-identity process read the guest's `/etc/passwd`); a waiting parent with no capability (the kernel sends the sentry its parent-death signal with the dying parent's rights, so a kill of the parent left the sentry running: a gate run found it); threads of the sentry without the permitted set (no bound: every thread shares one memory) |
| Cost | Landlock costs 145 to 557 ns an open; a template may turn its file rules off (owner, 2026-11-17). 22 descriptors more a sentry for its `/proc` list |
| Failure | The bounding set was dropped after the user change, with errors ignored: all 33 drops failed and the full bounding set stayed until revision 24. Now dropped first, failing closed |
| Evidence | D60, D61, D69, D70, D45 (reversed), D76, D80; the third security review of 2026-11-18 (its judgment of each capability and of each other right) |
| Qualification | Confinement unit tests (the bounding set holds only the kept capabilities); the hostile-program probe |
| Reversal | None |

### SN-9. Speculation mitigations are a template's choice, off by default

| Field | Record |
|---|---|
| Problem | Under `mitigations=off` the switcher's return stack buffer fill does nothing and no IBRS guards the sentry, so the sentry is no boundary against speculative attacks; an IBPB on each switch costs about 3.1 us |
| Baseline | A template's `sentry_options.cpu_mitigations` (default false) keeps the guest's mitigations; `indirect_branch_barrier` (requiring them) makes the sentry force the barrier for itself ([sentry/README.md](../sentry/README.md#when-a-guest-runs-it)). The guest kernel's other hardening options are SN-28 |
| Alternatives | An indirect branch barrier at every switch for every guest (`spectre_v2_user=on`: a call 7.4 us against 1.2 us and the sentry slower than gVisor in every group but the start, M-39); mitigations alone cost little (below); a node-wide switch (reversed by D77: "this parameter must be set by the template", owner); the switcher's own barrier at an exit only (proposed, not built: with the barrier on, each map, unmap, protect, advise and remap request pays two barriers for nothing) |
| Cost | `auto` against `off` at revision 24: a null call +0.6 %, fork and exec +6 to 10 % |
| Failure | A template that keeps mitigations off accepts the speculative exposure inside its guest; the VM boundary to the host is unchanged |
| Evidence | D33, D77, DR-439 (amended 2026-11-16) |
| Qualification | The sentry drill with each option, checking the guest's Spectre v2 report |
| Reversal | A tenant class that needs the sentry as a speculation boundary by default |

### SN-10. Networking through the guest kernel's stack, behind the sentry's lists

| Field | Record |
|---|---|
| Problem | Tenants need sockets, network namespaces (bubblewrap) and route reads without reaching the kernel with raw messages or programs |
| Baseline | Real sockets; network namespaces made by a broker with a helper a namespace (owned by the tenant's user namespace where SN-20 is on); route netlink rewritten from listed shapes; no overlay, mount propagation or `CAP_NET_ADMIN` over tenant namespaces ([sentry/network-and-ipc.md](../sentry/network-and-ipc.md)) |
| Alternatives | A user-space network stack (SN-2); serving netlink wholly in the sentry (2,000 to 3,000 lines, fewer attributes); refusing reuseport programs (broke a QUIC server and a PHP test) |
| Cost | One round trip a socket call in a process-made namespace (M-37); a helper process a namespace |
| Failure | No docker, podman or nspawn inside a sentry (81 overlay, 30 propagation and 86 network-administration cases of gVisor's tests excluded, D31) |
| Evidence | Q7, D19, D31, D50 |
| Qualification | gVisor's route netlink tests; the census's network-namespace probe |
| Reversal | A product need for nested container engines |

### SN-11. Observability lives in the sentry at 14 instructions a call

| Field | Record |
|---|---|
| Problem | The sentry runs under launchers other than the agent; a stuck sentry must be diagnosable without a debugger |
| Baseline | The sentry's own log, metrics, watchdog and dumps; a progress word written at each enter and exit ([sentry/confinement.md](../sentry/confinement.md#metrics)) |
| Alternatives | No enter count (an enter and leave between two checks would look stuck); a build feature that drops the call-path part (production would have no watchdog) |
| Cost | 14 user instructions a call: a null call 369 to 383 instructions, +0.45 % mean time on a shared host. The shipped binary keeps its symbol table (4.4 MB against 3.8 MB); line tables stay beside the drive (24.3 MB in the binary, and source lines readable by tenants) |
| Failure | — |
| Evidence | DR-468 (owner: "accept this cost"), DR-469, DR-470 |
| Qualification | The watchdog and dump drills |
| Reversal | A cheaper progress mark with the same detection |

### SN-12. A call the sentry cannot serve answers an explicit error

| Field | Record |
|---|---|
| Problem | Silent successes broke real programs: `membarrier`, `MS_SHARED`, real-time policies, `mincore` "all resident" |
| Baseline | An explicit errno; never success for something not done; every refusal by a rule of the sentry's own counted and logged ([sentry/architecture.md](../sentry/architecture.md#refusals)). Which errno, and in which order of checks, is SN-35 |
| Alternatives | Pretending success for compatibility |
| Cost | Programs that probe and fall back see the refusal |
| Failure | — |
| Evidence | D35 |
| Qualification | The census probes pin errnos against native |
| Reversal | None |

### SN-13. A change lands only after the full regression; native and gVisor are a saved baseline

| Field | Record |
|---|---|
| Problem | A rebase passed gVisor's syscall tests case for case and still broke a path that is not UTF-8, an `epoll` wait of more than 1,024 events and the order of a child's end |
| Baseline | gVisor's full run, the whole census with two fuzz runs, the census of a tenant with no root (since 2026-11-22), the five runtime suites and the lock order, every time; native results of the functional suites are a saved baseline taken when the shared lab host was at most 20 % busy (the owner raised the bound from 10 %: the host is "seldom below 10 %"); only the sentry is rerun ([sentry/gates.md](../sentry/gates.md)). Since 2026-11-27 the gate also holds four rules against failures from outside the change: a workload that reaches the network runs one round more when it fails; a probe that the change adds or alters runs alone for 30 rounds; one failed part can run again with the run's own builds; the gate names the signal that stopped a guest. The performance baseline is SN-38 |
| Alternatives | A subset per change; a mirror of the registries on the host (it would take the network out of what the workloads test; not built) |
| Cost | 88 vCPUs and 176 GiB for the parallel part of a gate run; 42 to 55 minutes a run |
| Failure | A gate that fails for a cause outside the change costs a second run. None of the four rules passes a failure of the sentry: a sentry that fails a network workload in both rounds, or a part that fails again, is a regression as before |
| Evidence | The gate rule of 2026-11-14; D65 (amended 2026-11-16); 47 gate runs with a verdict up to revision 25, 19 failing first, mostly on real defects. Of the 14 final regressions from 2026-11-23 to 2026-11-27, 6 failed in one part for a cause outside the change: a slow registry, three probes whose own output moved from run to run, one JDK test, and a guest stopped by another session (evidence `regression-false-failures-2026-11-27`) |
| Qualification | The gate itself; 31 tests of the gate script |
| Reversal | None |

### SN-14. One sentry for each container, with a keeper for the pod

| Field | Record |
|---|---|
| Problem | Kubernetes containers in a sentry guest ran as plain guest processes; "no tenant code runs outside a sentry" |
| Baseline | runc's command line under containerd's runc shim; one sentry a container, whose waiting parent is the container's PID; the pod's sandbox container is a keeper (the runtime's own binary), not `pause`; cgroup v2 with cgroupfs; a soft memory limit below each container's limit (SN-24); the user namespace of the specification, made or joined by the runtime (SN-20); each place of a mount and the working directory resolved through the links of the container's root ([sentry/oci.md](../sentry/oci.md)) |
| Alternatives | One sentry a pod, as gVisor (one process's threads cannot sit in two memory cgroups, so limits, OOM and statistics break; gVisor needs a shim of its own); `pause` in a sentry (5 threads against the keeper's 1); the systemd cgroup driver (a round trip to PID 1 on every create) |
| Cost | An application container 3 processes, 7 threads, 3,830 KiB PSS (M-21); create and start 6 ms and 1 ms on Firecracker |
| Failure | Several sentries share one guest OOM score: the wrong sentry may be killed (left as it is by the owner). Each sentry ends its own largest process first (SN-24) |
| Evidence | Issue 529, D1 to D4. The owner on 2026-11-17: production runs no Kubernetes and no containerd inside a sentry guest; a pod runs in the sentry only on a plain Kubernetes node, whose own containerd calls the runtime through a RuntimeClass |
| Qualification | The OCI runtime drills (create, kill of a frozen container, failed create cleanup, a `kill` during a `create` that waits for its sentry) |
| Reversal | None |

### SN-15. jemalloc and the standard mutex

| Field | Record |
|---|---|
| Problem | musl's allocator serialized every sentry thread |
| Baseline | jemalloc; standard mutexes (a futex when uncontended) |
| Alternatives | Stack buffers everywhere; one or two jemalloc arenas, an `x86-64-v3` build, PGO (the sentry's own code is about 2.5 % of a call): none paid. Another mutex type (no measurement shows a gain over a futex with the same uncontended cost). A release of freed pages when the sentry goes idle (built and reversed, [Tried and not kept](#tried-and-not-kept)) |
| Cost | About 24 KiB of resident memory more a thread. An idle sentry keeps what a burst freed until its next allocation: about 1.7 MiB over the floor after a burst of commands |
| Failure | — |
| Evidence | D23: an 8-thread `pread` 17,149 to 6,031 ns; D95 (reversed) |
| Qualification | The concurrency group of the benchmarks |
| Reversal | None |

### SN-16. A closed number is held by the switcher's placeholder until the thread comes back

| Field | Record |
|---|---|
| Problem | Every tenant process's descriptors live in one guest table; a carried call names a guest descriptor number at dispatch and runs it at the next enter, so a close and a reopen between the two could send a read to another user's file (found by reading, not by a test) |
| Baseline | A number a thread's enter may still name is never free: a close while the number is held puts the switcher's placeholder (a file the device makes) on it with `dup3`; a carried call that meets the placeholder ends **not run** and the sentry serves the call again on the file its table names now; a failed `dup3` of the placeholder stops the sentry ([sentry/switcher.md](../sentry/switcher.md), [sentry/platform.md](../sentry/platform.md)). A slot of the pages of numbers follows the same idea from the other side: the sentry clears it before the number names another file or none (SN-30) |
| Alternatives | An `O_PATH` duplicate as placeholder with a sentry-only redo on `EBADF` (revisions 21 to 24): a FUSE or NFS file may act and then answer `EBADF`, so a write could run twice; it also left a carried call racing `dup2` answering `EBADF` about once in 500 readers |
| Cost | One store and two compares more on a call's success path (not timed); one placeholder file a sentry |
| Failure | — |
| Evidence | D57 (amended 2026-11-17), D78; revision 25: the race test answered `EBADF` in about 1 call in 860 at revision 24 and none in 14.4 to 19.7 million calls a round at revision 25 (M-115) |
| Qualification | The census's descriptor probe (content, `dup2` replacement on four numbers, a `vfork` child's own table); the switcher's file-table race self-test |
| Reversal | None |

### SN-17. The sentry calls the guest kernel through one safe wrapper crate

| Field | Record |
|---|---|
| Problem | The sentry makes several hundred kinds of host calls, many new (`openat2`, `statx`, extended attributes, the descriptor mount API) |
| Baseline | A safe system-call crate that covers them (rustix in sandbox-lab), with raw calls only where a listed case needs one (thread-local credentials, `clone` of the broker, the switcher's device) |
| Alternatives | `nix`, which lacked `openat2`, `statx`, extended attributes and the new mount calls; raw `libc` everywhere |
| Cost | One dependency of the sentry |
| Failure | — |
| Evidence | D30 |
| Qualification | Build and unit tests on both hosts |
| Reversal | A wrapper that lacks a call the design needs |

### SN-18. Clocks come from the guest kernel's vDSO

| Field | Record |
|---|---|
| Problem | Each clock read and timed wait cost a round trip |
| Baseline | The sentry and its tenants read clocks through the guest kernel's vDSO, so a clock read makes no system call. The sentry's own filter answers `ENOSYS` to a `clock_gettime` system call made from inside the vDSO's text (the vDSO's own fallback for a clock it cannot read), so the C library falls back to the system call from the sentry's text, which the filter allows ([sentry/confinement.md](../sentry/confinement.md#the-sentrys-filter), [sentry/signals-and-time.md](../sentry/signals-and-time.md#time)) |
| Alternatives | A clock of the sentry's own from a TSC fit: a restore brings back a stale fit |
| Cost | None measured on the call path; `nanosleep` 1,092 to 794 ns and a `clock_gettime` call 877 to 719 ns at revision 17 |
| Failure | — |
| Evidence | D63 |
| Qualification | gVisor's clock and timer tests |
| Reversal | None |

### SN-19. Oversubscription is measured inside one sandbox

| Field | Record |
|---|---|
| Problem | The sentry's density claim rests on many processes and threads sharing one sentry |
| Baseline | Oversubscribed benchmark cases (8, 16 and 32 processes or threads) run inside one sandbox, not one sandbox each ([implementation/benchmarks.md](../implementation/benchmarks.md#sentry-performance-comparison)) |
| Alternatives | Many sandboxes (measures the guest scheduler, not the sentry) |
| Cost | — |
| Failure | — |
| Evidence | D66: a null call 7.55 to 7.78 times native from 1 to 32 processes in one sandbox, against gVisor's 17.2 to 103 times (revision 17). At revision 29 (run `pf1124a`, evidence `perf-2026-11-24`): the group's geometric mean 2.15 times native against gVisor's 12.93 over 28 cases |
| Qualification | The oversubscribe group of the benchmarks |
| Reversal | None |

### SN-20. Each tenant has a range of the guest's IDs, in a user namespace that its launcher makes

| Field | Record |
|---|---|
| Problem | A guest may hold more than one tenant, each in a sentry of its own (owner, 2026-11-17). With no mapping, the user 1000 of two tenants is one user of the guest kernel and each owns the other's files, and the sentry's capabilities count over every file of the guest |
| Baseline | A tenant's IDs 0 to 65535 are a range of 65,536 guest IDs that no other sentry of the guest has: the first range starts at 100000; the design gives range `n` at 100000 + 65536 x `n` and no range twice in one boot, and a node guest, which holds one tenant today, takes the first. The launcher makes the user namespace and the mapped copies of the layers; the sentry takes one argument, a descriptor of the namespace, and joins it **after** it made its own mount, PID, IPC and UTS namespaces and sealed its root, so the tenant's user namespace owns none of them. The join is the first step of the change of identity: the kernel gives a joiner every capability of the namespace, and each later step takes them away there. Landlock and the filter follow. The mapping names numbers, not users. A template option, off by default; Landlock's file rules are a second option, on by default, apart from it; no option refuses another ([sentry/confinement.md](../sentry/confinement.md)) |
| Alternatives | No mapping, or one that maps each ID to itself, as runsc by default (the capabilities count over each file of the guest and of each other tenant; Landlock's file rules are then the one bound of a stray directory). A mapping that moves root alone (two tenants share every ID but root's, and the guest's own group 5 of `/dev/pts` is the tenant's). The sentry makes the namespace (the launcher needs one anyway to map the layers, and a pod's namespace exists before its containers). The namespace first, as runc joins it (the sentry would own each namespace made after it). A refusal of a writable toolkit mount with the mapping, or of a start without it in a guest of several tenants (owner: no refusal; the configuration is its user's) |
| Cost | The mapped layers cost an open with its close 18 ns and a `stat` 13 ns, measured for a process of the guest and not through the sentry (owner approved, 2026-11-17). A tenant ID above 65535 is not mapped (accepted). NFS takes no mapping: each owner of such a mount reads as the overflow ID, the server reads a tenant's root as no root, and a writable toolkit overlay answers `EOVERFLOW` to each change. In the namespace the sentry makes itself dumpable to read its threads' `/proc` files, so its core limit is 0 |
| Failure | The OCI runtime refuses a namespace whose maps differ from the specification's, that denies `setgroups`, or that leaves out the sentry's own ID. The sentry refuses to start where the launcher's root maps to its own ID, because it accepts its control channel's peer by that ID |
| Evidence | D80 (owner, 2026-11-17: the shape accepted, the cost approved); node drill 54 of 54 steps with the namespace, with and without the file rules, and 45 of 45 with the defaults; the OCI probe with a new and a joined namespace. Not run: two sentries with two ranges in one guest; the cost of an open with the sentry on the path; the time of a start |
| Qualification | The node drill with the option; the confinement tests that join a real namespace |
| Reversal | The default turns on when a guest holds more than one tenant. The third security review proposes it as the default; the owner kept it off on 2026-11-18 |

### SN-21. A directory that the sentry is given is a bind, named as bubblewrap names it

| Field | Record |
|---|---|
| Problem | Two sets of arguments gave the sentry a directory, one from the agent (`--mount DIR:PATH`, `--mount-fd FD:PATH`, `--mount-point-fd`) and one from the OCI runtime (`--view-dir FD:FLAGS:PATH`, `--view-file FD:FLAGS:NAME:PATH`), with control requests `AddMount` and `RemoveMount`. The names said that the sentry mounts. It mounts no file system of its launcher: the launcher mounts, and the sentry takes a copy of a directory |
| Baseline | `--bind SRC DEST`, `--bind-fd FD DEST`, `--bind-file-fd FD NAME DEST` and `--bind-point-fd FD`, each word an argument of its own, so a path may hold a colon. `--bind-flags FLAGS` before a bind names the flags that the view shows of it. A directory bind with no flags shows the flags of the directory's own mount; a file bind needs its flags; flags that no bind follows stop the start. The control requests are `AddBind` and `RemoveBind` with the request codes they had, so the channel's version does not change. The sentry refuses each old name ([sentry/integration.md](../sentry/integration.md)) |
| Alternatives | Both sets kept (two parsers, and names that mislead a reader about who mounts). A form with colons (a path with a colon breaks it). bubblewrap's own option for a read-only bind (it has none for `noexec`, which a mount of a container's specification may ask) |
| Cost | None at run time. A test script asks a sentry's `--help` which form it takes, because the reference of a regression is the base branch's build |
| Failure | — |
| Evidence | D79 (owner, 2026-11-17: the names are required, in bubblewrap's two-word form); 1,469 Linux tests of the sentry's and the agent's crates pass with it |
| Qualification | The agent's bind drill and the OCI probe of one file |
| Reversal | None |

### SN-22. Each view mount is a guest-kernel mount, and no guest-kernel lookup follows a link of the view

| Field | Record |
|---|---|
| Problem | A view's read-only and `noexec` flags and its masks were records of the sentry over one guest-kernel mount. Each way to name a file (a path, a descriptor, a link of `/proc`, `AT_EMPTY_PATH`, a relative link) was one more place where a check could be missing. A lookup that the guest kernel made in one step followed a relative link below the mount the path named: `chmod`, `chown`, `utimensat`, `mkdir`, `mknod`, `symlink`, `link`, `rename`, `rmdir` and `unlink` acted below a read-only bind, `stat`, `access`, `chmod` and `unlink` reached a masked file, and an exec checked `noexec` by the path's mount. Each review of 2026-11-17 found one more way to name a file that a check of a view mount missed, a rename between view mounts, a socket's bind and a link of a descriptor among them |
| Baseline | Three parts. (1) No lookup of the guest kernel follows a link of the view: the scoped lookup's flags hold `RESOLVE_NO_SYMLINKS`, a link answers `ELOOP`, the sentry's walk resolves it, and the view mount of the resolved file decides; each path call makes its lookup before the view's checks. (2) Each real mount of a directory of a view is a guest-kernel mount of its own, which holds the view's read-only and `noexec` flags and the bounds of a mount: the launcher's bind is the sentry's copy with its flags, and a tenant's bind, the copies of a recursive bind, a `ramfs` and each mount of a new mount namespace are copies that the broker makes on the scratch tmpfs; a remount changes the guest kernel's mount first and takes its answer. (3) A matrix of each rule of a mount against each way to name a file runs first: about 6,000 cases compared with native Linux, and a script that fails CI when a call of the dispatch table is neither a row of the matrix nor an exemption with a reason ([sentry/files-and-paths.md](../sentry/files-and-paths.md), [sentry/census-probes-mount-rules.md](../sentry/census-probes-mount-rules.md)) |
| Alternatives | Link following kept below each mount that holds no mount of the sentry's own (declined by the owner: it rests on a correct mark of each mount, and a wrong mark opens the bypass again). One more check in the sentry for each miss (the class returns; gVisor needs no such check because each of its files carries its mount). The earlier rule: only opens and extended-attribute calls refuse link following, and the bypass is a stated limit (the source's own review of 2026-11-17 showed the bypass in a census guest, with a tenant's own bind and with a specification's read-only paths) |
| Cost | A path through a link that is neither the first name from the root nor the last name pays the sentry's walk, several requests in place of one; a first and a last link pay one read each; a `..` pays one request where the walk holds the directory and three where it does not (design goal, not measured; DR-464 amended). Since 2026-11-18 a `..` from a directory that a lookup of the same walk passed takes no request: a compiler's path with three `..` takes 2 requests in place of 5, and 458 of 594,860 calls of the counted workloads walk for a `..`. One broker request a tenant bind, remount and real mount of a new mount namespace, and one guest-kernel mount a view mount, bounded by `fs.mount-max` (owner, 2026-11-18: accepted, no hot path pays them). Not timed |
| Failure | The broker keeps `nosuid` and `nodev`, mounts on a name of the scratch tmpfs alone and never on a mount's root, and unmounts and reconfigures by name only a mount that it made. A launcher's read-only bind stays read-only in every copy, where the guest's root may clear it natively: one of four differences by design |
| Evidence | D81, D82; DR-464 amended 2026-11-17 and 2026-11-18. The matrix found 1,273 differing answers before D82 and its fixes, and none but four by design after; a review of D82 found 18 more defects, each fixed (evidence `view-matrix-2026-11-18`, `rules-review-2026-11-17`) |
| Qualification | The mount-rules matrix of the census and its completeness script; the kernel-rules probes |
| Reversal | None. Two records stay the view's own: a bind of one file, and a mount that the launcher binds while the sentry runs |

### SN-23. A tenant may have no root: the sentry then holds no capability and starts with the tenant's first process

| Field | Record |
|---|---|
| Problem | The sentry keeps eight capabilities, and its filter allows `capset`, so a sentry that tenant code took over has all eight. The count cannot fall without the loss of a rule of Linux for a tenant's root (`dpkg`, `tar`, `useradd`) |
| Baseline | A template option, `sentry_options.tenant_root`, true by default. False: the tenant is one user with no capability. The sentry takes that user's IDs as its real, effective, saved and file-system IDs, the user's groups, an empty bounding set (dropped first), empty permitted, effective and inheritable sets, and `no_new_privs`; the start reads the three sets back from the kernel and fails where one is not empty. A thread that would wear another identity is refused before any call of the guest kernel. A process starts only as that user. The sentry starts with the tenant's first process, which is the template's start, because the agent learns the user there; the startup snapshot holds the sentry as before ([sentry/confinement.md](../sentry/confinement.md)) |
| Alternatives | The first proposal kept `CAP_SETUID` and `CAP_SETGID` for a tenant of several users. It narrows nothing: a taken sentry makes the two effective, wears the owner of any file, root among them, and changes the file's mode as its owner, so it reaches each file that `CAP_DAC_OVERRIDE` reaches, and the filter cannot tell that use from the sentry's own. Single capabilities dropped for a tenant with a root (each loses a rule of Linux for root) |
| Cost | One user a sandbox: `sudo`, `su`, a package install and an exec as root or as another user are refused, and an exec that names no user is root's by its contract and is refused. The node's settle commands of a startup build are root's and do not run, with a warning. A program that the user may run and not read answers `EACCES`, because the sentry reads the file as the user. A guest process of that user that sees the sentry may signal it. No path of a create or a restore changes |
| Failure | A refused exec answers with its reason, as a request that the agent does not support |
| Evidence | D83 (owner, 2026-11-18: the start with no root is needed; the user namespace stays off by default); the census of one user: 48 workloads as their native runs, 0 regressions; node drill 53 of 53 steps; a part of every final regression since 2026-11-22 (66 to 68 workloads) |
| Qualification | The gate's census of a tenant with no root; the unit test that drops to one user and reads the guest kernel's status of it |
| Reversal | None. Open: the OCI runtime does not pass the option; the node could run the settle commands as the start's user |

### SN-24. The sentry ends a tenant process before the guest kernel's OOM killer would

| Field | Record |
|---|---|
| Problem | The guest kernel's OOM killer scores the sentry by its own pages, not by its tenants' pages, which sit in address spaces that are no task's memory. When it ends the sentry, every tenant process ends, and its reaper frees the sentry's heap, not the tenants' pages. Two of three paths ended the whole sentry: the agent's guard and the kernel |
| Baseline | One thread of the sentry blocks on `memory.events` of the sentry's own cgroup, which the sentry opens read-only at its start. Two causes end a process: a **wall** (memory that reclaim cannot drop reaches the soft limit `memory.high`, or a charge reaches `memory.max`) and a **churn** (file pages fault back in for three looks, one look a second). The victim is the process with the most resident pages plus its `oom_score_adj` in thousandths of the hard limit's pages, never one at -1000, with every process that shares its memory. The watch waits at most 2 s for the victim's address spaces to drop and pauses 50 ms between looks; it holds its buffers from the start and allocates nothing before the end is sent. The rule lives in one crate that the agent's guard shares; in a sentry guest the guard ends no process and raises the limit at its own wall. The OCI runtime writes `memory.high` a sixteenth below a container's limit. Each launcher reads the sentry binary's loaded segments ahead before the sentry's cgroup holds it. The sentry's OOM score stays 0 ([sentry/memory-and-processes.md](../sentry/memory-and-processes.md)) |
| Alternatives | The killer in the agent (it serves the agent alone; the OCI runtime keeps the kernel's end of the whole sentry). The killer in the broker (it cannot end a tenant process, and it holds `CAP_SYS_ADMIN`). A score of -1000 (owner chose 0: a cgroup OOM that the watch misses then stalls the guest, and a global OOM panics it). A hook of the switcher in the kernel's OOM path (the one way with no race; it adds hook lines and a path by which the kernel ends a tenant process; kept for a guest where the watch still loses). Ending the process that reads the churning files (the sentry cannot see it: the kernel counts refaults for the cgroup, and a count at each switch would cost the hot path). Locking the sentry's code in memory (it pins pages under the host's pressure too; owner chose the read-ahead first) |
| Cost | One blocked thread and four descriptors a sentry; a look reads three small files. No hot path changes: a create sends one request more, which no reply waits for. One version step of the control channel (to 8) for the node's switch and the event that names the ended process |
| Failure | Where the watch falls behind, the kernel still ends the whole sentry. The first drills lost the sentry to the kernel in each run of four allocators: the sentry's code was page cache charged to the container's cgroup, reclaim took it at the limit, and the watch refaulted its own code while the kernel held it back. A later review found the watch blocked behind a `MAP_POPULATE` fill under the map's lock, and a churn that counted every first read of an uncached page |
| Evidence | D84 (owner, 2026-11-18). OCI drill, three runs: one allocator at a 128 MiB limit loses 1 process; four allocators of 256 MiB each lose 4 within 300 ms; a holder of 100 MiB with churning file pages at 160 MiB loses 1; the container runs on and no kernel OOM kill occurs (evidence `memory-watch-2026-11-18`) |
| Qualification | The OCI memory drill; the node drill's OOM step; 24 unit tests of the shared rule |
| Reversal | The kernel hook, if a guest shows the watch losing |

### SN-25. A `sendfile` between real files is the guest kernel's own call

| Field | Record |
|---|---|
| Problem | The sentry copied each `sendfile` through a buffer of its own, up to a MiB that it allocated and zeroed at each call: a read into it and a write out of it |
| Baseline | A `sendfile` of a real regular file or memfd into a real file, pipe or socket that is not a netlink socket is the guest kernel's `sendfile` on the two descriptors, 1 MiB a piece, with a look at signals between pieces; the sentry's filter allows the call. The sentry keeps its own copy for a netlink socket (whose messages it reads), for a file output under a file-size limit, and for a Unix socket whose peer asks for the sender's credentials (the copy carries the caller's identity, the kernel's call the sentry's). Only a regular file is an input: a real regular file, a memfd, or a file of the sentry's `/proc` and `/sys` trees whose guest-kernel file can be read by splicing (SN-35) ([sentry/io-and-pseudo-files.md](../sentry/io-and-pseudo-files.md)) |
| Alternatives | The copy for every pair (the cost). Any kind of input, as Linux takes (the sentry's copy from a socket or a terminal into a pipe loses the bytes that a short pipe does not take) |
| Cost | None |
| Failure | Three defects of the first form, found by review: bytes moved into a Unix socket whose peer asks for credentials carried the sentry's identity, which the receiver read as the peer's; an `EAGAIN` of the input was taken for a full output and the call went round until a signal; a pending signal made the call answer a restart before its first piece, where Linux moves it |
| Evidence | D85 (owner, 2026-11-20, from another team's gVisor patch). nginx sending a 1 MiB file serves 1.49 times the requests of the sentry before, at native's rate, with 0.41 of its CPU; a 64 MiB file copy takes 0.94 of its time (evidence `sendfile-2026-11-20`) |
| Qualification | The file and server groups of the benchmarks; the read-write argument probe |
| Reversal | None |

### SN-26. The switcher's file answers take NFS, FUSE and overlay files

| Field | Record |
|---|---|
| Problem | The file answers took local file systems only. A node guest's tenant tree is the template's overlay, and many sandboxes mount network volumes; the owner on 2026-11-20: access to NAS and FUSE is one of a sandbox's most important functions |
| Baseline | The sentry alone names the file systems whose regular files the switcher answers: ext4, tmpfs, XFS, Btrfs, NFS and overlay always, and FUSE (virtio-fs among it) for a file that seeks. A FUSE daemon may open a file as a stream, which the system call reads with no position, so such a file stays out. The switcher hands a restart code back to the sentry, as an enter's call does. The overlay needed no hook, request or revision ([sentry/switcher.md](../sentry/switcher.md)) |
| Alternatives | NFS and FUSE kept out for a restart that the switcher was said not to make (the reason of D75; a reading showed that it gives the restart code back). Directories answered too (4 to 7 % of a walk of a local ext4 as a design goal, about 1 to 3 % on NFS and FUSE; not now) |
| Cost | A call can wait for its server inside the switcher; SN-27 exists for a kill of such a thread |
| Failure | The kept file-system types were keyed by device number, which a new superblock can take after an unmount: a FUSE mount read as a local one, and the close of a duplicate sent its daemon no flush (reproduced). The host now forgets the kept types at each tenant tmpfs and each added bind |
| Evidence | D86, D91. A read of 4 KiB of cached NFS takes 0.71 of its time before (evidence `nas-2026-11-20`). On an overlay: fio's random 4 KiB reads 1.03 times native for 1.70, `dd`'s 4 KiB reads 1.07 for 2.07 (evidence `overlay-files-2026-11-22`) |
| Qualification | The NAS and overlay groups of the benchmarks; the census's NAS and overlay probes, which the guest serves itself |
| Reversal | None |

### SN-27. A kill ends a thread that sleeps on in its application; sinks and I/O counts (revision 26)

| Field | Record |
|---|---|
| Problem | Three gaps. A `SIGKILL`, an `exit_group` and an exec reach a thread as a kick, which ends no sleep that only a fatal signal ends, so a thread that waits for an NFS server kept its killed process until the server answered; natively the process ends at once. A write to `/dev/null` took a round trip (0.600 us against 0.097 natively). The reads that the switcher answered reached no count of `/proc/<pid>/io` |
| Baseline | A device request answers how a thread of the caller's process sleeps. The caller of a kill waits at most 1 ms after its kicks for each thread inside its application to leave it or to show such a sleep, and looks again up to 1 s apart while a thread could still start one. It claims a sleeping thread in two looks, and a sentry thread of its own makes that thread's end in its place. A kicked thread reads its end before it serves any exit, after the barrier that clears its interrupt, so a round trip pays nothing more. A thread asleep in a call of the sentry's own stays. The switcher answers a write to a sink with the count and reads no byte, and its page counts each answered call and its bytes ([sentry/switcher.md](../sentry/switcher.md), [sentry/signals-and-time.md](../sentry/signals-and-time.md)) |
| Alternatives | A kick that kills: the switcher puts `SIGKILL` in the thread's own pending set (it leaves a rule of the kernel, a `SIGKILL` that the signal path does not deliver, and must tell its own from a real one). The sentry reports the end and lets the thread end itself later (the task, its address space and the file's reference stay out of sight). NFS mounted `soft` (changes what every application sees of an outage; a choice of the node's mounts). A check of the end around each enter (12 user instructions a call; an A/B of the round's changes with it measured four micro calls 1.0 to 1.5 % slower in 8 of 8 rounds) |
| Cost | 3 user instructions a round trip (439 to 442 of a null call), within what a change of layout alone moves; only a kicked thread loads its end. One sentry thread for the time of an end made in another's place |
| Failure | The move of the check to the next look at signals made a defect of high weight: a claimed thread carried out the exit it had left with, so a rename or an unlink ran after its process's end. Nine more defects of the first form came out of the same review (a `SIGKILL` sent to one thread, an exec that took the first ID early, a look of 1 ms only). A claimed `vfork` child is never claimed; a process that shares memory by `CLONE_VM` without `vfork` still is (left by the owner) |
| Evidence | D87 (owner, 2026-11-20); the review of 2026-11-21 (28 findings, 26 fixed, 2 in part). The census's NAS probe answers as native at a kill, at the exit of the first thread and at an exec while another thread's read waits (evidence `rev26-2026-11-20`) |
| Qualification | The NAS probe with a stopped server; the I/O count probe; the switcher's self-tests |
| Reversal | None |

### SN-28. Every guest kernel zeroes its stack variables; two more hardening options are a template's choice

| Field | Record |
|---|---|
| Problem | The sentry passes a tenant's calls to the guest kernel, so the guest kernel is a part of the boundary in front of the VMM. Every guest kernel ran with three hardenings of Linux off |
| Baseline | Every kernel recipe compiles in zeroed stack variables, with no switch. A template's start in the sentry may ask for a random offset of the kernel's stack and for each allocation zeroed, each false by default; the node passes one fixed argument for each and takes neither from its own boot arguments ([sentry/README.md](../sentry/README.md#when-a-guest-runs-it)) |
| Alternatives | All three on for every guest (10.0 % of the micro calls natively and 8.2 % in the sentry). All three as options (the zeroed stack is the cheapest, costs no memory and is upstream's default). The zeroed allocations off until a run measures their memory (a restored guest then wrote no more memory, within the spread of the runs) |
| Cost | On the micro calls in the sentry (geometric mean of 30 cases): the zeroed stack 3.2 %, the random offset 6.3 %, about 30 ns at each kernel entry, the zeroed allocations 4.8 %. A restored guest writes 162,352 KiB with zeroed allocations against 162,965 KiB without, the mean of six guests each |
| Failure | The random offset covered none of the switcher's paths: its hook returned before the kernel chose the offset. The patch now runs the hook below the offset |
| Evidence | D88, DR-478 (owner, 2026-11-20, after the measurement); evidence `kernel-hardening-2026-11-20`, `init-on-alloc-memory-2026-11-21` |
| Qualification | The kernel build refuses a configuration without the zeroed stack; the node drill reads the guest's arguments for each option |
| Reversal | A measurement that shows a steady cost of the zeroed stack on a workload |

### SN-29. A blocking write of one range to a socket runs at the enter as a send that does not block (revision 27)

| Field | Record |
|---|---|
| Problem | A blocking write to a socket was an I/O request of the sentry, because a short write must not reach the application: the request, its pins and the second kernel entry were 4 to 5 % of a messaging workload |
| Baseline | The enter carries the write as a `sendto` with `MSG_DONTWAIT` and `MSG_NOSIGNAL`, and gives the application no count below the least that the sentry names in the page. A shorter count or `EAGAIN` comes back to the sentry, which goes on from the bytes that moved. The enter never sleeps in the call. A pipe is not taken; a Unix socket that is no byte stream keeps the request ([sentry/switcher.md](../sentry/switcher.md)) |
| Alternatives | The I/O request for each such write (the cost). A build without the rule of a whole count (the measurement's form; a short write would reach the application) |
| Cost | One field of the page; one compare at the enter's return |
| Failure | The first form sent the rest of a partly sent write through a new lookup of the number: a close by another thread answered `EBADF` after bytes had left, and a `dup2` sent the rest to another file. The rest now goes only to the open file whose real descriptor the thread holds since it left the call to its enter; in each other case the write answers the bytes that moved. The same review found two older defects of the send loops: `SIGPIPE` after a part had moved, and a socket's error dropped |
| Evidence | D89 (owner, 2026-11-21). A lab build without the whole-count rule: 16.0 % less time of the messaging workload with threads and 9.5 % with processes (evidence `walks-profile-2026-11-21`); the review of 2026-11-22 |
| Qualification | The switcher's self-test of the least count; the census's socket-write probe |
| Reversal | None |

### SN-30. Pages of numbers, written by the sentry with no request, replace the tables of files and of sinks (revision 30)

| Field | Record |
|---|---|
| Problem | A file entered the switcher's table at its 8th call, by a request. A file that a search or an archive reads has three calls that the switcher could run, and never entered: each was a round trip. An entry at the open by requests lost with many threads (SN-5) |
| Baseline | An address space has a slot of 64 bits for each descriptor number of its application, in pages that mappings of the sentry make: 512 number slots a page, the first page by itself and the later ones under a page of pointers. A slot names a real descriptor of the sentry under a serial number that no other slot ever holds, or a sink. The sentry writes a slot under the descriptor table's lock, with no request, and clears it before the number names another file or none. The switcher takes the file of that descriptor, reads the slot again, and runs the call only where the slot holds the same value, so the address space holds no file reference. A slot holds the sentry's descriptor plus one in its low 20 bits (all ones names a sink) and the serial number above them; serial numbers come to a thread in blocks of 4,096. A regular file gets its slot at its open. A table with no pages counts 2 for each open of a regular file and 3 for each call that asks for a slot, and takes its pages at 64: 32 opens alone, or 22 calls alone; a file that its open did not name asks at its 8th call. The table's type keeps the rule: an entry leaves a number only through two functions that clear its slot first, and no function hands out an entry to change ([sentry/switcher.md](../sentry/switcher.md), [sentry/switcher-kernel.md](../sentry/switcher-kernel.md)) |
| Alternatives | The table of files with entry at the open by requests (SN-5: slower with many threads). A page beside the table (the first prototype; the second showed that the page serves a sink and a high number 5 to 7 % faster than the tables). A cache line for each slot, 64 slots a page (at most 1.5 % with four CPUs, nothing with eight). The pages taken at a table's first open (one mapping of the sentry's own address space a process: a fork and exec in four processes 6.5 % slower, a shell loop of 16 jobs 10 %, because every thread of every process shares that address space's lock). No count before the pages (a command that ends early pays about 13 us for nothing; the owner kept the count) |
| Cost | One page of kernel memory a process that takes the pages, one page more for each later block of 512 numbers that it uses, and one page of pointers with the first such block (the source's own record says "a second page for the first number above 511"; the code allocates the page of pointers too); an open with its close alone 2 to 3 % more, and a `stat` 1 %; a number at or above 262,144 has no slot. A change of a number that skips the clearing could answer from another regular file of the sandbox, where the table's reference kept the answer to a file of the same process (owner accepted, 2026-11-25) |
| Failure | The three requests of the tables answer `ENOTTY`. The first fuzz run did not reach the answers of a slot, which only a store names now: the executor gained a pseudo-call that names a slot |
| Evidence | D96. In two guests the built sentry: `rg` with one thread 2.445 to 2.027 times native, with 16 threads 2.199 to 1.942, `tar` 1.841 to 1.589. Against the kept baseline (run `pf1125a`): `rg` with one thread 2.16 times native where revision 29 had 2.53, `tar` 1.60 for 1.81 (evidence `rev30-2026-11-25`, `fd-page-2026-11-25`) |
| Qualification | A model test of 200,000 random steps of the table against a mock page; two race probes of the census, each trusted once a mutant of the clearing fails it; the self-test of two threads storing and clearing while the switcher answers 400,000 calls |
| Reversal | None |

### SN-31. An enter comes through the calling thread's page only (revision 29)

| Field | Record |
|---|---|
| Problem | Two ways led into an application: the page, and a request by `ioctl` that left a pending state for a hook after each system call's handler. No sentry of the required revision could reach the second |
| Baseline | The request, its pending state, its hook and its swap of the GS base leave the patch: 92 lines less in the kernel files and one hook line less in an upstream file. The request's number answers `ENOTTY`, and no request takes it again. The sentry loses its fallback and its filter refuses the number ([sentry/switcher-kernel.md](../sentry/switcher-kernel.md#carry-rules)) |
| Alternatives | Keep it as dead code (the review of the patch left it so: the end needs a revision and was expected to gain no time) |
| Cost | One revision of the interface |
| Failure | — |
| Evidence | D93, D94 (owner, 2026-11-23: accepted for the code that leaves, with no gain expected; the rule that a change which adds to the switcher needs a measured gain stands). A measurement then showed a gain: a null call 0.582 us where it took 0.604, 22 ns or 3.7 % less in eight pairs of guests, and an open with its close 2 % less, because the exit no longer zeroes and guards a stack frame of 160 bytes for the request's answer. A file-backed page fault measured 0.7 ns more on a path that runs no switcher code: a control kernel with the old layout takes the old time, so the build's layout made it (evidence `rev29-2026-11-23`) |
| Qualification | The self-tests enter through the page by one helper |
| Reversal | None |

### SN-32. The sentry's descriptor table takes room for 1,024 numbers before its second thread

| Field | Record |
|---|---|
| Problem | The guest kernel doubles the descriptor table of a process that needs a number past its end, and where more than one thread shares the table the growth waits a grace period of RCU, 5.5 to 27.8 ms each in the measured run, in whichever thread opened. The sentry's threads share one table that holds the real descriptors of every tenant process. A sandbox that runs one command took 19.6 ms, of which 15 were the first wait; a program that keeps 3,000 files open waited six times, about 90 ms of its 100 |
| Baseline | While it has one thread, after its last fork, the sentry copies a descriptor to the number 1,023 and closes the copy (the table keeps its size); where the limit of open files or `fs.nr_open` refuses the number, it halves the room and tries again, down to 64; the start record names the room ([sentry/platform.md](../sentry/platform.md)) |
| Alternatives | Room for 256 (about 2.1 KiB; a sentry past 256 descriptors still waits). Room for 256 and a thread that grows the table ahead once it is three quarters full (not prototyped). Nothing |
| Cost | 8.6 KiB of kernel memory a sandbox (owner accepted, 2026-11-26). A sentry past 1,024 descriptors waits at each doubling after, as before |
| Failure | — |
| Evidence | D97. A sandbox that runs `/bin/true`: 4.83 ms for 19.6, which is 1.85 times native for 7.5; 20 sandboxes at once 22 % less time; `rg` in 16 processes 10 % less; a shell loop of 16 jobs 8 % less; no case slower (evidence `fd-table-growth-2026-11-26`). Found by the spacing of a start's times, 4 ms apart, the guest kernel's tick |
| Qualification | The start group of the benchmarks; a unit test of the room |
| Reversal | A measured start of the node's own sentry, whose descriptor count at the first growth differs, is owed |

### SN-33. A thread that execs releases the address space it leaves at the first of three events

| Field | Record |
|---|---|
| Problem | A thread kept the address space that its first exec left until the thread's end, to keep the guest kernel's teardown off the exec's path. The pages of a fork's parent stayed with the child's old address space for the child's life: a parent of 300 MiB that wrote its pages again held 601 MiB, where Linux and gVisor hold 300, and a `flock` of a file that the old image mapped stayed as long |
| Baseline | The thread lets the old address space go at the first of: its first sleep in a wait of the new program, on its own thread; its end; and 10 ms after the exec, by a sweep on the sentry thread that waits for the end of the first process. The exec arms a timer where none is armed. A sweep drops each old-space slot whose thread let go by itself, ends each one that is due with no lock held, and sets the timer for the oldest that stays, no sooner than 1 ms after itself; nothing is armed while nothing is kept. A child of `vfork` keeps nothing. Each sentry thread maps the pages that it shares with the switcher through the spare space, which is empty, so the mapping holds no address space of an application ([sentry/memory-and-processes.md](../sentry/memory-and-processes.md)) |
| Alternatives | The teardown on the exec's path, as Linux (a loop of one shell 6.1 % slower; with the end of a process fixed too, 10.0 %). Another thread that closes the old address space at once (one loop 3.4 % faster, four loops at once 9.4 % slower). The first wait alone (a program that never waits keeps the copy for its life). A sweep at 100 ms or 1 ms (a parent that writes at once keeps 60 %, 6 % and 1 % of the copy at 100, 10 and 1 ms; no A/B told the three apart in time; owner chose 10 ms). A sweep that keeps each entry until its own time (the timer expired once for each exec: a shell loop of four jobs 4.1 % slower) |
| Cost | One timer descriptor and one event descriptor a sandbox, with one address space descriptor less, and no thread more: under 1 KiB of kernel memory by the kernel's structures, a design value, not measured. A fork, exec and wait takes about 600 user instructions more of its 1.22 million. One shell's loop is 0.5 % slower with 48 rounds, most of it with no change of behavior (owner accepted, 2026-11-26) |
| Failure | After the first built form, an exec in a sentry that reuses no thread (after the first change of a nice value, of the CPUs or of a timer slack) still held 601 MiB: each such thread mapped its pages through its own first address space. The mapping through the spare space ended it |
| Evidence | D98, D99. The parent's writes at once after the fork: 99 ms and 319 MiB at most, for 168 ms and 601 MiB before and 98 ms and 300 MiB natively; after 20 ms of other work 301 MiB. Under `nice`: 321 to 323 MiB for 601, and a lock of a mapped file free 20 ms after the exec in 100 of 100 rounds (evidence `space-end-2026-11-25`) |
| Qualification | The census's exec probe; unit tests that one sweep serves a run of short programs and that the next sweep keeps its gap |
| Reversal | Open: an address space still outlives its process's end by a moment (a `flock` of a mapped file answers busy in 978 to 1,000 of 1,000 rounds right after the parent's `waitpid`); the fix costs a shell's loop 3.5 to 3.8 % and waits for the owner |

### SN-34. Small arguments come from the switcher's copy, and answers go back at the thread's return

| Field | Record |
|---|---|
| Problem | Each request that reads an application's memory costs about 300 ns. A `select` that does not wait made two such requests and a write where a `poll` made none; `capget` was 16.5 times native and a socket's option or name 8 to 9.5 times, with no cause on record. Before the group `calls` of 139 calls the comparison measured about 30 kinds of call |
| Baseline | A table of the sentry names, for each call, the arguments that the switcher copies at the call's exit: the first set and the timeout of `select` and `pselect6`, the header of `sendmsg` and `recvmsg`, the first header of `sendmmsg` and `recvmmsg`, the length of `getsockopt`, `getsockname` and `getpeername`, the set and timeout of `rt_sigtimedwait`, the header of `capget`. The calls that only answer write their answer as the call's result, at the thread's return. A `poll` or a `select` of more than four descriptors looks its files up together, one lock of the table for each 256. A `readlink` reads its target into 256 bytes of the stack and asks again with 4,096 only where a target fills them. No answer of any call changes ([sentry/platform.md](../sentry/platform.md)) |
| Alternatives | `accept` and `recvfrom` in the table (Linux reads their length after the wait). `getxattr` by path through the list of names (it would answer `ENODATA` where Linux answers `EACCES` or `EOPNOTSUPP`; its safe form is a path request of the switcher, taken up and not built). The array of buffers of a message at the enter (the table copies an argument, not what one points at). `chdir`, `statfs` and the third argument of `ioctl` (they change answers or need another design) |
| Cost | None on a call that the table does not name; the sentry alone changes, the patch does not |
| Failure | The new probe of the waits found a defect of the head: a `ppoll` with a timeout whose array the program may not write did not answer `EFAULT` |
| Evidence | D100, D101, D102 (owner, 2026-11-27). Beside the head in one guest: a `select` that does not wait 1,057 ns for 1,756; a `poll` of 1,024 ready descriptors 61.2 us for 105.9; a `sendmsg` with its `recvmsg` 2.65 us for 3.03; `capget` 691 ns for 2,481; `getsockopt` 1,023 for 1,653; `rt_sigtimedwait` with no wait 839 for 1,337; a `poll` of one descriptor 2,521 user instructions for 2,517; a `readlink` of a name that is no link 108 user instructions fewer of 2,753 (evidence `waits-profile-2026-11-27`, `call-args-2026-11-27`, `readlink-2026-11-27`) |
| Qualification | The census's probes of the waits and of long link targets (1 to 4,095 bytes on two file systems); the `calls` group of the benchmarks, 139 single calls listed by their time past native |
| Reversal | None |

### SN-35. A call's arguments: Linux's order and errno, and never weaker than gVisor's checks

| Field | Record |
|---|---|
| Problem | The sentry keeps many rules of Linux itself, and a missing check is a defect whatever the guest kernel checks behind it. The owner's rule of 2026-11-18: gVisor's checks of a call's arguments hold years of findings, and the sentry's checks of the same call are never weaker |
| Baseline | A check that gVisor makes is kept. Where Linux and gVisor differ the stricter answer holds, with Linux's errno. Where only Linux checks, Linux's answer and order hold. The owner keeps an exception where gVisor refuses what Linux takes, nothing is guarded by the refusal, and a program that Linux serves would fail: each such row carries its reason in a comment, so a later reader does not change it into gVisor's answer ([sentry/system-calls.md](../sentry/system-calls.md)) |
| Alternatives | Linux's answer everywhere (weaker where gVisor found a reason to refuse). gVisor's answer everywhere (of 246 probe rows gVisor answers otherwise than Linux on 81: it takes what Linux refuses on 23, gives another errno on 27, gives another value on 8, and refuses what Linux takes on 23, among them features that it lacks) |
| Cost | One cost on a hot path came with the fixes and was removed: a second guest-kernel call on each shared map of a memfd, for seals that the kernel checks itself |
| Failure | The owner first kept three checks Linux-compatible (2026-11-19): `umount2(MNT_FORCE)`, `personality`'s unknown bits, and `sendfile` of a socket or a terminal into a pipe. The third then lost bytes in the sentry's copy, and took gVisor's rule: a regular file alone is an input. Eight more stay Linux's after gVisor's run of the probes: `newfstatat` with a sync flag, `preadv2` and `pwritev2` of no bytes with an unknown flag, `lseek` of a signalfd, `get_mempolicy` with a wrapping node count, `SHM_STAT` past the index bits, `select` and `pselect6` past the descriptor table, `seccomp` with a high half of its operation, and `unshare` of `CLONE_VM` or `CLONE_SIGHAND` by a lone task. No privilege was added for the shared hard limit of pending signals: one user that fills it can make another user's `timer_create` answer `EAGAIN` |
| Evidence | The fourth review (2026-11-18 and 2026-11-19): about 330 call numbers in ten families read against gVisor's handler and Linux 6.18; 142 findings (1 high, 38 medium); 132 fixed, 7 in part and 3 not fixed by 2026-11-23, each fix with a unit test that fails without it. A review of the fixes found 17 defects that the fixes made or left and one hot-path cost, then three more of `splice` and `sendfile` |
| Qualification | Ten census probes, one for each family, which send the refused arguments natively and in the sentry; the list of known differences |
| Reversal | A row of the exceptions returns to gVisor's answer when it is shown to lose a byte or to guard a state |

### SN-36. Every sentry table that a tenant can size has a bound

| Field | Record |
|---|---|
| Problem | One tenant must not end or fill the sentry. The third review found tables with no bound: tasks, the echo of a terminal, the options of a mount context, detached mounts and mount namespaces, semaphore values across IPC namespaces, the arguments and the stack of an exec, the vectors of a `poll` |
| Baseline | Each bound is Linux's where Linux has one and gVisor's where gVisor has one: 65,536 tasks, zombies among them (`EAGAIN`); IDs of a PID namespace that cycle below 4,000,000 from 300 and skip each in use; 1,024 copies of mount namespaces; detached mounts within `fs.mount-max`, apart from the attached ones; the kept options of a mount context within a page; the semaphores of all namespaces together within one namespace's bound; 2 MiB for the arguments of an exec and 128 MiB for its stack; 2^20 descriptors for a `poll` or a `select`; 253 descriptors in one message; one owner at most a quarter of a shard's record locks; 40 links for a `statfs` through `/proc` ([sentry/architecture.md](../sentry/architecture.md#constants)) |
| Alternatives | The guest's memory limit as the only bound (the sandbox may end first; with 4,000,000 IDs in use the search for an ID looped with the table's lock held) |
| Cost | A count beside each table; no call on a hot path |
| Failure | A table past its bound answers the errno that Linux or gVisor answers there, never a stop of the sentry |
| Evidence | The third security review (2026-11-18), its steps 3 to 5; each bound read in code at revision 30 |
| Qualification | The unit test of each bound; the dispatch fuzz |
| Reversal | None |

### SN-37. The pin of gVisor's tests moves with upstream, and upstream's changes are read against the sentry

| Field | Record |
|---|---|
| Problem | The regression built gVisor's tests from one pinned revision. Another team's list held 767 upstream commits that its gVisor branch lacks; 243 were later than the pin, and about 80 change a rule that the sentry implements itself |
| Baseline | Each upstream change of a rule that the sentry keeps is read against the sentry's code, and the native kernel's answer of each becomes a line of a census probe. The pin moves to the upstream tree of 2026-11-22: 14,753 cases in 262 binaries, from 14,418 in 251 ([sentry/gates.md](../sentry/gates.md)) |
| Alternatives | The pin left where it was (five test binaries had never built, so no regression had run them: each has a `main` of its own that the generator linked beside the utility's) |
| Cost | A new native baseline of the tests; 74 new cases listed as known failures with their reasons (67 of them of a tenant's overlay mount, which the sentry refuses) |
| Failure | The move found two faults of the test scripts. Natively the cases of one route-netlink test, 32 at a time in one network namespace, raced for the guest's one loopback interface; in one native run the race left it down, and 338 cases, 302 of them of TCP, UDP and ICMP sockets, failed natively and so left that run's gate. Each case of that test now runs in a network namespace of its own. A copy of a tree kept the checkout's file times, so the build tool could take another tree's build in a shared build directory as this tree's |
| Evidence | The comparison of 2026-11-23: eight differences from the kernel fixed first (the sentry before differs in 49 of the probe's 89 lines, after in none), among them a trailing slash after a link (`find link/`), the signals of process 1 of a PID namespace (an init that takes its signals with `sigtimedwait` got none), and ordinary and PI calls on one futex word. The new tests found ten more, all fixed; the gate then passes 13,989 cases natively and in the sentry (evidence `upstream-gvisor-2026-11-23`, `gvisor-pin-2026-11-23`) |
| Qualification | gVisor's full run in the gate |
| Reversal | None. Not taken: AMX (a new revision, about 8 KiB more a thread that uses it; gVisor hides AMX from its applications) |

### SN-38. The performance results of native and of gVisor are a kept baseline that no later run measures again

| Field | Record |
|---|---|
| Problem | A change of the sentry moves neither arm, and the two arms were most of a comparison's time |
| Baseline | A store keeps each case's rounds of native and of gVisor under a key of the kernel, the image, what the bench measures, the guest's size, the rounds and the host. A regression measures the newest sentry alone, also on a later guest kernel. Four short cases run natively in each boot as a calibration, about 12 s. A case that ran every round in a baseline arm and failed stays that arm's answer and is not measured again. A new case has its two arms saved the first time it runs. A run saves only when the host was at most 20 % busy at its start and end. An A/B of two sentry builds stays inside one guest, whose arms run in an order that rotates with the round and runs backwards in odd rounds ([implementation/benchmarks.md](../implementation/benchmarks.md#sentry-performance-comparison)) |
| Alternatives | Every arm in every run (the 119 cases of 2026-11-15 took 119 minutes in three arms and 38 for the sentry alone; the 181 cases of today take about 52 for the sentry alone). An arm of the older sentry in each regression (owner, 2026-11-16: only the newest sentry runs). The failed cases of gVisor measured again each time (owner, 2026-11-17: the kept data stays in use) |
| Cost | The kept arms are of another boot and of revision 20's kernel: one binary spreads by 6 to 9 % between boots on the lab host, so a row a few percent off the baseline is no finding. In one run the boot's own `stat` was 10 % slower natively than the baseline's, and the ratios of the calls of names read high by up to that much |
| Failure | — |
| Evidence | D65 and its amendment of 2026-11-16; the store of 2026-11-16 (181 and 180 cases by 2026-11-24); runs `pf1124a` (revision 29) and `pf1125a` (revision 30), each 181 cases, three rounds, 740 results of 740 in about 52 minutes on a host 0.0 to 0.8 % busy |
| Qualification | The benchmark comparison's report names the baseline, its kernel and the calibration column |
| Reversal | A change of the image, the host, the hypervisor or the rounds changes the key: the owner is asked before such a run |

### SN-39. An accepted cost is not a rule

| Field | Record |
|---|---|
| Problem | An owner's acceptance of one cost reads like a budget. A later change that stays under the same number then claims approval that nobody gave, and a threshold gets built from a sentence |
| Baseline | A cost that the owner accepts is a ceiling for the one case that was measured. It sets no threshold for a later change, and it does not replace a rule that stands. Before a threshold, a budget or a default is built, the earlier decisions of the same trade-off and their data are read, the rule is checked against every workload that the data holds, and the owner chooses from a table of options ([decisions/README.md](README.md#how-a-decision-changes)) |
| Alternatives | A percentage of one layer as the measure (the same absolute cost is a small share of a large object and a large share of a small one) |
| Cost | — |
| Failure | — |
| Evidence | Owner, 2026-11-27, on a threshold built from an accepted "2 %" in another area of the source (a capture's layers); that statement is recorded in no page of issue 508. In this area the same rule shows four times. The owner accepted revision 29 for the code that leaves, and said that the rule of a measured gain stands for a change that adds (D94, SN-31). The owner asked whether about 13 us a process was acceptable without the count of SN-30, and then kept the count (D96). The owner named a gain of 3 % as worth a change of the path calls, and then reviewed each step for safety when the series measured 2.4 to 2.7 % (SN-40). The 0.5 % of one shell's loop was accepted for that change alone (SN-33) |
| Qualification | A proposal that cites an accepted cost names the decision, its date and its measured case |
| Reversal | None |

### SN-40. A hot path of the sentry writes no line that every thread shares

| Field | Record |
|---|---|
| Problem | With four search threads the sentry's code was 22.7 % of the cycles against 18.8 % with one. The extra sat at lines that the threads share: a count of the host, the lock of the process's state, the read lock of the kept file-system types, the count of the table's changes. With `O_ASYNC` on one channel, every worker of a web server met at three locks of the sandbox and no call went to the enter |
| Baseline | The last close of a regular file asks its file system nothing (the guest kernel's close flushes and answers). An open that makes no file reads no umask. An open reads the limit of open files with no lock of the process's state. A file that comes into a free number counts no change of the table. The last close borrows the kernel's host. The number of a real descriptor that an open makes keeps the host through a handle of the opening thread. A call looks for `O_ASYNC` events with no lock, and only a call through a kind of file that a file with the flag has looks at all or leaves the enter ([sentry/costs.md](../sentry/costs.md)) |
| Alternatives | Padding and a thread's copy of the mounts ([Tried and not kept](#tried-and-not-kept)). A lookup of a real directory with no shared count (about 1.5 % of four search threads; the owner did not take it: its risk is in the unmount). Shards of the descriptor table (not taken: the lowest free number that POSIX asks for makes each open and close write one record that the whole table shares) |
| Cost | None measured. The handle first cost each descriptor that no open makes an allocation; the review took that back |
| Failure | The close's answer was wrong in older code that the series kept: see the difficulty "Descriptor numbers" |
| Evidence | D90 (owner, 2026-11-22); D21, whose rule stays and whose cost fell on 2026-11-23. Four search threads 2.7 and 2.4 % less time on two sets of host CPUs (24 and 20 rounds of 24 faster), one thread 0.6 and 0.3 % (evidence `rg-path-calls-2026-11-22`). nginx with kept connections: the two steps of `O_ASYNC` about 20 % more requests a second with 32 connections and 25 % with 1,000, over two A/Bs of one guest, and a third step 1.3 to 1.8 % more; it then serves about 1.6 times fewer requests than natively (258,814 for 161,173 with 32 connections; evidence `server-profile-2026-11-23`) |
| Qualification | A unit test for each step that fails where its rule is taken out; the concurrency group of the benchmarks |
| Reversal | A step that a quiet-host A/B shows to gain nothing |

### SN-41. A defect of correctness is fixed unless it cannot occur

| Field | Record |
|---|---|
| Problem | Reviews gave wrong answers a low weight and recommended to leave them where a fix cost a hot path. A close answered 0 for a flush that failed, in a window that a test of two threads met in 3 to 26 of 20,000 closes |
| Baseline | A defect of correctness has no low weight unless it cannot occur (owner, 2026-11-22). A defect that a review confirms is fixed in the same round, with a test that fails without the fix, and the regressions follow. Where the first fix costs a hot path, another form is sought before the defect is left ([sentry/gates.md](../sentry/gates.md)) |
| Alternatives | Leave the defect and state the limit (refused by the owner for the close). The first fix of the close, which moved the open file out of its allocation (1.1 % more user instructions of a search) |
| Cost | The fix that landed for the close costs nothing that an A/B shows: the user instructions of a search are 0.9994 of the base's with four threads and 0.9981 with one |
| Failure | Three findings of the argument review stay not fixed and seven in part, each with its reason: one needs a request of the switcher that answers what an address space maps; one needs a privilege that the owner does not add |
| Evidence | The review of revision 27 (8 findings, all fixed); the remainders of the argument review fixed on 2026-11-22 and 2026-11-23 (evidence `review-rev27-2026-11-22`, `argument-remainders-2026-11-22`) |
| Qualification | The test that each fix adds |
| Reversal | None |

### SN-42. A timed wait whose end has passed sleeps for the thread's timer slack, as Linux's does

| Field | Record |
|---|---|
| Problem | The comparison of 2026-11-27 showed `nanosleep` of 0 at 0.01 times native: 0.75 us in the sentry for 53 us natively. The sentry ended each timed wait whose end had passed at its first look, with no sleep and no yield. A loop of `nanosleep(0)`, of Python's `time.sleep(0)` or of a JVM's `parkNanos(100)` took a whole CPU, where it takes 6 to 7 % natively, and left a busy thread on the same CPU 51 % of it, where it leaves 90 % |
| Baseline | A wait whose guest kernel call arms a timer with the thread's slack (`nanosleep`, `clock_nanosleep`, a futex wait, `semtimedop`, and `poll`, `ppoll`, `select`, `pselect6`, `rt_sigtimedwait`, `io_getevents` with a timeout that is not zero) sleeps once in the guest kernel for 1 ns when its end passed before any sleep timed the wait and its end plus the slack has not; the guest kernel stretches that sleep by the slack the sentry thread holds, the tenant thread's own. An epoll wait, a message queue, a PI lock and a zero timeout of the other calls keep the plain wait, as their kernel calls arm no slack. A wait whose end has not passed costs one store of a flag more |
| Alternatives | A yield alone, gVisor's form (one pass of its scheduler): gives the CPU up but does not wait the slack that programs such as the LMAX Disruptor count on. A recorded difference with no change. The owner chose Linux's form over both (2026-11-28) |
| Cost | None on a wait whose end has not passed but the flag's store; the three rows of the comparison that measured the old answer now take Linux's time (1.01 times native), and the mean of the group of gVisor's programs moves from 1.63 to 1.80 times native because a row that was 0.01 is now 1.01 |
| Failure | A futex wait takes 10 to 11 % of the CPU and leaves 0.76 to 0.86 of it to a busy thread, against native's 7 % and 0.90: the waiter looks for its wake for up to 3 us before it sleeps, a spin chosen for wakes from another CPU ([architecture.md](../sentry/architecture.md), the futex wait spin) |
| Evidence | Issue 508 D103 and `evidence/sleep-slack-2026-11-28/README.md` (the probe of three arms in one guest: each such row 53 to 56 us and 0.76 to 0.89 of the CPU left; the rows `call_nanosleep_0`, `call_clock_nanosleep_0` and `gv_sleep_0` at 1.01 times native in run `ps1128a`); commit `495e73f230`; the final regression `rg1128a` passes |
| Qualification | A unit test that counts the test host's sleeps: one for a `nanosleep` of 0, an absolute `clock_nanosleep` to now and a futex wait of 0; none for a `ppoll`, an `rt_sigtimedwait` and an `epoll_wait` of 0. It fails on the form before. An end past the slack needs a clock that moves: the probe holds it |
| Reversal | Reverses the sentry's earlier answer at once, which no record had chosen |

## Switcher revisions

The interface revision is the device's `REVISION` answer from revision 14 on (a kernel before it answers `ENOTTY`); the sentry requires
exact equality. Revisions 1 to 13 are named by commits and fuzz acceptances only. Each revision passed its self-tests and a syzkaller
run before the sentry used it. A fix that changes no field and no request keeps the number. The recipes of revisions 27 and 28 were
never published; those of revision 29 were published on 2026-11-23; those of revision 30 are built and drilled, not published.

| Revision | Date | What it added or fixed | Commit |
|---|---|---|---|
| 1 | 2026-11-08 | The imported candidate, hardened: memory requests, kick, vDSO and lifecycle regressions; outside the active series | `8cf76c68a7` |
| 2 | 2026-11-09 | Enters the active patch series; fuzz acceptance of 161 minutes | `a101a29043`, `8144df1f4c` |
| 3 | 2026-11-10 | After the first review: a kick answered with a notification the exit loop cannot consume; an application's UMIP fault sent to the sentry; FSGSBASE required at boot; the guest boots `ia32_emulation=off` | `79b7e76e5e` |
| 4 | 2026-11-10 | A write into an application space passes no `FOLL_FORCE` (keeps the application's protection) | `f715816945` |
| 5 | 2026-11-10 | I/O requests: data moves once (D17) | `6813ba753c` |
| 6 | 2026-11-11 | `ATOMIC`: compare-exchange and `FUTEX_OP` on an application word, for PI futexes, `FUTEX_WAKE_OP` and robust lists | `89f025718d` |
| 7 | 2026-11-12 | The enter and exit write no shared reference counts (calls of many threads share no line) | `de16af0a2e` |
| 8 | 2026-11-12 | `SET_EXE`: a running image refuses writers | `bd451fe0ac` |
| 9 | 2026-11-12 | `HANDLE`: a descriptor of the address space for each thread (D24) | `8bc1b48eee` |
| 10 | 2026-11-12 | Reads of application pages without the mm's lock | `eb5597fa13` |
| 11 | 2026-11-12 | `PATH_STATX`: a path's stat installs no descriptor (D29) | `3f066a68a6` |
| 12 | 2026-11-13 | A new space's vDSO placed off the sentry's code (revision 11 failed 8 of 440,000 creates) | `345f49f8ce` |
| 13 | 2026-11-13 | The call-path batch: frame copy by fields, the shared page and the enter through it, copies at the switch, carried calls, answered calls, one forced-signal hook (D40, D42, D43) | `b69a163406` and following |
| 14 | 2026-11-13 | The signal frame's FPU part carried by the enter (D46); the `REVISION` request | `0a35cdb592` |
| 15 | 2026-11-14 | Requests through the page by call number (D51) | `85f05b7295` |
| 16 | 2026-11-14 | Open with `statx` in one request (D52) | `e5ce49da3f` |
| 17 | 2026-11-14 | The FPU swap leaves the sentry's own state out (D53, reversing D27) | `c1109174eb` |
| 18 | 2026-11-15 | The GS base left to the sentry (D54); `lseek`, `fstat`, `getrandom` and `mincore` carried (D56, D58) | `161c385cad` |
| 19 | 2026-11-15 | `access` and `readlink` take one request each (D59) | `f7c1660e87` |
| 20 | 2026-11-15 | `PATH_LISTXATTR`; `getdents64` carried (D71) | `2a8a7b2c2e` |
| 21 | 2026-11-16 | The file table answering `read`, `pread64`, `lseek` and `fstat` (D75); before it, under revision 20's number, the 64-byte FPU save alignment check (from revision 14 to 20 an unaligned area made a soft lockup) | `dc340a63b1`, `141a2ca78f` |
| 22 | 2026-11-16 | A clear of the file table puts only what its erase returned (a double put the revision-21 fuzz found) | `c99d224807` |
| 23 | 2026-11-16 | The call number bounded against speculation; a kick lands during an enter's call; 32-bit entries and zero-copy refused (D76) | `42a1a4fa64` |
| 24 | 2026-11-16 | The result count bounded against speculation; in the sentry, a kick that never gives up, the bounding set dropped before the change of user, and a step that cannot fail stopping the sentry | `0e3ec73ba8` |
| 25 | 2026-11-17 | The placeholder: a call that meets a closed number is not run (D78, SN-16). Under the same number (2026-11-18): an enter, a page request and an answered call run no entry work and no exit work of a system call, so a tracer of a sentry thread sees only its own system calls | `5f168b18d1`, `b09b5b508a` |
| 26 | 2026-11-20 | A table of sinks that answers a `write` to the sentry's `/dev/null`; counts of the answered reads and writes for `/proc/<pid>/io`; `TASK_STATE`, which answers how a thread sleeps (D87, SN-27). Under the same number: the hook runs below the kernel stack's random offset, both tables refuse a number at or past `nr_open` and reschedule during a clear, a thread that dies on an adopted mm gives the sentry's mm back, and the lockless walk builds only with RCU frees of page tables (2026-11-20); a thread that dies in an enter that swapped the FPU early gives the sentry its FPU state back (2026-11-21) | `39cae7b8fa`, `2c2099ab33`, `6a4647dc06` |
| 27 | 2026-11-22 | `call_least`: an enter passes the application no count of its call below the least that the sentry names, so a blocking write of one range to a socket runs at the enter as a send that does not block (D89, SN-29) | `eeee45a459` |
| 28 | 2026-11-22 | A file answer that `-EINTR` ends exits to the sentry; `STAT` answers the resident pages of an address space by kind and the bytes of its page tables; the path access request asks the security modules (D92). Under the same number, after the review of the code that a tenant reaches (2026-11-23, D93): an answered read counts once for the task, a stream gets no position, an exit gives a restartable sequences area its notice, and the check of a map request walks the sentry's mappings under RCU first (a map and an unmap from eight address spaces at once 10 % less time) | `6d341740d3`, `2b5f8cc013` |
| 29 | 2026-11-23 | The enter by `ioctl` is gone: the request, its pending state, its hook after each system call's handler and its swap of the GS base leave the patch; the request's number answers `ENOTTY` (D94, SN-31) | `f6d6004a97` |
| 30 | 2026-11-25 | Pages of numbers that the sentry writes with no request replace the table of files, the table of sinks and their three requests, which answer `ENOTTY`; a regular file is answered from its open (D96, SN-30). The fuzz's executor gains a pseudo-call that names a number slot | `9fcc7e10f9`, `c51b5ad937` |

**Two gaps of the patch at revision 30 that the design closes.** Both were found by the developer reading of 2026-11-28 and checked
in the patch at `495e73f230`.

1. The allocation of the application's FPU buffer (`aspace_fpu_alloc` in `arch/x86/kernel/fpu/aspace.c`) sets the sizes, the
feature masks and `xfd` by hand and then calls `fpstate_init_user`: the steps of the kernel's static `__fpstate_reset`, as
`fpu_alloc_guest_fpstate` makes them. It carries no `Repeats upstream:` line, so the patch's 22 lines name 33 functions and a tag
move compares none of this setup. The design gives it its line: 23 lines and 35 names
([sentry/switcher-kernel.md](../sentry/switcher-kernel.md#repeated-upstream-functions)).

2. The self-test `hardening` expects `SIGSEGV` with trap 13 for its two `sysenter` cases (3 and 12) on every CPU, which holds on an
Intel CPU only: in 64-bit mode an AMD CPU raises an invalid opcode (`SIGILL`, trap 6). The test reads no vendor, and no AMD guest
ran it. The design's case reads the vendor from `cpuid` and expects the vendor's answer
([sentry/switcher-kernel.md](../sentry/switcher-kernel.md#tests)). The AMD answer comes from the vendor's manual, not from a run.

## Tried and not kept

Each row was built, prototyped or analysed, and is not part of the design. A row that was measured names its numbers.

| Idea | What was measured or found | Outcome |
|---|---|---|
| An idle sentry gives its freed pages back: the last waiting thread stays ten seconds, the allocator's decay time, then asks every arena to release (D95) | An idle sentry held 1.7 MiB over its floor after a burst, flat for two minutes; the release gave back 1.2 to 1.5 MiB, a quarter to a third of its anonymous memory, at one thread for ten seconds more at each change to idle and about 400 page faults at the next burst | Built and reversed the same day (2026-11-23) by the owner: the memory is small. An allocator background thread was never an option (a sentry with a second thread does not start), nor a release at every free (it costs the hot paths) |
| The lock of a view's table of mounts on cache lines of its own | Put in, taken out, put back and taken out again in one day. Two A/Bs of 24 rounds, with the padding against without it: four search threads took 1.008 and 1.002 of the time, faster in 10 of 24 rounds each, and the same user instructions (1.0000 and 0.9997) | Not kept. The owner amended the padding rule first: a field of one structure may take padding only where a measurement shows the gain |
| The names of links below the root on cache lines of their own | A/B 1.001. A profile had blamed the allocator's neighbours of those words; another step had already taken the miss away | Not kept |
| A thread's copy of the view's visible mounts, for a lookup with no lock | Three unit tests failed: a copy that a thread keeps holds the mounts and their roots past their unmount, so a tmpfs stays mounted and a detached tree does not end | Not committed. Its safe form (a lookup of a real directory with no shared count) is about 1.5 % of four search threads, and the owner did not take it |
| Shards of a process's descriptor table | The table's functions are 2.6 to 3.1 % of the cycles of four search threads, the waits for its lock about 0.5 %. The lowest free number makes each open and close write one record that the whole table shares; shards add a second shared structure and a new proof for `fork`, `dup2`, `close_range` and exec | Not taken (owner, 2026-11-22) |
| A thread's descriptor cache that holds a strong reference | About 3 % of a messaging workload with 400 threads | Not recommended: a cache that keeps a reference past a close keeps the file open, so a pipe's end of file, a lock and an unmount wait for it |
| A file entered into the table of files at its open by two requests | `rg` with one thread 8 % faster, `tar` 6 %; `rg` with 16 threads 11 % slower, an open with its close 29 % slower | Not taken in this form; built as the pages of numbers (SN-30) |
| The table's three requests through the calling thread's page | Dropped on 2026-11-21, proposed again on 2026-11-23 without that record and on a wrong premise (a file entered at its 8th call, so searches make almost none of these requests). Measured before it went: user instructions 1.0003, 1.0013 and 1.0000 of the base's, time 1.007, 1.001 and 0.997 | No gain, twice. The requests are gone since revision 30 |
| A slot written with a barrier, with a read of a shared count under the table's lock | `rg` with 16 threads 6 % slower while it spent 8 % fewer cycles: the threads waited at a count that lies beside a lock that every thread writes | Replaced by a plain store with no such read, which gains 11 % in the same case |
| A real directory in the switcher's answers (`getdents64`, `fstat`, `lseek`) | Design goal: 4 to 7 % of a walk of a local ext4, about 1 to 3 % on NFS and FUSE. Its small form (stat and seek alone) costs two requests a directory, about what `find` saves | Not now (owner, 2026-11-21) |
| The stat of one name below a real directory answered by the switcher | Design goal: about 25 % of two walk workloads | Not recommended, not taken (2026-11-21): the guest kernel would resolve a name that the tenant gives with no check of the sentry, and one rule of the view that the switcher misses answers what the view hides |
| A kept answer of `readlink` under a guest-kernel count of name changes | A build asks `readlink` 895,595 times for 1,531 paths, 99.7 % of them for a name that is no link or is not there. A lab variant that never drops an answer bounds the gain: a `readlink` 794 ns for 1,321, the build 1.4 to 1.6 % faster. One count holds 88.3 % of a build's calls for a bound of 89.3 % | Not recommended (2026-11-27). One count at the kernel's hooks is not exact, because the hooks stand after the change; an exact form needs two counts at two layers, a list of file systems and answers kept by a thread; a change that passes no hook is a wrong answer that nothing reports, and the reading comes back with each kernel update |
| A `getxattr` by path served through the list of names | 2.9 us past native, 8.7 times native today | Left out: it would answer `ENODATA` where Linux answers `EACCES` or `EOPNOTSUPP`. A path request of the switcher is taken up for the next revision, not designed |
| Four small costs of the switcher's hot path, 6 to 25 instructions each | A kernel without them shows no gain outside the spread of the guests | Not built (2026-11-23) |
| A mask of the calls of an enter, named by the sentry at its attach | The sentry leaves each of the enter's 13 calls to its enter, so its mask would name them all | Closed, not done |
| An audit record of the opens that page requests make | A page request runs none of a system call's entry work, so the record would leave with the thread's next audited call | Closed, not done |
| The old address space ended on the exec's path, or by a thread of its own | SN-33: 6.1 % and 10.0 % of a shell's loop on the path; with a thread, four loops at once 9.4 % slower | Not built |
| A sweep that keeps each entry until its own time | The timer expired once for each exec: a shell loop of four jobs 1.041, of 16 jobs 1.016 | Built first, replaced the same day |
| A check of a thread's end around each enter | 12 user instructions more a call | Replaced by a check at the clear of the thread's interrupt, which only a kicked thread reaches: 3 user instructions a round trip in all. The move made the defect of high weight of SN-27 |
| Linux's rule for the input of `sendfile` | The sentry's copy from a socket or a terminal into a pipe lost the bytes that a short pipe did not take | Kept as Linux's on 2026-11-19, reversed the same day to gVisor's rule |
| A tenant with no root whose sentry keeps `CAP_SETUID` and `CAP_SETGID` | A reading: the two alone let a taken sentry wear the owner of any file | Not built (SN-23) |
| A switcher revision for the four small items that the reviews left to the patch alone (a mask of the enter's calls, the security modules' stat hook on a path request, the audit of an open request, the counts of an address space by kind) | The first three give nothing in a guest of the node today, and the counts are a feature of tools such as `top`; a revision costs its self-tests, a fuzz run, two recipes and a final regression | Recommended against; revision 28 was then built for a defect that a FUSE volume in a container can meet, and carried the stat hook and the counts; the mask and the audit closed, not done |
| The epoll's table as a hash map | 2026-11-16: one thread 2.6 % faster, four threads 2.1 % slower in each of five rounds: not taken | Taken on 2026-11-24 in another form: a wait writes each event once from a hash map, and a wait of 1,024 events takes 0.765 of its time |
| AMX state for tenants | A new revision, about 8 KiB more a thread that uses it, and the rules of a signal frame that grows | Not proposed: the three request codes answer `EINVAL`, and a library falls back to AVX-512 |

## Open decisions

| Item | State at revision 30 (2026-11-27) |
|---|---|
| The end of a process: an address space outlives it by a moment | Settled by the owner on 2026-11-30 as sandbox-lab's behavior: not built. The fix would move the teardown onto the path where Linux has it and cost a shell's loop 3.5 to 3.8 % (SN-33) |
| A path request of the switcher for one extended attribute | Taken up by the owner on 2026-11-27, not designed, not built: it goes with the next change of the patch |
| The recipes of revision 30 | Built and drilled on both backends, not published |
| What a plain Kubernetes node needs to run the OCI runtime | Open ([decisions/open-questions.md](open-questions.md)). The owner decided on 2026-11-17 that no sentry guest runs Kubernetes or containerd; the node's kernel, the binaries on the node, the RuntimeClass and the boundary (no VM stands between such a pod and the node's kernel) are not designed |
| A guest of more than one tenant | The mapping is built (SN-20). Not designed: a tree, a disk and a network namespace for each tenant, and the agent's own links to each |
| The user namespace as the default | Off by default (owner, 2026-11-17 and 2026-11-18) |
| The broker in a mount namespace that the tenant's user namespace owns | Proposed; needs a prototype: the order of the start changes |
| The settle commands of a startup build for a tenant with no root | Open: the node could run them as the start's user |
| A kill held by a lock of a page request or of an answered read, with a stopped NFS or FUSE server | A drill is owed; two review items stay closed until it shows a kill held |
| The switcher's own branch barrier at an exit only | Proposed, not built |
| A request of the switcher that answers what an address space maps | Needed for the last part of one `mremap` finding; not designed |
| A review of the patch by a person | Owed. The review of 2026-11-23 names the smallest range that changes the statement: about 600 lines that a tenant reaches |
| A quiet-host A/B of the mapping through the spare space (SN-33) | Owed: the readings on a loaded host disagree in sign |
| A quiet-host A/B of the memory-record changes of 2026-11-22 | Owed: by a reading they run only where a call failed |
| A kept answer of `readlink` under a guest-kernel count of name changes | The owner's choice; analysed and not recommended on 2026-11-27, not designed ([Tried and not kept](#tried-and-not-kept)) |
| systemd as process 1 of a tenant PID namespace (D32) | Proposed, mostly not built, never booted; last of the open work |
| A path cache; a tenant-class policy (Q1); aarch64 (Q5) | Not decided; not designed |
| The direct switch (D34) | Deferred until the calls still miss the goal; the generic path is inside its goal since revision 29 |
| AgentRun's deviations from the sentry's behavior | Of D-27 to D-42 in [decisions/register.md](register.md#deviations-from-sandbox-lab), D-35 stands narrowed (the agent waits until no process of the old sentry's group is left before it reports 137 and starts the next) and D-25, D-26 stand outside this area; the rest are withdrawn. The source's own review of 2026-11-17 fixed the defect behind each of them (`b09b5b508a`), D81 and D82 superseded D-28, and D-30 was withdrawn as wrong: where every thread calls `exit`, Linux and the source give the code of the last thread to begin its end. D-17 stands narrowed to four checks of the gate, and D-43 is new: the design's syzkaller run is stricter than the source's |

## Difficulties

| Problem | Why it is hard | What went wrong in sandbox-lab | The answer | Test | Residual risk |
|---|---|---|---|---|---|
| The round-trip cost | Two kernel entries and two CR3 writes are inherent (at revision 17 the CR3 writes were 23.4 % and the entries 15 % of a 626 ns call); every gain adds kernel code that runs with tenant arguments; only a shared nested host existed | Futex ping-pong moved +15 % and -38 % between runs; an allocation-free walk cost 460 to 550 more instructions; a first file-table prototype lost 18 % on parallel search and returned stale answers (a sort of 2 million lines wrote 702,514); a removal that was expected to gain nothing gained 22 ns, and a build's layout alone moved a path that runs no switcher code | Stages that each land with a measured gain (SN-5); A/B in turns in one guest against a saved baseline, with a control build for the layout | The benchmark groups against the saved baseline | Round-trip-bound calls stay about 7 times native, timed waits 7 to 8.7 times, directory walks 2.5 to 3.3 times at revision 24 (M-111); at revision 30 a null call 6.9 times, `stat` 3.70, an open with its close 4.59 and a walk with a stat 3.23 (run `pf1125a`). Tail latency: nginx's 99th percentile 11.2 ms against 7.8 ms natively at revision 29 |
| Descriptor numbers across the dispatch-to-enter gap | One guest descriptor table serves every tenant process | A close and reopen between dispatch and enter sent a read to another user's file (found by reading); a close of a shared copy made no flush (a host read missed bytes 2 s after a close); the file table's clear put a file twice (a use after free, revision 21); the rest of a partly sent write looked its number up again and went to another file after a `dup2` (revision 27); a close decided "last holder" in two steps and answered 0 for a failed flush | Hold the number and retire it with the switcher's placeholder (an `O_PATH` duplicate before revision 25, SN-16); flush by duplicate-and-close; a clear puts only what its erase returned; a number slot cleared before its number changes, by the table's type (SN-30); the rest of a write only to the file that the thread still holds; a close that decides in one step | The descriptor probes of the census; the switcher's race self-tests; the model test of the number slots | None known for the placeholder race since revision 25. A change of a number that skips the clearing of its slot would answer from another regular file of the sandbox |
| The rules of a mount, by every way to name a file | A rule that the sentry keeps beside the guest kernel needs a check at each way to reach the file, and a missing check is silent | A rename between two view mounts carried a file out of a `noexec` mount; a relative link bypassed a read-only bind for ten calls; a Unix socket's name went below a read-only bind; `linkat` of a descriptor left a read-only bind. No test saw any of them | The guest kernel holds the flags on a mount of its own for each view mount, and follows no link of the view (SN-22) | The matrix of about 6,000 cases against native Linux, and the script that holds each call of the dispatch table to a row or a reason | Four differences by design; a bind of one file and a mount bound while the sentry runs stay the sentry's records |
| A thread asleep where a kick cannot reach | The sentry delivers `SIGKILL` itself, as a kick, and a kick wakes no sleep that only a fatal signal ends | A killed process stayed until its NFS server answered. The fix's first form let a claimed thread carry out the exit it had left with, so a rename ran after the process's end | The task-state request, the claim in two looks, and the end made by another sentry thread (SN-27); a thread reads its end before it serves any exit | The NAS probe with a stopped server, at a kill, an exit and an exec | A thread asleep in a call of the sentry's own keeps its process; a sharer by `CLONE_VM` without `vfork` is still claimed |
| Memory pressure | The kernel's OOM killer sees one process; the sentry's own code is page cache that some cgroup is charged for | The watch refaulted its own code at the limit and the kernel ended the sentry first; a `MAP_POPULATE` fill under the map's lock blocked the watch; the churn counted every first read of an uncached page | The launcher reads the binary ahead before the sentry's cgroup holds it; fills go 16 MiB a request after the lock; refaults only (SN-24) | The OCI memory drill of four cases | The kernel still ends the whole sentry where the watch falls behind |
| The life of an address space | A mapping holds its file, so an old address space that a thread keeps holds memory and locks; the teardown is costly on the exec's path | A child of `fork` held 601 MiB for 300; under `nice` the fix did nothing, because the thread's own page mapping held the old address space; the first sweep woke at each exec's time | Three release events, a sweep on an existing thread, the spare space for the thread's pages (SN-33) | The exec probe; the sweep's unit tests | 10 ms at most for a program that never waits; the end of a process |
| Lines and locks that every thread of the sentry shares | One sentry serves every process of the sandbox, so a per-process step on a sentry-wide lock is a per-sandbox cost, and one thread shows none of it | An entry at the open under the table's lock made 16 search threads 11 % slower; one mapping a process on the sentry's own address space cost a shell loop of 16 jobs 10 %; a table growth waited 15 of a start's 19.6 ms; `O_ASYNC` made every worker meet at three locks | Count before the pages are taken; room in the table before the second thread; no shared written line on a hot path (SN-30, SN-32, SN-40) | The concurrency, oversubscribe and start groups; every screen runs many threads and the fork and shell cases, not only a search | Paddings measured nothing: a profile's share is no proof of a gain |
| Concurrency, locks and lifecycle | Unit tests run one thread; race windows last microseconds; hangs appear at 14 to 24 parallel guests | A deadlock of `mlock` against a status read hung 4 of 24, then 9 of 24 fuzz guests; a timer against the watcher tick stopped Go's profiler in 7 of 32 guests; ten lock cycles in all; the exit order needed three fixes (memory, then descriptors, then notify the parent); exec with threads killed its own caller; a signal action read twice jumped to address 1 | The seven lock rules and the lock-order record ([sentry/architecture.md](../sentry/architecture.md#locks)); the kernel's exit order; the action read once | Exit, descriptor, soak, timer-churn and futex-stress probes; the long fuzz on 16 guests; the lock-order part of the gate (57 orders between 48 classes at revision 25, 66 between 51 at revision 30, no cycle) | Two lock findings open; one ordering rule (ancestor first) not checked mechanically |
| Kernel correctness and security of the switcher | Every hook runs with tenant registers and arguments; the FPU state has many owners | An unaligned XSAVE area made a 26 s soft lockup, present from revision 14 to 20; a double put in the file table (revision 21); a fuzz harness 8 bytes off missed the FPU-frame code for a whole run; a vDSO placement failed creates 8 times in 440,000; a lost kick could miss `SIGKILL`; Spectre v1 shapes in the call tables; the rseq area written in the application's mm; the hook returned before the kernel chose its stack offset; a table took any number up to `INT_MAX` and cleared with no point to reschedule; an answered read counted twice for the task and passed a stream a position | Revisions 21 to 30 ([sentry/switcher-kernel.md](../sentry/switcher-kernel.md)); the fuzz rule that a run reaches every changed function; a build assertion that page-table frees wait for the lockless walk | 13 self-tests on KASAN and lockdep; syzkaller by its coverage rule; one KCSAN run | No person's review; two closed items (a kill held by a lock of a page request or of an answered read) wait for a drill with a stopped NFS or FUSE server; FRED, split-lock detection in a guest and a machine check in an application not read against a run; BHI and Retbleed CPUs not measured |
| FPU state | `TIF_NEED_FPU_LOAD`, XFD reallocation, supervisor states and the x87 control word interact | A change was declined (D27), later reversed (D53); the unaligned save loop above survived seven revisions; a thread that died in an enter that swapped the FPU early kept the application's state, and its exit then freed the live state | The C-ABI swap with only MXCSR and the control word kept; the 64-byte alignment check; the buffer pointer read after the save; the early swap marked and swapped back at the thread's death | FPU self-tests (four concurrent threads, AMX) | Hardware with new XSAVE features |
| Compatibility | Runtimes exercise thousands of corners | 144 single gVisor cases and 24 whole binaries stay listed as known failures at revision 30, mostly by decision (POSIX ACLs, mount propagation, a tenant's overlay mount), and 143 cases of the runtime suites (130 of Python's); a cgroup2 line ID made bubblewrap allocate about 8 GiB, hidden because the census guest mounted no cgroup2; `/proc` inode 1 everywhere looped `find`; Java attach through `/proc/<pid>/root` caused 61 of 69 Java failures; non-UTF-8 paths answered `EINVAL`; `open("link/")` answered `ENOTDIR`, which `find link/` meets; an init that takes its signals with `sigtimedwait` got none | Per-node `/proc` identities; the odd mount ID; the lossless escape; private mounts with `MS_SHARED` refused; upstream gVisor's changes read against the sentry (SN-37) | gVisor at 99.0 % of native-passing cases at revision 25, 13,989 cases passing both ways of 14,753 after the pin's move; the five runtime suites (0, 1, 1, 1, 1 regressions over 87,142 tests at revision 17) | systemd in a sentry is designed only |
| Argument checks, and fixes that make defects | About 330 calls, each with Linux's order of checks; a reader of another kernel version reports rules that the guest kernel does not have | 142 findings in one review. The fixes then made or left 17 defects and one hot-path cost. Readers who had only Linux 6.8: a fix took 6.8's rule of `MNT_FORCE`, where the guest kernel 6.18 asks another, and a reader reported a refusal of `read` past the user address limit as stricter than Linux, which 6.18 refuses the same way. A copied `sendfile` lost bytes under a rule kept for compatibility | The rule of SN-35; a review of the fixes by readers who get the diff and no conclusion; the guest kernel's own version as the reference; probes over readers | The ten argument probes, natively, in the sentry and once in gVisor | Seven findings fixed in part, three not fixed |
| Measurement | No hardware node; a nested shared host | A native baseline taken on a loaded host failed 566 cases against 431; a git-over-HTTPS workload flaked in 5 of 12 censuses; 6 of 14 final regressions failed for a cause outside the change, and one record named the wrong cause for a guest that another session had stopped; gVisor's native baseline kept 1,700 more failures after three test binaries left the guest's local port range narrowed | Save native and gVisor from a quiet host; rerun only the sentry; note host load; a round more for a network workload, a soak for a changed probe, a rerun of one part, the signal named (SN-13, SN-38) | The gate's own tests | Every figure an upper bound; a soak of 30 rounds meets a failure of one run in 24 with a chance of 72 % |
| The OCI runtime | Each container is a sentry with its own lifetime | A spawn waited for its own lock; the first `Metrics` killed the sentry by `SIGSYS`; a killed create leaked mounts, a cgroup and a live sentry; a kill hung on a frozen container; a bind below a link of the root failed the create with a link loop, so a pod with a service account on an image whose `/var/run` names `/run` did not start; a `kill` waited with no bound for a `create` that waited for its sentry | One sentry a container; cleanup of every partial create; each place resolved through the root's links; a `kill` ends the sentry that the record names | The OCI drills | The node drill is not in CI; the systemd driver is not built; the option of a tenant with no root is not passed |

## What a re-implementation would most likely get wrong

1. Treating FPU state lightly: an unaligned save area, the buffer pointer read before the save, a fuzz harness that never reaches the FPU code.

2. Treating a descriptor number as stable between dispatch and enter, with one host table for every tenant.

3. Assuming Landlock bounds the sentry: copy the mounts into an empty sealed root and close unnamed descriptors.

4. Dropping capabilities after the change of user, ignoring errors: drop the bounding set first and fail closed.

5. Leaving 32-bit entries reachable: they bypass the hook.

6. Answering more futex work in the kernel: contended mutexes got slower, and the waiter count must be raised before the compare with a full barrier.

7. Placing mappings where it is convenient instead of where the kernel would: huge pages and sanitizers depend on it.

8. Getting the exit order wrong: memory, then descriptors, then notify the parent.

9. Answering success for something not done.

10. Trusting one test suite: gate on gVisor, the census with two fuzzes, five runtimes and the lock order.

11. Measuring A/B across boots or on a loaded host.

12. Leaving mitigations implicit: under `mitigations=off` the switcher's barriers do nothing.

13. Running a pod in one sentry: memory cgroups, OOM and statistics break.

14. Missing `restart_syscall` in the sentry's filter (a stop killed the sentry) and kicks during a carried call (a `SIGKILL` could be missed).

15. Keeping a mount's flags as the sentry's own records. Each way to name a file needs its own check, and one is always missing. Give each view mount a guest-kernel mount, and compare a matrix of rules and ways with native Linux before any other test.

16. Letting the guest kernel follow a link of the view in a one-step lookup. The link leaves the mount that the sentry checked. Refuse links in the scoped lookup and resolve them in the sentry's walk.

17. Narrowing the sentry by dropping the file capabilities and keeping the two set-ID ones. The two alone reach every file. A tenant with no root needs a sentry with no capability at all, and one user.

18. Giving the waiting parent no capability. The kernel sends the parent-death signal with the dying parent's rights; without `CAP_KILL` a kill of the parent leaves the sentry running.

19. Treating a kick as a kill. A thread that waits for a network file server sleeps where only a fatal signal wakes it. Ask the kernel how the thread sleeps, and make its end on another thread.

20. Letting a thread that another thread ended serve the exit that it comes back with. It reads its end first, before any exit.

21. Leaving the sentry's code in the container's memory charge. Reclaim takes it at the limit, and the watch that must act there stalls on its own page faults.

22. Counting every major fault as a churn: a one-pass read through a mapping then ends a process. Count refaults of file pages only.

23. Keying a cache of file-system types by device number. A new superblock takes the number after an unmount, and a network file then misses its flush at a close.

24. Looking a descriptor number up again in the middle of one call. After an enter sent a part of a write, the rest goes only to the file that the thread still holds.

25. Deciding "the last holder" of a file in two steps. Another thread takes the file in between, the real close runs there, and the closer answers 0 for a failed flush.

26. Copying `sendfile` or `splice` from an input that gives no byte back (a socket, a terminal) into a pipe that may be short. The bytes are lost. Take a regular file alone as an input.

27. Reading the kernel's rules from another version than the guest's. A fix took Linux 6.8's rule of `MNT_FORCE`, which 6.18 changed, and a reported strictness of `read` was 6.18's own rule.

28. Believing a fix round. Review the fixes themselves: 17 new defects and one hot-path cost came with 129 fixes.

29. Adding a step for each process on a lock that the whole sentry shares. One mapping a process on the sentry's own address space cost 10 % of a shell loop of 16 jobs. Measure with many threads and with the fork and shell cases.

30. Sharing one descriptor table among threads without room. The guest kernel waits an RCU grace period at each growth: 15 ms of a 19.6 ms start. Take the room while the sentry has one thread, and after its last fork: a fork sizes the child's table by its open descriptors, so a room taken before it does nothing.

31. Keeping an exec's old address space for the thread's life to save a teardown. A fork's child then holds its parent's pages, and a mapped file keeps its lock. Any mapping that names the old address space, such as the thread's own shared pages, undoes the release.

32. Arming one timer entry for each exec. The sweeping thread then wakes at the rate of the execs. Drop the entries that let go by themselves and keep a gap between sweeps.

33. Trusting a race probe that was never shown a mutant. The first probe of the number slots passed the mutant that it was written for. Remove the rule, see the probe fail, then trust it.

34. Taking an optimization that changes one errno. A `getxattr` through the list of names answers `ENODATA` where Linux answers `EACCES`. Leave it out and find the form that keeps the answer.

35. Padding by a profile's share. Two paddings measured nothing in A/Bs; one profile blamed the wrong neighbour.

36. Expecting no gain and skipping the measurement. The removal of the enter by `ioctl` gained 22 ns; a build's layout moved a path that runs no changed code, and only a control build told the two apart.

37. Proposing again what was dropped. Search the record of dropped proposals and their numbers before an analysis.

38. Reading an accepted cost as a budget (SN-39).

39. Letting the regression fail for the network. A registry that is slow for minutes, a probe that races natively, a guest that another session stops: each cost a second run of 42 to 55 minutes until the gate named them.

40. Building test binaries without checking that each built. Five of gVisor's test binaries never linked, and no run had missed them.

41. Sharing a build directory between copies of a tree that keep the checkout's file times. The build tool takes another tree's output as current.

42. Making a start's option in two places. The OCI runtime did not pass the branch-barrier option where the guest asked for it; one table must make both.

43. Arming the timer slack where Linux arms none (SN-42): an epoll wait, a message queue, a PI lock, or a zero timeout of `poll`, `select`, `rt_sigtimedwait` or `io_getevents` answers at its first look, with no sleep. And sleeping the slack a second time: a wait whose sleep had time left was timed by that sleep, so its next look past the end is the timeout.

## Effort indicators

| Indicator | Value |
|---|---|
| Commits on the sentry crates, the switcher's bindings and the patch, 2026-11-08 to 2026-11-17 | 236 (114 fixes, 70 features, 33 performance) |
| Commits on the sentry crates and the patch after that, to 2026-11-27 | 95 commits reachable from the source's head that touch these paths: 45 fixes, 29 performance, 12 features, 5 tests, 2 documentation, 2 style; 41,977 lines added and 10,115 removed in the sentry crates, 1,852 added and 566 removed in the patch and its README |
| Switcher revisions | 30 in 18 days ([Switcher revisions](#switcher-revisions)) |
| The sentry crates at revision 30, lines of Rust source with their tests | 129,925 in 189 files: the kernel crate 98,594, the binary 16,537, the OCI runtime 8,010, the control channel 4,445, the shared memory rule 832, the switcher's bindings 801, the fuzzer 706. Test files hold 44,971 of the lines |
| Unit tests of the sentry crates | 1,510 test functions (1,249 in the kernel crate) |
| The switcher patch at revision 30 | 12,063 lines of patch: 48 added lines in 15 upstream files, 4,460 lines in 8 new kernel files, 7,005 lines in 20 files of self-tests and fuzz descriptions |
| The gate at revision 30 | gVisor's 14,753 cases in 262 binaries; a census of 97 workloads with two fuzz runs; a census of a tenant with no root (68 workloads); five runtime suites with 87,142 tests (Java 7,137, Go 12,028, Node.js 3,964, PHP 21,872, Python 42,141); 66 lock orders between 51 classes; five drills of the agent |
| Owner decisions | D1 to D103; three reversed (D27 by D53, D45, and D95 on the day it was built), two not taken (D41, D55), one taken over by a record (D39 by DR-465), one proposed and mostly not built (D32, systemd) |
| Reviews by models after revision 25 | The rules review (9 defects, then a list of 26 and 7 more of the same classes); the review of the mount rules (18); the third security review; the argument review (142 findings); the review of its fixes (17 and one cost, then 3); the review of revision 26 and its sentry parts (28); of revision 27 (8); of the patch at revision 28 (3 of low weight) |
| Fix-after-fix chains | vDSO placement (4 commits); the FPU (from revision 2 to the alignment fix, and the early swap at revision 26); the kick (revisions 3, 23, 24, then the claim of a sleeping thread); the exit order (3); the bounding set (2); the padding of the view's lock (4 commits in one day); the old address space (the release, then the spare mapping) |
| Readers' estimate of the sentry for a team that never saw sandbox-lab | 80 to 150 engineer-months (an estimate, not a measurement; [validation/developer-review.md](../validation/developer-review.md)) |
