# census: user=root
# The shell and tools of the shell workload, as root: bash, coreutils, grep, sed, find, tar, gzip,
# rg and busybox over a tree whose files root gives to other owners and modes (set-user-ID and
# set-group-ID bits, a sticky directory, a FIFO, a link), so the tar and cp -a round trips must keep
# owners and modes; also setpriv and runuser to user 1000 and a raised descriptor limit. Each
# command is checked (set -e).
set -euo pipefail
export LC_ALL=C
d=$(mktemp -d); trap 'rm -rf "$d"' EXIT; chmod 755 "$d"; cd "$d"
mkdir -p src/a src/b x y
for i in $(seq 1 200); do seq 1 "$i" | sed "s/^/r$i /" > "src/$([ $((i % 2)) = 0 ] && echo a || echo b)/r$i.txt"; done
head -c 524288 /dev/urandom > src/a/blob; mkfifo src/b/pipe; ln -s ../a/r10.txt src/b/link
chown -R 1000:1000 src/a; chown 1000:0 src/b/r1.txt; chown -h 1000:1000 src/b/link
chmod 4755 src/a/r2.txt; chmod 2750 src/b/r3.txt; chmod 1777 src/b; echo s > secret; chmod 600 secret
list() { (cd "$1" && find src -printf '%p %y %U %G %m %l\n' | sort); }
list . > want; test "$(wc -l < want)" -eq 206; test "$(grep -c ' 1000 1000 ' want)" -eq 103
test "$(find src -user 1000 -perm -4000 | wc -l)" -eq 1; test "$(find src -perm -2000 -group 0 | wc -l)" -eq 1
tar -czpf a.tgz src; tar -xzpf a.tgz --same-owner -C x; list x | cmp - want
cp -a src y/; list y | cmp - want; cmp src/a/blob y/src/a/blob
test "$(rg -l '^r150 150$' src/a)" = src/a/r150.txt; test "$(grep -rh '^r200 ' src/a | wc -l)" -eq 200
gzip -9 -k src/a/blob; gzip -dc src/a/blob.gz | cmp - src/a/blob; test "$(stat -c '%u %a' src/a/blob.gz)" = "1000 644"
install -o 1000 -g 1000 -m 640 src/a/blob inst; test "$(stat -c '%u %g %a' inst)" = "1000 1000 640"
test "$(setpriv --reuid=1000 --regid=1000 --clear-groups id -u)" -eq 1000; test "$(runuser -u user -- id -un)" = user
if setpriv --reuid=1000 --regid=1000 --clear-groups cat secret 2>/dev/null; then exit 1; fi
setpriv --reuid=1000 --regid=1000 --clear-groups sh -c 'echo w > src/b/mine'; test "$(stat -c %u src/b/mine)" -eq 1000
ulimit -n 65536; test "$(ulimit -n)" -eq 65536; test "$(bash -c 'ulimit -n')" -eq 65536
mkdir z; tar -cf - src/a | busybox tar -xf - -C z; busybox cmp z/src/a/blob src/a/blob
test "$(busybox stat -c '%u %a' src/a/r2.txt)" = "1000 4755"
test "$(busybox seq 1 100 | busybox awk '{s += $1} END {print s}')" -eq 5050
echo "shell-root: ok"
