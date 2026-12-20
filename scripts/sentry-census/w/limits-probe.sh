# census: compare=output
# A tenant that runs into its own limits, and the sandbox that serves the next command after it: a
# fork bomb under ulimit -u, descriptors under -n with a raise past the hard limit, memory under -v,
# data under -d (each private mapping that may be written counts, at its mmap, at a change that
# makes it writable and at its growth; a mapping to read and a shared one do not), the stack under
# -s, a file size under -f, CPU time under -t, an abort under -c 0, pending signals under -i, locked
# memory under -l, and select with a count past the table, a set past FD_SETSIZE and a negative
# count. Each section prints its header, runs "ulimit ...; program MODE" in a subshell, and prints
# the subshell's status: a program that a limit kills dies in the subshell's own child, so the status
# is 128 + the signal. The subshell's errors go to /dev/null (bash's notice of a death by signal names
# a pid), and the program is never the subshell's last command, so the subshell itself waits for it.
# The run's output file is the program's stdout, so everything before the file-size section stays
# well under its 4 KiB limit. Last, outside any limit: echo, ls and python.
d=$(mktemp -d) || exit 2; trap 'rm -rf "$d"' EXIT
cat > "$d/limits.c" <<'C'
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/resource.h>
#include <sys/select.h>
#include <sys/wait.h>
#include <unistd.h>

#define MiB (1024UL * 1024)
static const char *en(int e) { const char *n = strerrorname_np(e); return n ? n : "unknown"; }
static void say(const char *what, const char *answer) { printf("%s: %s\n", what, answer); }
static const char *rc(int r) { return r == 0 ? "ok" : en(errno); }
static const char *mapped(void *p) { return p != MAP_FAILED ? "mapped" : en(errno); }
static const char *locked(int r) { return r == 0 ? "locked" : en(errno); }
static void *anon(size_t n, int prot, int flags) { return mmap(0, n, prot, flags | MAP_ANONYMOUS, -1, 0); }
static void recurse(void) { volatile char frame[4096]; frame[0] = 1; recurse(); frame[1] = frame[0]; }

int main(int argc, char **argv) {
  const char *m = argc > 1 ? argv[1] : "";
  struct rlimit core;
  setvbuf(stdout, NULL, _IONBF, 0);
  /* No core file from a death by signal; the shell's status is the same with or without one. */
  if (getrlimit(RLIMIT_CORE, &core) == 0) core.rlim_cur = 0, setrlimit(RLIMIT_CORE, &core);
  if (!strcmp(m, "nproc")) {
    static pid_t kids[5001];
    int n = 0, err = 0, reaped = 0;
    while (n <= 5000) {
      pid_t p = fork();
      if (p < 0) { err = errno; break; }
      if (p == 0) { pause(); _exit(0); }
      kids[n++] = p;
    }
    printf("forks before %s: under the limit %s\n", err ? en(err) : "no error", n < 64 ? "yes" : "no");
    for (int i = 0; i < n; i++) kill(kids[i], SIGTERM);
    for (int i = 0; i < n; i++) reaped += waitpid(kids[i], 0, 0) == kids[i];
    printf("children reaped: all %s\n", reaped == n ? "yes" : "no");
  } else if (!strcmp(m, "files")) {
    int n = 0, p[2];
    while (open("/dev/null", O_RDONLY) >= 0) n++;
    printf("opens before %s: %d\n", en(errno), n);
    say("pipe at the limit", rc(pipe(p)));
    struct rlimit r, s;
    getrlimit(RLIMIT_NOFILE, &r);
    s.rlim_cur = r.rlim_max + 1, s.rlim_max = r.rlim_max;
    say("a raise past the hard limit", rc(setrlimit(RLIMIT_NOFILE, &s)));
    s.rlim_max = r.rlim_max + 1;
    say("a raise of the hard limit as a user", rc(setrlimit(RLIMIT_NOFILE, &s)));
  } else if (!strcmp(m, "memory")) {
    say("malloc 400 MiB under 256 MiB", malloc(400 * MiB) ? "given" : "NULL");
    say("mmap 400 MiB", mapped(anon(400 * MiB, PROT_READ | PROT_WRITE, MAP_PRIVATE)));
    char *b = malloc(64 * MiB);
    if (b) memset(b, 1, 64 * MiB);
    say("64 MiB within it", b ? "written" : "NULL");
  } else if (!strcmp(m, "data")) {
    int rw = PROT_READ | PROT_WRITE;
    say("mmap of 128 MiB to write under 64 MiB of data", mapped(anon(128 * MiB, rw, MAP_PRIVATE)));
    say("the same with no reserve", mapped(anon(128 * MiB, rw, MAP_PRIVATE | MAP_NORESERVE)));
    void *ro = anon(128 * MiB, PROT_READ, MAP_PRIVATE);
    say("mmap of 128 MiB to read", mapped(ro));
    say("mprotect of it to write", ro == MAP_FAILED ? "no mapping" : rc(mprotect(ro, 128 * MiB, rw)));
    say("mprotect of its first 16 MiB to write", ro == MAP_FAILED ? "no mapping" : rc(mprotect(ro, 16 * MiB, rw)));
    say("a shared mapping of 128 MiB to write", mapped(anon(128 * MiB, rw, MAP_SHARED)));
    void *s = anon(16 * MiB, rw, MAP_PRIVATE);
    void *g = s == MAP_FAILED ? MAP_FAILED : mremap(s, 16 * MiB, 128 * MiB, MREMAP_MAYMOVE);
    say("mremap of 16 MiB to 128 MiB", g != MAP_FAILED ? "grown" : en(errno));
    say("malloc of 128 MiB", malloc(128 * MiB) ? "given" : "NULL");
    struct rlimit z = { 0, 64 * MiB };
    say("a limit of 0 below a hard limit of 64 MiB", setrlimit(RLIMIT_DATA, &z) == 0 ? "set" : en(errno));
    say("mmap of 4 MiB to write under it", mapped(anon(4 * MiB, rw, MAP_PRIVATE)));
    say("mmap of 128 MiB to write under it", mapped(anon(128 * MiB, rw, MAP_PRIVATE)));
  } else if (!strcmp(m, "stack")) {
    recurse();
  } else if (!strcmp(m, "fsize")) {
    static char b[8192];
    int fd = open(argc > 2 ? argv[2] : "big", O_WRONLY | O_CREAT | O_TRUNC, 0644);
    signal(SIGXFSZ, SIG_IGN);
    ssize_t n = write(fd, b, sizeof b);
    if (n < 0) say("a write past the limit, SIGXFSZ ignored", en(errno));
    else printf("a write past the limit, SIGXFSZ ignored: %zd\n", n);
    say("a write at the limit", write(fd, b, 1) < 0 ? en(errno) : "written");
    signal(SIGXFSZ, SIG_DFL);
    (void)!write(fd, b, 1);
  } else if (!strcmp(m, "cpu")) {
    for (volatile unsigned long i = 0;; i++) {}
  } else if (!strcmp(m, "sigpending")) {
    sigset_t s;
    union sigval v = { 0 };
    int n = 0, err = 0;
    sigemptyset(&s), sigaddset(&s, SIGRTMIN);
    sigprocmask(SIG_BLOCK, &s, 0);
    while (n < 100000) { if (sigqueue(getpid(), SIGRTMIN, v)) { err = errno; break; } n++; }
    printf("queued before %s: %d\n", err ? en(err) : "no error", n);
  } else if (!strcmp(m, "memlock")) {
    char *a = anon(MiB, PROT_READ | PROT_WRITE, MAP_PRIVATE);
    say("mlock 1 MiB under 64 KiB", a == MAP_FAILED ? en(errno) : locked(mlock(a, MiB)));
    say("mlock 32 KiB", a == MAP_FAILED ? en(errno) : locked(mlock(a, 32 * 1024)));
    say("MAP_LOCKED of 1 MiB", mapped(anon(MiB, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_LOCKED)));
  } else if (!strcmp(m, "select")) {
    static unsigned long set[(1 << 20) / (8 * sizeof(unsigned long))];
    const int w = 8 * sizeof(unsigned long);
    struct timeval tv = { 0, 0 };
    int p[2];
    if (pipe(p)) { printf("pipe: %s\n", en(errno)); return 0; }
    set[p[1] / w] |= 1UL << (p[1] % w);
    int n = select(1 << 30, 0, (fd_set *)set, 0, &tv);
    if (n < 0) say("a count past the table", en(errno));
    else printf("a count past the table: %d\n", n);
    memset(set, 0, sizeof set);
    int hi = dup2(p[1], 3000);
    if (hi == 3000) set[3000 / w] |= 1UL << (3000 % w);
    tv.tv_sec = 0, tv.tv_usec = 0;
    n = select(3001, 0, (fd_set *)set, 0, &tv);
    int kept = (set[3000 / w] >> (3000 % w)) & 1;
    if (n < 0) printf("a set past FD_SETSIZE: %s\n", en(errno));
    else printf("a set past FD_SETSIZE: %d, its bit %s\n", n, kept ? "kept" : "cleared");
    tv.tv_sec = 0, tv.tv_usec = 0;
    say("a negative count", select(-1, 0, (fd_set *)set, 0, &tv) < 0 ? en(errno) : "ok");
  }
  return 0;
}
C
gcc -w -O0 -o "$d/limits" "$d/limits.c" || exit 1
p=$d/limits
echo "== ulimit -u 64"; ( ulimit -u 64; "$p" nproc; exit $? ) 2>/dev/null; echo "status $?"
echo "== ulimit -n 64"; ( ulimit -n 64; "$p" files; exit $? ) 2>/dev/null; echo "status $?"
echo "== ulimit -v 262144"; ( ulimit -v 262144; "$p" memory; exit $? ) 2>/dev/null; echo "status $?"
echo "== ulimit -d 65536"; ( ulimit -d 65536; "$p" data; exit $? ) 2>/dev/null; echo "status $?"
echo "== ulimit -s 1024"; ( ulimit -s 1024; "$p" stack; exit $? ) 2>/dev/null; echo "status $?"
echo "== ulimit -f 4"; ( ulimit -f 4; "$p" fsize "$d/big"; exit $? ) 2>/dev/null; echo "status $?"
echo "size $(stat -c %s "$d/big")"
# The soft limit alone, under a higher hard one: SIGXCPU (152) ends the loop; equal limits would end
# it with SIGKILL (137) at the hard limit first.
echo "== ulimit -t 1"; ( ulimit -t 3; ulimit -S -t 1; "$p" cpu; exit $? ) 2>/dev/null; echo "status $?"
echo "== ulimit -c 0, abort"; ( ulimit -c 0; sh -c 'kill -ABRT $$'; exit $? ) 2>/dev/null; echo "status $?"
echo "== ulimit -i 32"; ( ulimit -i 32; "$p" sigpending; exit $? ) 2>/dev/null; echo "status $?"
echo "== ulimit -l 64"; ( ulimit -l 64; "$p" memlock; exit $? ) 2>/dev/null; echo "status $?"
echo "== ulimit -n 4096, select"; ( ulimit -n 4096; "$p" select; exit $? ) 2>/dev/null; echo "status $?"
echo "== the next command runs"
echo alive
ls / >/dev/null && echo "ls: ok"
python3 -c 'print("python: ok")'
