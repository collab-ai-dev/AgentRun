# census: compare=output
# Many processes and threads at once, as a build, a test runner or an agent's tools load one sandbox:
# 400 jobs through xargs -P 16, 3,200 fork and exec of 16 shells at once, 32 pipelines side by
# side, a counter of 16 writers under flock(1), a make -j 16 of 200 objects, a parallel sort of 2
# million lines, tar and gzip of four trees at once, Python's process and thread pools, and wait -n.
# Each line is a count or a checksum that does not depend on the order the jobs ran in. Any failing
# step ends the workload with its status (set -e).
export LC_ALL=C
set -e
d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT
cd "$d"

echo "== xargs -P 16"
seq 1 400 | xargs -P 16 -I{} sh -c 'echo {} | sha256sum | cut -c1-16 > out.{}; seq 1 {} > /dev/null'
ls out.* | wc -l
for n in $(seq 1 400); do cat "out.$n"; done | sha256sum | cut -c1-16

echo "== 16 shells, 200 fork and exec each"
for i in $(seq 1 16); do
  ( n=0; for j in $(seq 1 200); do /bin/true && n=$((n + 1)); done; echo "$n" > "forks.$i" ) &
done
wait
cat forks.* | awk '{ s += $1 } END { print s }'

echo "== 32 pipelines side by side"
for k in $(seq 1 32); do
  ( seq 1 20000 | awk -v k="$k" '{ print ($1 * k) % 1000 }' | sort -n | uniq -c | wc -l > "pipe.$k" ) &
done
wait
cat pipe.* | sort -n | uniq -c

echo "== a counter of 16 writers under flock"
echo 0 > counter
for i in $(seq 1 16); do
  ( for j in $(seq 1 50); do flock counter.lock sh -c 'n=$(cat counter); echo $((n + 1)) > counter'; done ) &
done
wait
cat counter

echo "== make -j 16"
mkdir proj
for n in $(seq 1 200); do echo "int f$n(int x) { return x * $n + 1; }" > "proj/f$n.c"; done
{
  echo '#include <stdio.h>'
  for n in $(seq 1 200); do echo "int f$n(int x);"; done
  echo 'int main(void) {'
  echo '  long s = 0;'
  for n in $(seq 1 200); do echo "  s += f$n($n);"; done
  echo '  printf("%ld\n", s);'
  echo '  return 0;'
  echo '}'
} > proj/main.c
printf 'OBJS := $(patsubst %%.c,%%.o,$(wildcard *.c))\napp: $(OBJS)\n\t$(CC) -o $@ $^\n%%.o: %%.c\n\t$(CC) -O1 -c -o $@ $<\n' > proj/Makefile
make -s -C proj -j 16
./proj/app
ls proj/*.o | wc -l

echo "== sort --parallel=4 of 2 million lines"
seq 1 2000000 | awk '{ print ($1 * 7919) % 2000003 }' > big.txt
sort -n --parallel=4 -S 64M big.txt | sha256sum | cut -c1-16
sort -n big.txt > sorted.txt
sort -n -c sorted.txt && echo sorted

echo "== tar and gzip of four trees at once"
for t in 1 2 3 4; do
  mkdir "tree$t"
  letter=$(printf "\\$(printf '%03o' $((65 + t)))")
  for i in $(seq 1 300); do head -c $((i * 37 + t)) /dev/zero | tr '\0' "$letter" > "tree$t/f$i"; done
done
for t in 1 2 3 4; do
  ( tar -C "tree$t" -cf - . | gzip -1 > "tree$t.tgz" && mkdir "x$t" && tar -C "x$t" -xzf "tree$t.tgz" &&
    diff -r "tree$t" "x$t" && echo "tree $t same" > "t.$t" ) &
done
wait
cat t.* | sort

echo "== Python's pools"
cat > pools.py <<'PY'
import hashlib
import multiprocessing
import os
import threading
from concurrent.futures import ThreadPoolExecutor


def job(i):
    h = hashlib.sha256()
    for k in range(2000):
        h.update(b"%d %d\n" % (i, k))
    return h.hexdigest()[:8]


def round_trip(i):
    path = "trip.%d" % i
    data = bytes([i % 251]) * 65536
    with open(path, "wb") as f:
        f.write(data)
    with open(path, "rb") as f:
        back = f.read()
    os.unlink(path)
    return back == data


def square(q, i):
    q.put(i * i)


def main():
    multiprocessing.set_start_method("fork")
    with multiprocessing.Pool(16) as pool:
        results = pool.map(job, range(400))
    digest = hashlib.sha256("".join(results).encode()).hexdigest()[:16]
    print("multiprocessing.Pool(16): %d results, digest %s" % (len(results), digest))
    numbers = list(range(-20, 20))
    with multiprocessing.get_context("spawn").Pool(4) as pool:
        absolute = pool.map(abs, numbers)
    print("spawn context: %d results %d" % (len(absolute), sum(a == abs(n) for a, n in zip(absolute, numbers))))
    with ThreadPoolExecutor(32) as ex:
        trips = list(ex.map(round_trip, range(1000)))
    print("ThreadPoolExecutor(32): %d file round trips, %d" % (len(trips), sum(trips)))
    q = multiprocessing.Queue()
    procs = [multiprocessing.Process(target=square, args=(q, i)) for i in range(32)]
    for p in procs:
        p.start()
    got = [q.get() for _ in procs]
    for p in procs:
        p.join()
    print("32 processes through one Queue: %d %s" % (sum(got), sorted(got) == [i * i for i in range(32)]))
    lock = threading.Lock()
    total = [0]

    def add():
        for _ in range(10000):
            with lock:
                total[0] += 1

    threads = [threading.Thread(target=add) for _ in range(16)]
    for t in threads:
        t.start()
    for t in threads:
        t.join()
    print("16 threads under one lock: %d" % total[0])


if __name__ == "__main__":
    main()
PY
python3 -u pools.py

echo "== wait -n"
# A fresh shell, whose list of ended jobs holds none of the thousands above. Each job ends while the
# shell waits: bash 5.2 does not count one that ended before (`wait -n` answers 127 for it).
bash -c '
sleep 0.3 &
sleep 0.1 &
( sleep 0.2; exit 3 ) &
s=""
for i in 1 2 3; do wait -n; s="$s $?"; done
printf "%s\n" $s | sort -n | tr "\n" " "
echo'
