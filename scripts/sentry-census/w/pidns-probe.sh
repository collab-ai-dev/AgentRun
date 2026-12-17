# census: compare=output
# PID namespaces and seccomp filters as bubblewrap, util-linux and Codex make them, as user 1000.
# The listing of a namespace's processes comes from one child that the shell waits for: the shell
# runs "ls /proc" once and prints each name of digits alone, in ls's order, with a space after each.
# A pipeline would list as many of its own processes as the shell had forked by then. The next
# child of the shell takes the next PID: an ended process gives its number back to no one.
bw=/usr/local/lib/node_modules/@openai/codex/node_modules/@openai/codex-linux-x64/vendor/x86_64-unknown-linux-musl/codex-resources/bwrap
[ -x "$bw" ] || bw=$(find "$(npm root -g 2>/dev/null)" -path '*codex-resources/bwrap' -type f 2>/dev/null | head -1)
[ -x "$bw" ] || bw=$(command -v bwrap) || exit 2
d=$(mktemp -d) || exit 2; trap 'rm -rf "$d"' EXIT
list='for n in $(ls /proc); do case $n in *[!0-9]*) ;; *) printf "%s " "$n" ;; esac; done; echo
grep -E "^(Pid|PPid|NSpid):" /proc/self/status; sh -c "echo the next child: \$\$"; echo'
echo "== bwrap --unshare-pid"; "$bw" --unshare-user --unshare-pid --die-with-parent --ro-bind / / --proc /proc --dev /dev /bin/sh -c "$list"; echo "rc=$?"
echo "== bwrap as Codex runs it, the command as PID 1"
"$bw" --as-pid-1 --new-session --die-with-parent --tmpfs / --dev /dev --ro-bind /bin /bin --ro-bind /etc /etc --ro-bind /lib /lib \
  --ro-bind /lib64 /lib64 --ro-bind /usr /usr --proc /proc --unshare-user --unshare-pid --unshare-ipc \
  /bin/sh -c "$list; kill -TERM \$\$; kill -KILL \$\$; echo PID 1 took neither SIGTERM nor SIGKILL from inside"; echo "rc=$?"
echo "== unshare -p -f --mount-proc"; unshare -U -r -p -f --mount-proc /bin/sh -c "$list"; echo "rc=$?"
echo "== a nested PID namespace in bwrap"
"$bw" --unshare-user --unshare-pid --die-with-parent --ro-bind / / --proc /proc --dev /dev /bin/sh -c "unshare -U -r -p -f --mount-proc /bin/sh -c '$list'"; echo "rc=$?"
echo "== a seccomp filter through bwrap --seccomp, as Codex denies the network: socket() of AF_UNIX alone"
# x86-64 only; socket(2) with a first argument other than AF_UNIX answers EPERM; every other call runs.
python3 -c 'import struct,sys; I=lambda c,t,f,k: struct.pack("<HBBI",c,t,f,k); sys.stdout.buffer.write(I(0x20,0,0,4)+I(0x15,0,5,0xC000003E)+I(0x20,0,0,0)+I(0x15,0,3,41)+I(0x20,0,0,16)+I(0x15,1,0,1)+I(0x06,0,0,0x50001)+I(0x06,0,0,0x7FFF0000))' > "$d/filter" || exit 2
"$bw" --unshare-user --unshare-pid --die-with-parent --ro-bind / / --proc /proc --dev /dev --seccomp 9 /bin/sh -c "$list; grep -E '^(NoNewPrivs|Seccomp|Seccomp_filters):' /proc/self/status
  python3 -c 'import errno, socket
for fam in (socket.AF_UNIX, socket.AF_INET, socket.AF_INET6):
    try: socket.socket(fam, socket.SOCK_STREAM).close(); print(fam.name, \"ok\")
    except OSError as e: print(fam.name, errno.errorcode[e.errno])'" 9< "$d/filter"; echo "rc=$?"
