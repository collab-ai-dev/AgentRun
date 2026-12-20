---
name: aspace-fuzz
description: Run upstream syzkaller against the address space switcher of upstream/patches/linux/0002-add-the-address-space-switcher.patch on a KASAN and KCOV kernel, decide whether the run is effective, watch it, handle crashes and record the verdict. Use for each switcher revision before its recipes are published.
argument-hint: "[work-dir=DIR] [kernel-dir=DIR] [hours=2] [vms=1] [reproduce=no]"
---

# syzkaller on the switcher

The run's rules (kernel, guests, enabled calls, when a run is effective, when it stops, its verdict) are designed
in `docs/sentry/gates.md` ("The fuzzers", syzkaller on the switcher's interface) and `docs/sentry/switcher-kernel.md`
("Tests"); where they differ from this skill, the design wins.

syzkaller is pinned at `5cecaf1f6fc71be2d4f1998a5356a17869ac766e`. The harness is part of the switcher patch, under
`tools/testing/selftests/aspace/syzkaller/` of the kernel tree:

| File | What it is |
|---|---|
| `0001-sys-linux-describe-the-address-space-switcher.patch` | The integration patch for the pinned syzkaller: the description and its constants under `sys/linux/`, the executor helper in `executor/common_linux.h`, the pseudo-calls in `pkg/vminfo/linux_syscalls.go` |
| `aspace_amd64.txt`, `aspace_amd64.txt.const` | The description of the device and its constants |
| `executor_aspace.h` | The executor helper: `syz_aspace_prepare`, `syz_aspace_page_enter`, `syz_aspace_page_request`, `syz_aspace_number` |
| `aspace.cfg` | The manager's configuration (http `127.0.0.1:56741`, `procs` 2, `sandbox` none, `reproduce` false, `count` 1), with the placeholders `WORKDIR`, `KERNEL_BUILD`, `IMAGE`, `SSHKEY`, `SYZKALLER` |
| `seeds/*.syz` | The seeds (`enter.syz`, `file-answer.syz`, step 4) |

Scope: only a run on the revision that lands counts as that revision's fuzz acceptance. A fuzz run needs no quiet
host, and its execution rate is never quoted as performance. Never print an SSH identity or another private value of
the host into a record or a reply.

Arguments:

| Argument | Default | Meaning |
|---|---|---|
| `work-dir` | required | Holds syzkaller's source and export, the guest image, the key, the manager's workdir, its logs and the record |
| `kernel-dir` | required | The kernel tree, at the recipe's base commit with the switcher patch applied, built with the fuzz configuration |
| `hours` | 2 | The least length of the run |
| `vms` | 1 | Guests (`vm.count`); each has 4 vCPUs and 4 GiB |
| `reproduce` | no | Let the manager reproduce crashes during the run |

```sh
W=/srv/aspace-fuzz K=/srv/linux-fuzz HOURS=2 VMS=1 REPRODUCE=false
SYZ_PIN=5cecaf1f6fc71be2d4f1998a5356a17869ac766e
SYZ_SRC=$W/syzkaller-src           # a git tree holding the pinned commit alone
BUSYBOX=/bin/busybox               # a static busybox
PATCH=$REPO/upstream/patches/linux/0002-add-the-address-space-switcher.patch
H=$K/tools/testing/selftests/aspace/syzkaller
URL=http://127.0.0.1:56741
```

## 1. The host

KVM (`/dev/kvm` readable and writable), `qemu-system-x86_64`, syzkaller's source at the pin, a Go at least as new as
the `go` line of its `go.mod`, the manager's HTTP port free, and no manager of this run already running:

```sh
test -r /dev/kvm -a -w /dev/kvm && qemu-system-x86_64 --version | head -1
if [ ! -d "$SYZ_SRC/.git" ]; then
  git init -q "$SYZ_SRC"
  git -C "$SYZ_SRC" fetch -q --depth 1 https://github.com/google/syzkaller "$SYZ_PIN"
fi
git -C "$SYZ_SRC" show "$SYZ_PIN:go.mod" | grep '^go '; go version
ss -ltn 'sport = :56741' | grep -q LISTEN && echo "port 56741 is taken: another manager holds it; never stop it, wait"
pgrep -a -x -f "$W/syzkaller/bin/syz-manager -config $W/aspace.cfg" && echo "a manager of this run already runs"
```

## 2. The kernel holds the candidate

The tree's files must be the base files with the patch applied, and the build must be newer than every one of
them. `MISSING` is allowed only under the syzkaller directory (the harness is not compiled into the kernel), and
files under `tools/` are never built, so they are exempt from `NEWER-THAN-BUILD`:

```sh
T=$(mktemp -d)
grep '^+++ b/' "$PATCH" | cut -c7- | sort -u > "$T/files"
while read -r f; do
  mkdir -p "$T/base/$(dirname "$f")"
  git -C "$K" show "HEAD:$f" > "$T/base/$f" 2> /dev/null || rm -f "$T/base/$f"
done < "$T/files"
patch -d "$T/base" -p1 -s < "$PATCH" || echo "the patch does not apply to HEAD's files"
while read -r f; do
  if [ ! -e "$K/$f" ]; then echo "MISSING $f"
  elif cmp -s "$T/base/$f" "$K/$f"; then :
  elif diff -qwB "$T/base/$f" "$K/$f" > /dev/null; then echo "WHITESPACE $f"
  else echo "DIFFERS $f"; fi
  case $f in
    tools/*) ;;
    *) [ -e "$K/$f" ] && [ "$K/$f" -nt "$K/vmlinux" ] && echo "NEWER-THAN-BUILD $f" ;;
  esac
done < "$T/files" | tee "$W/candidate.txt"
rm -rf "$T"
grep -E '^(DIFFERS|NEWER-THAN-BUILD)' "$W/candidate.txt"; grep '^MISSING' "$W/candidate.txt" | grep -v ' tools/testing/selftests/aspace/syzkaller/'
```

Both greps must print nothing, or step 3 builds. Compare files, not the patch's hash: a patch regenerated from the
same tree can differ in its headers.

## 3. The instrumented kernel

Build only when step 2 asks for it, with `-j16`: the host is shared, and its other CPUs stay with the others.

**`$K/vmlinux` is missing or a source is newer than it** (`NEWER-THAN-BUILD`): check the options below and run
`make -C "$K" -j16 bzImage vmlinux`.

**A file `DIFFERS`**: `$K` is not the base with the candidate. Never edit it: build in a new directory, and use that
directory as `K` (and as the record's kernel tree) from here on.

```sh
BASE=$(sed -n 's/^AL_COMMIT=//p' "$REPO/scripts/guest/build-kernel.sh")      # the recipe's base commit
K2=$W/linux-$(date +%Y%m%d-%H%M); test ! -e "$K2" || echo "$K2 exists: take another name"
git clone -q --no-checkout "$K" "$K2" && git -C "$K2" checkout -q --detach "$BASE"
"$REPO/scripts/guest/build-kernel.sh" --recipe firecracker-x86_64 --source "$K2" --out "$W/recipe" --config-only
git -C "$K2" apply --whitespace=nowarn "$PATCH"
cp "$W/recipe/firecracker-x86_64/config" "$K2/.config"
cat >> "$K2/.config" << 'EOF'
CONFIG_DEBUG_KERNEL=y
CONFIG_DEBUG_FS=y
CONFIG_DEBUG_INFO_DWARF_TOOLCHAIN_DEFAULT=y
CONFIG_FRAME_POINTER=y
CONFIG_SLUB_DEBUG=y
CONFIG_SLUB_DEBUG_ON=y
CONFIG_DEBUG_VM=y
CONFIG_DEBUG_LIST=y
CONFIG_BUG_ON_DATA_CORRUPTION=y
CONFIG_SOFTLOCKUP_DETECTOR=y
CONFIG_HARDLOCKUP_DETECTOR=y
CONFIG_DETECT_HUNG_TASK=y
CONFIG_DEFAULT_HUNG_TASK_TIMEOUT=120
CONFIG_MAGIC_SYSRQ=y
CONFIG_MEMCG=y
CONFIG_PROVE_LOCKING=y
CONFIG_KASAN=y
CONFIG_KASAN_GENERIC=y
CONFIG_KASAN_INLINE=y
CONFIG_KCOV=y
CONFIG_KCOV_ENABLE_COMPARISONS=y
CONFIG_KCOV_INSTRUMENT_ALL=y
CONFIG_FAULT_INJECTION=y
CONFIG_FAULT_INJECTION_DEBUG_FS=y
CONFIG_FAILSLAB=y
CONFIG_FAIL_PAGE_ALLOC=y
EOF
make -C "$K2" olddefconfig
K=$K2 H=$K2/tools/testing/selftests/aspace/syzkaller
```

Either way the `.config` must hold these 8 options:

```sh
for c in ASPACE_SWITCHER KCOV KASAN KCOV_ENABLE_COMPARISONS FAULT_INJECTION FAULT_INJECTION_DEBUG_FS \
         FAILSLAB FAIL_PAGE_ALLOC; do grep -q "^CONFIG_$c=y" "$K/.config" || echo "missing CONFIG_$c"; done
```

The fragment above is the design's fuzz kernel: the default recipe plus generic inline KASAN, KCOV with comparisons
and every file instrumented, lock proving, fault injection and the debug options. The new directory's build runs in
the background:
`nohup make -C "$K" -j16 bzImage vmlinux > "$W/kernel-build.log" 2>&1 < /dev/null &`.

## 4. The harness

A **new export** of syzkaller (no `$W/syzkaller` yet) takes the integration patch once; a **prepared export** (one
that already holds it) never takes it again:

```sh
if [ ! -d "$W/syzkaller" ]; then
  mkdir -p "$W/syzkaller"
  git -C "$SYZ_SRC" archive "$SYZ_PIN" | tar -x -C "$W/syzkaller"
  patch -d "$W/syzkaller" -p1 < "$H/0001-sys-linux-describe-the-address-space-switcher.patch"
fi
cd "$W/syzkaller"
cp "$H/aspace_amd64.txt" "$H/aspace_amd64.txt.const" sys/linux/      # the kernel tree's copies win
helper() { sed -n '/The executor helper of the address space switcher/,$p' "$1"; }
cmp -s <(helper "$H/executor_aspace.h") <(helper executor/common_linux.h) ||
  echo "executor_aspace.h differs from the helper in common_linux.h: regenerate the integration patch"
# Every pseudo-call of the description needs its line in the supported list.
for c in $(grep -oE '^syz_aspace_[a-z_]+' sys/linux/aspace_amd64.txt | sort -u); do
  grep -q "\"$c\":" pkg/vminfo/linux_syscalls.go || echo "pkg/vminfo/linux_syscalls.go lacks $c"
done
make generate
# Only when include/uapi/linux/aspace.h changed since the constants were made:
#   make bin/syz-extract && bin/syz-extract -os linux -arch amd64 -sourcedir "$K" -builddir "$K" aspace_amd64.txt
make manager repro execprog executor db
```

In a prepared export, add each line the loop names beside the other `syz_aspace_` lines
(`"syz_aspace_<name>": linuxSyzAspaceSupported,`), then `make generate` and the build again. The export is no git
tree: ignore the Makefile's `not a git repository` warning.

**The guest root** holds a static busybox; `sshd` with its libraries (and, for OpenSSH 9.8 or later, its
`sshd-session` and `sshd-auth` helpers); `/etc/passwd`, `group`, `shadow` and `nsswitch.conf` with `root` and the
privilege-separation user `sshd`; an sshd host key; an `sshd_config` that permits root's key and sets
`StrictModes no`; and the run's key as `/root/.ssh/authorized_keys`. It is packed into a 512 MiB ext4:

```sh
ssh-keygen -q -t ed25519 -N '' -f "$W/key"
R=$W/root
mkdir -p "$R/bin" "$R/usr/sbin" "$R/etc/ssh" "$R/root/.ssh" "$R/proc" "$R/sys" "$R/dev" "$R/tmp" "$R/run/sshd" \
  "$R/var/empty"
cp "$BUSYBOX" "$R/bin/busybox"
cp /usr/sbin/sshd "$R/usr/sbin/sshd"
# sshd's libraries (ldd) and helpers under the same paths in $R; the account files; then:
ssh-keygen -q -t ed25519 -N '' -f "$R/etc/ssh/ssh_host_ed25519_key"
printf '%s\n' 'HostKey /etc/ssh/ssh_host_ed25519_key' 'PermitRootLogin prohibit-password' 'StrictModes no' \
  'UsePAM no' > "$R/etc/ssh/sshd_config"
cp "$W/key.pub" "$R/root/.ssh/authorized_keys"
cat > "$R/init" << 'EOF'
#!/bin/busybox sh
/bin/busybox --install -s /bin
mount -t proc proc /proc
mount -t sysfs sysfs /sys
mount -t devtmpfs devtmpfs /dev
mkdir -p /dev/pts /dev/shm
mount -t devpts devpts /dev/pts
mount -t tmpfs tmpfs /dev/shm
mount -t debugfs debugfs /sys/kernel/debug
mount -t cgroup2 cgroup2 /sys/fs/cgroup
ip link set lo up
ip link set eth0 up
ip addr add 10.0.2.15/24 dev eth0
ip route add default via 10.0.2.2
/usr/sbin/sshd -E /tmp/sshd.log
echo SYZ_GUEST_READY
while :; do sleep 3600; done
EOF
chmod 755 "$R/init"
truncate -s 512M "$W/image.ext4" && mke2fs -q -t ext4 -d "$R" "$W/image.ext4"
```

**The seeds.** `enter.syz` calls, in order, `openat$aspace`, `ioctl$ASPACE_CREATE`, `ioctl$ASPACE_MMAP`,
`ioctl$ASPACE_WRITE` of a `syscall` instruction, `ioctl$ASPACE_MPROTECT` of that page, `syz_aspace_prepare` and
`syz_aspace_page_enter`. `file-answer.syz` reaches a file answer through `syz_aspace_number` before an enter that
asks for one. For a revision that adds or changes code, add a seed for each new path first. Pack them and check
both the pack's status and the corpus's size, one program a seed:

```sh
mkdir -p "$W/workdir"
bin/syz-db pack "$H/seeds" "$W/workdir/corpus.db" || echo "syz-db refused a seed: rebuild it (make db)"
rm -rf "$W/unpacked" && bin/syz-db unpack "$W/workdir/corpus.db" "$W/unpacked" && ls "$W/unpacked" | wc -l
ls "$H/seeds"/*.syz | wc -l
```

## 5. Start the manager

Keep `enable_syscalls`, `focus_areas` (the `aspace_` functions weighted 10 to 1 against the rest), `procs`,
`sandbox`, `cover` and `cmdline` as the harness gives them. Each run writes a new log,
`manager-run-<YYYYmmdd-HHMM>.log`, that must not exist yet, so every run's log is kept:

```sh
sed -e "s|WORKDIR|$W/workdir|; s|KERNEL_BUILD|$K|g; s|IMAGE|$W/image.ext4|; s|SSHKEY|$W/key|; s|SYZKALLER|$W/syzkaller|" \
    -e "s|\"count\": 1|\"count\": $VMS|; s|\"reproduce\": false|\"reproduce\": $REPRODUCE|" \
    "$H/aspace.cfg" > "$W/aspace.cfg"
grep -q 'ia32_emulation=off' "$W/aspace.cfg" && grep -q 'tsc=reliable' "$W/aspace.cfg" &&
  grep -q 'syz_aspace_number' "$W/aspace.cfg" && grep -q 'syz_aspace_page_enter' "$W/aspace.cfg" || echo "the configuration lost a required word"
LOG=$W/manager-run-$(date +%Y%m%d-%H%M).log
if [ -e "$LOG" ]; then echo "$LOG exists: start again in a minute, never over an old log"; else
  setsid nohup "$W/syzkaller/bin/syz-manager" -config "$W/aspace.cfg" > "$LOG" 2>&1 < /dev/null &
  date +%s > "$W/started"
fi
```

If the host's QEMU fails with syzkaller's default devices, add to the `vm` object:

```json
"image_device": "drive if=none,id=hd0,file=",
"qemu_args": "-enable-kvm -cpu host -device virtio-blk-pci,drive=hd0",
"network_device": "virtio-net-pci"
```

Why each word of the guest line is there: `root=/dev/vda rw init=/init` boots the image above with its own `/init`;
`aspace=on` makes the device; without `ia32_emulation=off` no run gets past `CREATE`; `net.ifnames=0` keeps the name
`eth0` that `/init` configures; `spectre_v2_user=on` puts the indirect branch barrier on every switch, so that path is
fuzzed too; `kasan.fault=panic` and `panic_on_warn=1` turn a KASAN report or a warning into a crash the manager
records with its report; without `tsc=reliable` revision 14 lost 30 guests in 8 hours. Without the page enter and
the requests through the page in the enabled list no run calls them; without `syz_aspace_number` no run reaches a
file answer.

## 6. Is the run effective (at about 10 minutes)

All of these, or the run is a setup run: fix the seed or the configuration, restart, and count the time from the
restart.

```sh
curl -s "$URL/" | sed 's/<[^>]*>/ /g' | grep -E 'exec total|corpus|coverage'   # exec total rises between two looks
grep -E 'panic:|SYZFATAL' "$LOG"                                                # nothing
curl -s "$URL/syscalls" | sed 's/<[^>]*>/ /g' | grep -E 'ASPACE_(CREATE|MMAP|MUNMAP|MPROTECT|READ|WRITE|CLONE|STAT|KICK)\b|syz_aspace_page_enter'
curl -s "$URL/funccover" > "$W/funccover.csv"
grep -E '\baspace_(page_enter|load_app|exit|exit_loop|fault_divert)(\.[a-z0-9.]+)?\b' "$W/funccover.csv"
```

- `exec total` rises.
- The manager's log holds no `panic:` (its own Go panic) and no `SYZFATAL`; a crash title that holds the word
  "panic" is a crash (step 8), not a manager failure.
- The nine requests `CREATE`, `MMAP`, `MUNMAP`, `MPROTECT`, `READ`, `WRITE`, `CLONE`, `STAT`, `KICK` and the page
  enter have inputs.
- Four functions have covered PCs: the page enter (`aspace_page_enter`), the load of the application's state at
  the enter (`aspace_load_app`), the exit to the sentry (`aspace_exit`, or its holder where inlined) and the signal
  divert (`aspace_fault_divert`). A function the compiler renamed shows with a suffix after a `.`.
- Every function the revision adds or changes (the definitions and hunk headers of the patch's diff from the
  revision before) has covered PCs, and each new request has inputs.

Report each `aspace_` function with no covered PC as a coverage gap:

```sh
awk -F, 'NR == 1 { for (i = 1; i <= NF; i++) { if ($i ~ /[Ff]unc/) f = i; if ($i ~ /[Cc]overed/) c = i }; next }
  f && c && $f ~ /^aspace_/ && $c + 0 == 0 { print "coverage gap:", $f }' "$W/funccover.csv"
```

KCOV has blind spots, which a first build names as exceptions with the self-test that reaches each: the task's
dying and exit hooks (`aspace_task_dying`, and `aspace_thread_free` behind the inline exit hook), because `do_exit`
calls `kcov_task_exit` before them; the fork hook (`aspace_task_dup`, inline in `arch_dup_task_struct`), which needs
`syz_clone` or `syz_clone3` in the enabled list, and the list holds neither; and the boot parameter's and the
device's init functions (`aspace_setup`, `aspace_init`), which run before any executor. Every other gap is reported.

## 7. Watch

Look at least every 5 minutes:

```sh
printf '%s ' "$(date +%T)"
curl -s "$URL/" | sed 's/<[^>]*>/ /g' | tr -s ' ' | grep -oE '(exec total|coverage|crashes) [0-9]+' | tr '\n' ' '
echo
```

Between two looks, a waiter in the background checks every 10 s, 29 times, and returns early on a new crash
directory, a log that has not moved for 60 s (the manager writes a line every 10 s), or a `panic:` line:

```sh
before=$(ls "$W/workdir/crashes" 2> /dev/null | wc -l)
for i in $(seq 29); do
  sleep 10
  [ "$(ls "$W/workdir/crashes" 2> /dev/null | wc -l)" -gt "$before" ] && { echo "a new crash"; break; }
  [ $(($(date +%s) - $(stat -c %Y "$LOG"))) -gt 60 ] && { echo "the log stalled for 60 s"; break; }
  grep -q 'panic:' "$LOG" && { echo "a panic: line in $LOG"; break; }
done
```

Every 30 minutes save `/funccover` under a new name: step 9's test of flat coverage reads these snapshots.

```sh
curl -s "$URL/funccover" > "$W/funccover-$(date +%Y%m%d-%H%M).csv"
```

## 8. Crashes

Each crash is in `$W/workdir/crashes/<hash>/` (`description`, `log<n>`, `report<n>`). Save each one's title
(`description`), its count (the `log<n>` files) and `report0`. A crash of the switcher is a report (`KASAN:`, `BUG:`,
`WARNING:`, a panic or a lock report) whose stack holds a function of the patch or whose title names one. It fails
the run and the revision. A crash of another part of the kernel with no such frame (the scheduler clock's warning on
a loaded host is one) is recorded with its report and fails nothing.

- Never change the candidate during a run.
- With `reproduce=no`, stop nothing: reproduce after the run (`bin/syz-repro -config "$W/aspace.cfg" log0`; run
  `make repro` first if `bin/syz-repro` is missing).
- Stop early only when one crash takes the guest down so often that the fuzz does not advance.
- Give each finding to the candidate's owner: it is fixed in the patch with a self-test that reproduces it, and the
  run is made again.

## 9. Stop

Stop after `hours` once the switcher functions' covered PCs have stayed flat for 30 minutes (the saved `/funccover`
snapshots); while they still rise, go on in 30-minute steps up to twice `hours`, then stop and record that coverage
still rose. Never use the corpus count as the test: on 2026-11-09 the switcher's coverage reached 171 of 222 PCs
after 3.5 minutes and 173 at the end. Each new function must still have covered PCs at the stop. The owner can stop
the run at any time; record its real duration.

Save first:

```sh
mkdir -p "$W/final"
tail -n 1 "$LOG" > "$W/final/last-line.txt"
curl -s "$URL/" > "$W/final/index.html"; curl -s "$URL/syscalls" > "$W/final/syscalls.html"
curl -s "$URL/funccover" > "$W/final/funccover.csv"; ls -1 "$W/workdir/crashes" > "$W/final/crashes.txt" 2> /dev/null
```

Find the manager by its exact command line (never `pkill -f syz-manager`, which can match other runs and itself),
and check what the PID runs:

```sh
PID=$(pgrep -x -f "$W/syzkaller/bin/syz-manager -config $W/aspace.cfg"); echo "$PID"
readlink "/proc/$PID/exe"                # must be $W/syzkaller/bin/syz-manager
```

Then, in a separate call, `kill -INT "$PID"`. After it ends, check that no guest of this run remains and that the
port is free:

```sh
pgrep -a -f "[q]emu-system.*$W/image.ext4" && echo "a guest of this run remains"
ss -ltn 'sport = :56741' | grep -q LISTEN && echo "port 56741 is still taken"
```

## 10. Record

The candidate's SHA-256 (`sha256sum "$PATCH"`) and its switcher revision, the kernel's commit and `.config` digest,
syzkaller's revision, the output of step 2, the guest shape and boot arguments, the start and stop times and the
duration, the total executions, the final coverage, the Inputs and Cover overflows of each operation (`/syscalls`),
the `aspace_` coverage (`funccover.csv`), each new function's coverage, each crash with its classification and its
reproduction state, the guest restarts, the line of the fault injection feature in the manager's log, the coverage
gaps, whether coverage still rose at the stop, and whether this is the acceptance run. Commit no log, no full
`.config` and no corpus.

## Rules

- Keep the run in `$W`; never stop or remove a process or a file that this run did not make.
- A completed run is one acceptance item of the revision, not proof of production safety.
- Every 6.18 x86_64 recipe except Android applies the candidate, so a crash of the switcher is a defect of each of
  those kernels.

## Traps

- **Seed ioctl numbers encode the structure size**: take them from the header, never by hand. On 2026-11-12,
  `0x4030ae13` was used where `0x4028ae13` was right. A struct change of the uapi header changes the request numbers:
  run `syz-extract` again, or the description calls numbers the device does not take.
- **A pseudo-call the supported list lacks** (or the reverse) panics the manager at its start. A new pseudo-call in a
  prepared export needs three things: its line in `pkg/vminfo/linux_syscalls.go`, its name in `enable_syscalls`, and
  `make db`, so that the corpus tool knows it.
- **A refused `syz-db pack` leaves a partial corpus with no error** (208 of 2,071 programs once): check the pack's exit
  status and the corpus's size.
- **Suffixed names.** An exact-name check once showed `aspace_answer_file.isra.0` as absent; look for the name with a
  `.` suffix before calling a function absent.
- **Patch hash versus file compare.** Check the kernel by comparing files (step 2), not by the patch's digest.
- **Old crashes.** A restart in the same workdir keeps the old `crashes/`: read their times, or start a new workdir.
- **`pgrep -f` self-matching.** A pattern matches the shell that runs it; use `-x` with the exact command line.
- **No absolute paths in seeds.** Seeds are packed into the corpus and run in the guest's own root.
- **The scheduler-clock warning** on a loaded host is no crash of the switcher.
- **Answered calls need a code page with `syscall` at `rip`**, or the enter never reaches an answer.
- **Struct holes.** The page enter's tail is a C structure with natural alignment: the description must name each
  hole (offsets 138 and 148) or every field after it is shifted.
