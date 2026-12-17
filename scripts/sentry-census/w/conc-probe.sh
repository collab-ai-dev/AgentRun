# census: compare=output
# Many processes and threads at once, as a build, a test runner or an agent's tools load one sandbox:
# 400 jobs through xargs -P 16, 3,200 fork and exec from 16 shells at once, 32 pipelines side by
# side, a counter of 16 writers under flock(1), a make -j 16 of 200 objects, a parallel sort, tar and
# gzip of four trees at once, Python's process and thread pools (and subprocesses from threads), and
# wait -n. Each line is a count or a checksum that does not depend on the order the jobs ran in.
export LC_ALL=C
umask 022
d=$(mktemp -d); trap 'rm -rf "$d"' EXIT
cd "$d" || exit 1

echo "== 400 jobs through xargs -P 16"
seq 400 | xargs -P 16 -n 1 sh -c 'echo $(( $1 * $1 ))' _ | awk '{ n++; s += $1 } END { print n " results, sum " s }'
echo "xargs: ${PIPESTATUS[1]}"
seq 400 | xargs -P 16 -n 1 sh -c 'exit $(( $1 % 7 == 0 ))' _; echo "xargs when some jobs fail: $?"

echo "== 3,200 fork and exec from 16 shells at once"
for i in $(seq 16); do
  ( n=0; for j in $(seq 200); do /bin/sh -c 'exit 7'; [ $? -eq 7 ] && n=$((n + 1)); done; echo "$n" > "f.$i" ) &
done
wait
cat f.* | awk '{ s += $1 } END { print NR " shells, " s " children ended with the status they chose" }'

echo "== 32 pipelines side by side"
for i in $(seq 32); do
  ( seq 1 20000 | sed 's/$/ line/' | gzip -c | gzip -dc | tr a-z A-Z | sort -r | sha256sum > "p.$i" ) &
done
wait
cat p.* | sort | uniq -c | awk '{ print $1 " pipelines gave " substr($2, 1, 16) }'

echo "== a counter of 16 writers under flock"
echo 0 > count
for i in $(seq 16); do
  ( for j in $(seq 64); do flock lock sh -c 'n=$(cat count); echo $((n + 1)) > count'; done ) &
done
wait
echo "counter: $(cat count) of 1024"

echo "== make -j 16 of 200 objects"
mkdir m
for i in $(seq 200); do echo "int f$i(void) { return $i; }" > "m/f$i.c"; done
{
  for i in $(seq 200); do echo "int f$i(void);"; done
  echo 'int main(void) { long s = 0;'
  for i in $(seq 200); do echo "s += f$i();"; done
  echo 'return s == 20100 ? 0 : 1; }'
} > m/main.c
printf 'objs := $(patsubst %%.c,%%.o,$(wildcard f*.c)) main.o\nprog: $(objs)\n\t$(CC) -o $@ $^\n%%.o: %%.c\n\t$(CC) -O0 -c -o $@ $<\n' > m/Makefile
make -s -j 16 -C m >/dev/null; echo "make: $?"
./m/prog; echo "the program's sum of 200 objects is right: $?"
echo "objects: $(ls m/*.o | wc -l)"

echo "== a parallel sort"
seq 300000 | awk '{ print ($1 * 7919) % 300007 }' > nums
sort -n --parallel=16 -S 2M -T "$d" nums > sorted.p; echo "sort --parallel=16: $?"
sort -n --parallel=1 nums > sorted.1
cmp -s sorted.p sorted.1 && echo "the parallel sort equals the serial one"
echo "lines $(wc -l < sorted.p), first $(head -1 sorted.p), last $(tail -1 sorted.p), md5 $(md5sum < sorted.p | cut -c1-32)"

echo "== tar and gzip of four trees at once"
for t in 1 2 3 4; do
  mkdir -p "t$t/a/b"
  for f in $(seq 100); do seq $((f * t)) > "t$t/a/f$f"; seq "$f" > "t$t/a/b/g$f"; done
done
for t in 1 2 3 4; do
  ( tar --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner -C "t$t" -cf - . | gzip -n > "t$t.tgz" ) &
done
wait
for t in 1 2 3 4; do
  ( mkdir "x$t" && tar -xzf "t$t.tgz" -C "x$t" && diff -r "t$t" "x$t" > /dev/null && echo same > "r$t" ) &
done
wait
echo "archives: $(md5sum t1.tgz t2.tgz t3.tgz t4.tgz | cut -c1-12 | tr '\n' ' ')"
echo "trees that came back the same: $(cat r1 r2 r3 r4 2>/dev/null | wc -l)"

echo "== Python's process and thread pools"
python3 -W ignore::DeprecationWarning - <<'PY'
import concurrent.futures as cf, hashlib, multiprocessing as mp, subprocess, threading
def work(i): return int(hashlib.sha256(str(i).encode()).hexdigest()[:8], 16) % 1000003
want = sum(work(i) for i in range(400))
ctx = mp.get_context("fork")
with cf.ProcessPoolExecutor(16, mp_context=ctx) as ex: a = sum(ex.map(work, range(400), chunksize=5))
with cf.ThreadPoolExecutor(32) as ex: b = sum(f.result() for f in cf.as_completed([ex.submit(work, i) for i in range(400)]))
with ctx.Pool(16) as p: c = sum(p.imap_unordered(work, range(400), chunksize=7))
print("ProcessPoolExecutor(16):", a == want, "ThreadPoolExecutor(32):", b == want, "multiprocessing.Pool(16):", c == want)
lock, total = threading.Lock(), [0]
def add():
    for _ in range(1000):
        with lock: total[0] += 1
ts = [threading.Thread(target=add) for _ in range(64)]
for t in ts: t.start()
for t in ts: t.join()
print("64 threads under one lock counted", total[0])
with cf.ThreadPoolExecutor(32) as ex: ok = sum(ex.map(lambda i: subprocess.run(["/bin/sh", "-c", "exit %d" % (i % 3)]).returncode == i % 3, range(320)))
print("subprocesses from 32 threads that ended with their status:", ok, "of 320")
PY
echo "python: $?"

echo "== wait -n"
# A fresh shell, whose list of ended jobs holds none of the thousands above.
bash -c '
for i in $(seq 16); do ( sleep "0.$(( (i * 37) % 10 ))"; exit "$i" ) & done
sum=0; for i in $(seq 16); do wait -n; sum=$((sum + $?)); done
echo "16 jobs reaped one at a time, statuses add up to $sum"
wait -n; echo "wait -n with no job left: $?"
( exit 3 ) & sleep 0.3; wait -n; echo "a job that ended before wait -n: $?"'
