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
| `aspace.cfg` | The manager's configuration, with the placeholders `WORKDIR`, `KERNEL_BUILD`, `IMAGE`, `SSHKEY`, `SYZKALLER` |
| `seeds/*.syz` | The seeds (`enter.syz`, `file-answer.syz`) |

Arguments:

| Argument | Default | Meaning |
|---|---|---|
| `work-dir` | required | Holds syzkaller's export, the guest image, the key, the manager's workdir and the record |
| `kernel-dir` | required | The kernel tree, at the recipe's base commit with the switcher patch applied, built with the fuzz configuration |
| `hours` | 2 | The least length of the run |
| `vms` | 1 | Guests (`vm.count`); each has 4 vCPUs and 4 GiB |
| `reproduce` | no | Let the manager reproduce crashes during the run |

```sh
W=/srv/aspace-fuzz K=/srv/linux-fuzz HOURS=2 VMS=1 REPRODUCE=false
SYZ_PIN=5cecaf1f6fc71be2d4f1998a5356a17869ac766e
PATCH=$REPO/upstream/patches/linux/0002-add-the-address-space-switcher.patch
H=$K/tools/testing/selftests/aspace/syzkaller
URL=http://127.0.0.1:56741
```

## 1. The host

KVM (`/dev/kvm` readable and writable), `qemu-system-x86_64`, a Go at least as new as the `go` line of syzkaller's
`go.mod` at the pin, and the manager's HTTP port free:

```sh
test -r /dev/kvm -a -w /dev/kvm && qemu-system-x86_64 --version | head -1
git -C "$SYZ_SRC" show "$SYZ_PIN:go.mod" | grep '^go '; go version
ss -ltn 'sport = :56741' | grep -q LISTEN && echo "port 56741 is taken: stop that manager first"
```

## 2. The kernel holds the candidate

The tree's files must be the base files with the patch applied, and the build must be newer than every one of
them. `MISSING` is allowed only under the syzkaller directory (the harness is not compiled into the kernel):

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
  [ -e "$K/$f" ] && [ "$K/$f" -nt "$K/vmlinux" ] && echo "NEWER-THAN-BUILD $f"
done < "$T/files" | tee "$W/candidate.txt"
rm -rf "$T"
grep -E '^(DIFFERS|NEWER-THAN-BUILD)' "$W/candidate.txt"; grep '^MISSING' "$W/candidate.txt" | grep -v ' tools/testing/selftests/aspace/syzkaller/'
```

Both greps must print nothing. Compare files, not the patch's hash: a patch regenerated from the same tree can
differ in its headers.

## 3. The instrumented kernel

Build it when `$K/vmlinux` is missing or the check above found a newer source. The `.config` must hold:

```sh
for c in ASPACE_SWITCHER KCOV KASAN KCOV_ENABLE_COMPARISONS FAULT_INJECTION FAULT_INJECTION_DEBUG_FS \
         FAILSLAB FAIL_PAGE_ALLOC; do grep -q "^CONFIG_$c=y" "$K/.config" || echo "missing CONFIG_$c"; done
```

(the design's fuzz kernel also sets `KCOV_INSTRUMENT_ALL`, `PROVE_LOCKING`, `DEBUG_INFO`, `FRAME_POINTER`, the
SLUB and VM debug options and the lockup detectors). Then `make -C "$K" -j"$(nproc)" bzImage vmlinux`.

## 4. The harness

```sh
mkdir -p "$W/syzkaller"
git -C "$SYZ_SRC" archive "$SYZ_PIN" | tar -x -C "$W/syzkaller"
cd "$W/syzkaller"
patch -p1 < "$H/0001-sys-linux-describe-the-address-space-switcher.patch"
cp "$H/aspace_amd64.txt" "$H/aspace_amd64.txt.const" sys/linux/      # the kernel tree's copies win
helper() { sed -n '/The executor helper of the address space switcher/,$p' "$1"; }
cmp -s <(helper "$H/executor_aspace.h") <(helper executor/common_linux.h) ||
  echo "executor_aspace.h differs from the helper in common_linux.h: regenerate the integration patch"
make generate
# Only when include/uapi/linux/aspace.h changed since the constants were made:
#   make bin/syz-extract && bin/syz-extract -os linux -arch amd64 -sourcedir "$K" -builddir "$K" aspace_amd64.txt
make manager repro execprog executor
```

The guest root: a busybox and `sshd` root with its own `/init`, an ed25519 key, packed into a 512 MiB ext4:

```sh
ssh-keygen -q -t ed25519 -N '' -f "$W/key"
# root/: /bin/busybox and its links, sshd with its libraries, /root/.ssh/authorized_keys = key.pub,
# /init mounts proc, sys, dev, debugfs, sets up eth0 by DHCP and execs sshd -D.
mkfs.ext4 -q -F -d "$W/root" "$W/image.ext4" 512M
mkdir -p "$W/workdir"
bin/syz-db pack "$H/seeds" "$W/workdir/corpus.db"
```

## 5. Start the manager

```sh
sed -e "s|WORKDIR|$W/workdir|; s|KERNEL_BUILD|$K|g; s|IMAGE|$W/image.ext4|; s|SSHKEY|$W/key|; s|SYZKALLER|$W/syzkaller|" \
    -e "s|\"count\": 1|\"count\": $VMS|; s|\"reproduce\": false|\"reproduce\": $REPRODUCE|" \
    "$H/aspace.cfg" > "$W/aspace.cfg"
grep -q 'ia32_emulation=off' "$W/aspace.cfg" && grep -q 'tsc=reliable' "$W/aspace.cfg" &&
  grep -q 'syz_aspace_number' "$W/aspace.cfg" && grep -q 'syz_aspace_page_enter' "$W/aspace.cfg" || echo "the configuration lost a required word"
setsid nohup "$W/syzkaller/bin/syz-manager" -config "$W/aspace.cfg" > "$W/manager.log" 2>&1 < /dev/null &
date +%s > "$W/started"
```

Without `ia32_emulation=off` no run gets past `CREATE`; without the page enter and the requests through the page
in the enabled list no run calls them; without `syz_aspace_number` no run reaches a file answer.

## 6. Is the run effective (at about 10 minutes)

All of these, or the run is a setup run: fix the seed or the configuration, restart, and count the time from the
restart.

```sh
curl -s "$URL/" | sed 's/<[^>]*>/ /g' | grep -E 'exec total|corpus|coverage'   # exec total rises between two looks
grep -E 'panic|SYZFATAL' "$W/manager.log"                                       # nothing
curl -s "$URL/syscalls" | sed 's/<[^>]*>/ /g' | grep -E 'ASPACE_(CREATE|MMAP|MUNMAP|MPROTECT|READ|WRITE|CLONE|STAT|KICK)\b|syz_aspace_page_enter'
curl -s "$URL/funccover" > "$W/funccover.csv"
grep -E '\baspace_(page_enter|load_app|exit|exit_loop|fault_divert)(\.[a-z0-9.]+)?\b' "$W/funccover.csv"
```

- `exec total` rises.
- The nine requests `CREATE`, `MMAP`, `MUNMAP`, `MPROTECT`, `READ`, `WRITE`, `CLONE`, `STAT`, `KICK` and the page
  enter have inputs.
- Four functions have covered PCs: the page enter (`aspace_page_enter`), the load of the application's state at
  the enter (`aspace_load_app`), the exit to the sentry (`aspace_exit`, or its holder where inlined) and the signal
  divert (`aspace_fault_divert`). A function the compiler renamed shows with a suffix after a `.`.
- Every function the revision adds or changes (the definitions and hunk headers of the patch's diff from the
  revision before) has covered PCs, and each new request has inputs. In a first build: every switcher function but
  the named exceptions (the task's dying and exit hooks, the fork hook, the init functions).

## 7. Watch

```sh
while sleep 300; do
  printf '%s ' "$(date +%T)"
  curl -s "$URL/" | sed 's/<[^>]*>/ /g' | tr -s ' ' | grep -oE '(exec total|coverage|crashes) [0-9]+' | tr '\n' ' '
  echo
done | tee -a "$W/watch.log"
```

## 8. Crashes

Each crash is in `$W/workdir/crashes/<hash>/` (`description`, `log<n>`, `report<n>`). A crash of the switcher is a
report (`KASAN:`, `BUG:`, `WARNING:`, a panic or a lock report) whose stack holds a function of the patch or whose
title names one. It fails the run and the revision: reproduce it (`bin/syz-repro -config "$W/aspace.cfg" log0`),
fix it in the patch with a self-test that reproduces it, and run again. A crash of another part of the kernel with
no such frame (the scheduler clock's warning on a loaded host is one) is recorded with its report and fails nothing.

## 9. Stop

Stop after `hours` once the switcher functions' covered PCs have stayed flat for 30 minutes; while they still rise,
go on in 30-minute steps up to twice `hours`, then stop and record that coverage still rose. Stop the manager with
`SIGINT`, found by its exact binary path (never `pkill -f syz-manager`, which can match other runs and itself):

```sh
kill -INT $(pgrep -x -f "$W/syzkaller/bin/syz-manager -config $W/aspace.cfg")
```

## 10. Record

The switcher revision, the kernel's commit and `.config` digest, syzkaller's pin, the start and stop times, the
executions, the corpus, the switcher's covered and total PCs with the function list (`funccover.csv`), each new
function's coverage, each crash with its classification, and whether coverage still rose at the stop.

## Traps

- **The pseudo-syscall registration panic.** A pseudo-call in the description but not in the supported list of
  `pkg/vminfo/linux_syscalls.go` (or the reverse) panics the manager at start: a new pseudo-call needs three changes
  together (the description, the executor helper, the supported list), then `make generate`.
- **Patch hash versus file compare.** Check the kernel by comparing files (step 2), not by the patch's digest.
- **Old logs.** A restart in the same workdir keeps the old `crashes/` and logs: read times, or start a new workdir.
- **`pgrep -f` self-matching.** A pattern matches the shell that runs it; use `-x` with the exact command line.
- **ioctl numbers encode the struct size.** A struct change of the uapi header changes the request numbers: run
  `syz-extract` again, or the description calls numbers the device does not take.
- **No absolute paths in seeds.** Seeds are packed into the corpus and run in the guest's own root.
- **The scheduler-clock warning** on a loaded host is no crash of the switcher.
- **Refused partial corpus packs.** `syz-db pack` refuses a seed that names a call its build does not know: build
  the corpus tool after the integration patch.
- **Answered calls need a code page with `syscall` at `rip`**, or the enter never reaches an answer.
- **Struct holes.** The page enter's tail is a C structure with natural alignment: the description must name each
  hole (offsets 138 and 148) or every field after it is shifted.
