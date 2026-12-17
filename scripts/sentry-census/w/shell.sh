# The shell and the tools a script calls: bash itself (arrays, maps, arithmetic, functions, process
# substitution), coreutils, grep, sed, find, tar, gzip, rg and busybox, over a tree of 301 files.
# Every result is checked here (set -e on each command): tar and gzip round trips by md5sum -c and
# cmp, the rest by test.
set -euo pipefail
export LC_ALL=C
d=$(mktemp -d); trap 'rm -rf "$d"' EXIT; cd "$d"
mkdir -p src/0 src/1 src/c x y
for i in $(seq 1 300); do seq 1 "$i" | sed "s/^/f$i /" > "src/$((i % 2))/f$i.txt"; done
head -c 1048576 /dev/urandom > src/c/blob
declare -A n=(); a=(); for f in src/*/*.txt; do k=${f%%/f*}; n[$k]=$(( ${n[$k]:-0} + 1 )); a+=("$f"); done
test "${n[src/0]}" -eq 150; test "${#a[@]}" -eq 300; test "$(( 2 ** 20 ))" -eq "$(stat -c %s src/c/blob)"
sq() { local s=0 k; for k in "$@"; do s=$((s + k * k)); done; echo "$s"; }; test "$(sq 1 2 3 4)" -eq 30
find src -type f | sort | xargs md5sum > sums; test "$(wc -l < sums)" -eq 301
test "$(find src -name 'f1?.txt' -size -2k | wc -l)" -eq 10; test "$(find src -newer sums | wc -l)" -eq 0
test "$(grep -rh '^f300 ' src | wc -l)" -eq 300; test "$(grep -c . src/1/f299.txt)" -eq 299
test "$(rg -l '^f150 150$' src)" = src/0/f150.txt; test "$(rg -c --no-filename '^f2[0-9] ' src | awk '{s += $1} END {print s}')" -eq 245
test "$(sed -n '$p' src/1/f299.txt)" = "f299 299"; test "$(sed 's/ .*//' src/0/f8.txt | sort -u)" = f8
test "$(cut -d' ' -f2 src/0/f100.txt | sort -rn | head -1)" = 100; cmp <(seq 1 100) <(cut -d' ' -f2 src/0/f100.txt)
tar -czf a.tgz src; tar -xzf a.tgz -C x; (cd x && md5sum -c --quiet ../sums)
gzip -9 -k src/c/blob; gzip -dc src/c/blob.gz | cmp - src/c/blob; gzip -t src/c/blob.gz
tar -cf - src | busybox tar -xf - -C y; (cd y && busybox md5sum -c -s ../sums)
busybox gzip -dc src/c/blob.gz | busybox cmp - src/c/blob
test "$(busybox seq 1 1000 | busybox awk '{s += $1} END {print s}')" -eq 500500
test "$(printf '%s\n' b a c | busybox sort | busybox tr -d '\n')" = abc
join <(printf '1 a\n2 b\n') <(printf '1 x\n2 y\n') | cmp - <(printf '1 a x\n2 b y\n')
split -n 4 src/c/blob part.; cat part.* | cmp - src/c/blob; test "$(ls part.* | wc -l)" -eq 4
echo "shell: ok"
