#!/usr/bin/env bash
# Who waits for the kernel's lock of links and routes (rtnl), and who holds it.
#
# The lock is one for the whole host: each program that makes, changes or removes a link or a
# route takes it, whatever network namespace it is in, and a node that builds slots waits for all
# of them. This traces the lock for some seconds with bpftrace and prints a line for each
# process, the longest holder first:
#
#   program pid holds held_ms held_max_ms waits waited_ms waited_max_ms
#
# A wait is a take of the lock that took at least 1 microsecond. What is taken without waiting
# (rtnl_trylock) is counted as a hold. Kernel threads show under their own names. Nothing is
# changed on the host, and the probes go with the process.

set -uo pipefail
export LC_ALL=C

usage() {
  cat >&2 <<'USAGE'
usage: scripts/trace-rtnl.sh [--seconds N] [--top N] [--events FILE]

  --seconds N     how long to trace [10]
  --top N         the most processes to print [20]
  --events FILE   trace nothing: print the table of what bpftrace wrote to FILE
USAGE
  exit 2
}

seconds=10
top=20
events=""
while (( $# > 0 )); do
  case $1 in
    --seconds|--top)
      [[ $# -ge 2 && $2 =~ ^[1-9][0-9]{0,5}$ ]] || { echo "$1 takes a whole number" >&2; usage; }
      if [[ $1 == --seconds ]]; then seconds=$2; else top=$2; fi
      shift 2 ;;
    --events)
      [[ $# -ge 2 && -r $2 ]] || { echo "--events takes a file" >&2; usage; }
      events=$2; shift 2 ;;
    -h|--help) usage ;;
    *) echo "unknown argument: $1" >&2; usage ;;
  esac
done

# The table of the maps in the file $1.
table() {
  python3 -I - "$1" "${top}" <<'PY'
import json
import sys

path, top = sys.argv[1], int(sys.argv[2])
maps = {}
with open(path, encoding="utf-8", errors="replace") as lines:
    for line in lines:
        try:
            record = json.loads(line)
        except ValueError:
            continue
        if isinstance(record, dict) and record.get("type") == "map":
            maps.update(record["data"])
names = ("@holds", "@held", "@held_most", "@waits", "@waited", "@waited_most")
tables = [maps.get(name) or {} for name in names]
rows = []
# A key is "<pid>,<program>", and a program's name may hold a comma.
for key in set().union(*tables):
    pid, _, program = key.partition(",")
    rows.append((program, int(pid), *(table.get(key, 0) for table in tables)))
rows.sort(key=lambda row: (-row[3], -row[6], row[1]))


def ms(us):
    return f"{us / 1000:.3f}"


print("program\tpid\tholds\theld_ms\theld_max_ms\twaits\twaited_ms\twaited_max_ms")
for program, pid, holds, held, held_most, waits, waited, waited_most in rows[:top]:
    line = (program, pid, holds, ms(held), ms(held_most), waits, ms(waited), ms(waited_most))
    print(*line, sep="\t")
total = sum(row[3] for row in rows)
print(f"trace-rtnl: {len(rows)} processes held the lock for {ms(total)} ms", file=sys.stderr)
PY
}

command -v python3 > /dev/null || { echo "trace-rtnl: it needs python3" >&2; exit 2; }
if [[ -n ${events} ]]; then
  table "${events}"
  exit
fi
[[ $(uname -s) == Linux ]] || { echo "trace-rtnl: it traces the kernel: Linux only" >&2; exit 2; }
(( EUID == 0 )) || { echo "trace-rtnl: it attaches probes: run it as root" >&2; exit 2; }
command -v bpftrace > /dev/null || { echo "trace-rtnl: it needs bpftrace" >&2; exit 2; }

work=$(mktemp -d) || exit 1
trap 'rm -rf -- "${work}"' EXIT

# The program's name is that of its first thread: other threads have names of their own.
cat > "${work}/rtnl.bt" <<BPF
kprobe:rtnl_lock, kprobe:rtnl_lock_killable { @asked_at[tid] = nsecs; }

kretprobe:rtnl_lock, kretprobe:rtnl_lock_killable /@asked_at[tid]/ {
  \$us = (nsecs - @asked_at[tid]) / 1000;
  delete(@asked_at[tid]);
  if (\$us > 0) {
    @waits[pid, curtask->group_leader->comm] = count();
    @waited[pid, curtask->group_leader->comm] = sum(\$us);
    @waited_most[pid, curtask->group_leader->comm] = max(\$us);
  }
}

kretprobe:rtnl_lock { @held_at[tid] = nsecs; }
kretprobe:rtnl_lock_killable /retval == 0/ { @held_at[tid] = nsecs; }
kretprobe:rtnl_trylock /retval != 0/ { @held_at[tid] = nsecs; }

kprobe:__rtnl_unlock /@held_at[tid]/ {
  \$us = (nsecs - @held_at[tid]) / 1000;
  delete(@held_at[tid]);
  @holds[pid, curtask->group_leader->comm] = count();
  @held[pid, curtask->group_leader->comm] = sum(\$us);
  @held_most[pid, curtask->group_leader->comm] = max(\$us);
}

interval:s:${seconds} { exit(); }

END { clear(@asked_at); clear(@held_at); }
BPF

if ! bpftrace -f json -o "${work}/events" "${work}/rtnl.bt" 2> "${work}/err"; then
  echo "trace-rtnl: bpftrace failed:" >&2
  tail -n 5 "${work}/err" >&2
  exit 1
fi
table "${work}/events"
