# census: compare=output
# PID namespaces and seccomp filters as bubblewrap and Codex make them, as user 1000, with Codex's own
# bubblewrap: the processes a namespace lists with bubblewrap or the shell as process 1, process 1
# reaping a child, a sibling's SIGKILL that process 1 ignores and the end of process 1 that ends the
# rest, a --seccomp filter that refuses mkdir, and two real runs of Codex's command sandbox.
# The listing of a namespace's processes comes from one child that the shell waits for: the shell
# runs "ls /proc" once and prints each name of digits alone, in ls's order, with a space after each.
# A pipeline would list as many of its own processes as the shell had forked by then.
export LC_ALL=C
bw=/usr/local/lib/node_modules/@openai/codex/node_modules/@openai/codex-linux-x64/vendor/x86_64-unknown-linux-musl/codex-resources/bwrap
# shellcheck disable=SC2016  # the shell in the namespace expands it
show='echo "pid=$$"; for n in $(ls /proc); do case $n in *[!0-9]*) ;; *) printf "%s " "$n" ;; esac; done; echo
grep -E "^(Pid|PPid|NSpid|Seccomp(_filters)?):" /proc/self/status'

echo "== bwrap --unshare-pid, with bubblewrap as process 1"
timeout 30 "$bw" --unshare-user --unshare-pid --unshare-ipc --die-with-parent --new-session --ro-bind / / --proc /proc \
    --dev /dev sh -c "$show"
echo "rc=$?"

echo "== bwrap --unshare-pid --as-pid-1, as Codex runs it but for the network"
timeout 30 "$bw" --as-pid-1 --unshare-user --unshare-pid --unshare-ipc --die-with-parent --new-session --ro-bind / / \
    --proc /proc --dev /dev sh -c "$show"'
sleep 0.2 & wait $!; echo reaped'
echo "rc=$?"

echo "== Codex probe shape with a PID namespace"
timeout 30 "$bw" --as-pid-1 --new-session --die-with-parent --tmpfs / --dev /dev --ro-bind /bin /bin --ro-bind /etc /etc \
    --ro-bind /lib /lib --ro-bind /lib64 /lib64 --ro-bind /usr /usr --proc /proc --unshare-user --unshare-pid --unshare-ipc \
    /usr/bin/true
echo "rc=$?"

echo "== process 1 ignores SIGKILL from its own namespace; the end of process 1 ends the rest"
timeout 30 "$bw" --unshare-user --unshare-pid --die-with-parent --ro-bind / / --proc /proc --dev /dev \
    sh -c 'sleep 100 & sleep 0.2; kill -9 1; echo still-here'
echo "rc=$?"

echo "== bwrap --seccomp: a filter that refuses mkdir with EPERM"
# Classic BPF, 7 instructions: a call of another arch is killed, mkdir (83) answers EPERM, the rest run.
python3 -c '
import struct, sys
def insn(code, jt, jf, k):
    return struct.pack("<HBBI", code, jt, jf, k)
sys.stdout.buffer.write(
    insn(0x20, 0, 0, 4)                 # load the arch
    + insn(0x15, 1, 0, 0xC000003E)      # AUDIT_ARCH_X86_64: on to the number
    + insn(0x06, 0, 0, 0x80000000)      # else kill
    + insn(0x20, 0, 0, 0)               # load the call number
    + insn(0x15, 0, 1, 83)              # mkdir
    + insn(0x06, 0, 0, 0x00050001)      # answers EPERM
    + insn(0x06, 0, 0, 0x7FFF0000))     # every other call runs
' > /tmp/deny-mkdir.bpf
timeout 30 "$bw" --unshare-user --die-with-parent --ro-bind / / --tmpfs /tmp --proc /proc --dev /dev --seccomp 9 \
    sh -c 'grep "^Seccomp" /proc/self/status; mkdir /tmp/d; touch /tmp/f && echo touch-ok' 9< /tmp/deny-mkdir.bpf
echo "rc=$?"

cd /tmp || exit 1
echo "== codex sandbox with network access, which needs no network namespace"
timeout 60 codex sandbox linux -c sandbox_workspace_write.network_access=true --full-auto -- sh -c 'echo codex-ok; id -u' 2>&1 |
    tail -n 5
echo "rc=$?"

echo "== codex sandbox as it comes"
timeout 60 codex sandbox linux --full-auto -- sh -c 'echo codex-ok' 2>&1 | tail -n 3
echo "rc=$?"
