# census: compare=output
# A tenant that runs into its own limits, and the sandbox that serves the next command after it: a
# fork bomb under ulimit -u, descriptors under -n, memory under -v, data under -d (each private
# mapping that may be written counts, at its mmap, at a change that makes it writable and at its
# growth; a mapping to read and a shared one do not), the stack under -s, a file size under -f, CPU
# time under -t, a core under -c 0, pending signals under -i, locked memory under -l, a raise past
# a hard limit, and a select of a set that the program sized past FD_SETSIZE. Each section runs in
# a subshell that sets the limit and ends with "status N"; a fresh program then runs outside it.
# Each line is a status or a count that the limit fixes. A program that a limit kills is a child of
# the helper, which prints how it ended, so the shell never reports a signal with a process id.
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
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

#define MiB (1024UL * 1024)
static const char *en(int e) { const char *n = strerrorname_np(e); return n ? n : "unknown"; }
static void say(const char *what, const char *answer) { printf("%s: %s\n", what, answer); fflush(stdout); }
static const char *rc(int r) { return r == 0 ? "ok" : en(errno); }
static const char *mapped(void *p) { return p != MAP_FAILED ? "mapped" : en(errno); }
static void *anon(size_t n, int prot, int flags) { return mmap(0, n, prot, flags | MAP_ANONYMOUS, -1, 0); }
static int pfd[2];
static volatile long depth;

/* Runs f in a child and prints how the child ended. */
static void ended(const char *what, void (*f)(void)) {
  fflush(stdout);
  pid_t p = fork();
  if (p == 0) { f(); _exit(0); }
  int st = 0;
  if (p < 0) { printf("%s: %s\n", what, en(errno)); fflush(stdout); return; }
  waitpid(p, &st, 0);
  if (WIFSIGNALED(st)) printf("%s: SIG%s\n", what, sigabbrev_np(WTERMSIG(st)));
  else printf("%s: exit %d\n", what, WEXITSTATUS(st));
  fflush(stdout);
}
static void recurse(void) { volatile char pad[1024]; pad[0] = 1; depth++; recurse(); pad[1] = pad[0]; }
static void on_segv(int s) { (void)s; static const char m[] = "caught on the alternate stack\n"; write(1, m, sizeof m - 1); _exit(0); }
static void on_alt(void) {
  stack_t ss = { .ss_sp = malloc(65536), .ss_size = 65536 };
  struct sigaction sa = { .sa_handler = on_segv, .sa_flags = SA_ONSTACK };
  sigaltstack(&ss, 0); sigaction(SIGSEGV, &sa, 0); recurse();
}
static void spin(void) { for (volatile unsigned long i = 0;; i++) {} }
static void on_xcpu(int s) { (void)s; write(pfd[1], "x", 1); }
static void spin_caught(void) { close(pfd[0]); signal(SIGXCPU, on_xcpu); spin(); }
static void bigwrite(void) {
  static char b[2048];
  int fd = open("big", O_WRONLY | O_CREAT | O_TRUNC, 0644);
  write(fd, b, sizeof b); /* cut at the limit */
  write(fd, b, sizeof b); /* starts at it */
}
static void nothing(void) {}
static void exec_args(size_t kb) {
  size_t n = kb, i;
  char **argv = calloc(n + 2, sizeof *argv), *envp[] = { "A=1", 0 };
  char *s = malloc(1000);
  memset(s, 'x', 999); s[999] = 0;
  argv[0] = "true";
  for (i = 1; i <= n; i++) argv[i] = s;
  pipe2(pfd, O_CLOEXEC);
  pid_t p = fork();
  if (p == 0) { execve("/bin/true", argv, envp); int e = errno; write(pfd[1], &e, sizeof e); _exit(127); }
  close(pfd[1]);
  int e = 0, st;
  ssize_t got = read(pfd[0], &e, sizeof e);
  close(pfd[0]); waitpid(p, &st, 0);
  printf("exec of %zu KB of arguments: %s\n", kb, got == sizeof e ? en(e) : "ok"); fflush(stdout);
}

int main(int argc, char **argv) {
  const char *m = argc > 1 ? argv[1] : "";
  struct rlimit r, nocore = { 0, RLIM_INFINITY };
  getrlimit(RLIMIT_CORE, &r); nocore.rlim_max = r.rlim_max;
  if (strcmp(m, "core")) setrlimit(RLIMIT_CORE, &nocore);
  if (!strcmp(m, "nproc")) {
    static pid_t kids[8192]; int n = 0, err = 0;
    getrlimit(RLIMIT_NPROC, &r);
    while (n < 8192) { pid_t p = fork(); if (p < 0) { err = errno; break; } if (p == 0) { pause(); _exit(0); } kids[n++] = p; }
    printf("a fork bomb under %ld processes: stopped by %s, fewer children than the limit: %s\n", (long)r.rlim_cur, err ? en(err) : "nothing", n < (long)r.rlim_cur ? "yes" : "no");
    for (int i = 0; i < n; i++) kill(kids[i], SIGKILL);
    for (int i = 0; i < n; i++) waitpid(kids[i], 0, 0);
    ended("a fork once the bomb was reaped", nothing);
  } else if (!strcmp(m, "nofile")) {
    int last = -1, fd, p[2]; char c;
    getrlimit(RLIMIT_NOFILE, &r);
    while ((fd = open("/dev/null", O_RDONLY)) >= 0) last = fd;
    printf("descriptors under %ld: the last %d, then %s\n", (long)r.rlim_cur, last, en(errno));
    say("a pipe at the limit", rc(pipe(p)));
    say("a socket at the limit", socket(AF_UNIX, SOCK_STREAM, 0) >= 0 ? "ok" : en(errno));
    say("dup2 onto the limit", dup2(0, (int)r.rlim_cur) >= 0 ? "ok" : en(errno));
    say("F_DUPFD from the limit", fcntl(0, F_DUPFD, (int)r.rlim_cur) >= 0 ? "ok" : en(errno));
    close(last);
    say("an open after a close", open("/dev/null", O_RDONLY) == last ? "takes its number" : "another number");
    struct rlimit low = { 16, r.rlim_max };
    say("a soft limit of 16 below the open descriptors", setrlimit(RLIMIT_NOFILE, &low) == 0 ? "set" : en(errno));
    say("an open under it", open("/dev/null", O_RDONLY) >= 0 ? "ok" : en(errno));
    say("a read of a descriptor above it", read(last, &c, 1) == 0 ? "ok" : en(errno));
    say("dup2 onto 20 under it", dup2(0, 20) >= 0 ? "ok" : en(errno));
  } else if (!strcmp(m, "vmem")) {
    void *p = anon(128 * MiB, PROT_READ | PROT_WRITE, MAP_PRIVATE);
    say("mmap of 128 MiB", mapped(p));
    say("mmap of 300 MiB with no access and no reserve", mapped(anon(300 * MiB, PROT_NONE, MAP_PRIVATE | MAP_NORESERVE)));
    void *g = p == MAP_FAILED ? MAP_FAILED : mremap(p, 128 * MiB, 300 * MiB, MREMAP_MAYMOVE);
    say("mremap of it to 300 MiB", g != MAP_FAILED ? "grown" : en(errno));
    say("malloc of 512 MiB", malloc(512 * MiB) ? "given" : "NULL");
    say("sbrk of 300 MiB", sbrk(300 * MiB) != (void *)-1 ? "grown" : en(errno));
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
    ended("a recursion past the stack", recurse);
    ended("the same with a handler on an alternate stack", on_alt);
    exec_args(200);
    exec_args(300);
  } else if (!strcmp(m, "fsize")) {
    ended("two writes of 2 KiB under a limit of 1 KiB", bigwrite);
    static char b[2048];
    signal(SIGXFSZ, SIG_IGN);
    int fd = open("big", O_WRONLY | O_TRUNC);
    ssize_t n = write(fd, b, sizeof b);
    printf("with SIGXFSZ ignored: the write gives %zd, the next %s\n", n, write(fd, b, 1) < 0 ? en(errno) : "ok");
    say("ftruncate to 4 KiB", rc(ftruncate(fd, 4096)));
    struct stat sb; fstat(fd, &sb);
    printf("the file's size: %lld\n", (long long)sb.st_size);
  } else if (!strcmp(m, "cpu")) {
    getrlimit(RLIMIT_CPU, &r);
    printf("CPU limit: soft %ld s, hard %ld s\n", (long)r.rlim_cur, (long)r.rlim_max);
    ended("a loop past the soft limit", spin);
    pipe(pfd);
    ended("a loop that catches SIGXCPU", spin_caught);
    close(pfd[1]);
    char buf[64]; ssize_t n = read(pfd[0], buf, sizeof buf);
    printf("SIGXCPU caught %zd times before the hard limit\n", n < 0 ? 0 : n);
  } else if (!strcmp(m, "core")) {
    fflush(stdout);
    pid_t p = fork();
    if (p == 0) abort();
    int st; waitpid(p, &st, 0);
    printf("an abort under a core limit of 0: SIG%s, core dumped: %s\n", sigabbrev_np(WTERMSIG(st)), WCOREDUMP(st) ? "yes" : "no");
    say("a core file", access("core", F_OK) == 0 ? "found" : "none");
  } else if (!strcmp(m, "sigq")) {
    sigset_t s, p; int n = 0, err = 0; union sigval v = { 0 };
    getrlimit(RLIMIT_SIGPENDING, &r);
    sigemptyset(&s); sigaddset(&s, SIGRTMIN); sigaddset(&s, SIGRTMIN + 1); sigaddset(&s, SIGUSR1);
    sigprocmask(SIG_BLOCK, &s, 0);
    while (n < 64) { if (sigqueue(getpid(), SIGRTMIN, v)) { err = errno; break; } n++; }
    printf("real-time signals queued under %ld pending: %d, then %s\n", (long)r.rlim_cur, n, err ? en(err) : "no refusal");
    say("kill of a standard signal past the limit", kill(getpid(), SIGUSR1) == 0 ? "ok" : en(errno));
    say("kill of a real-time signal past the limit", kill(getpid(), SIGRTMIN + 1) == 0 ? "ok" : en(errno));
    sigpending(&p);
    printf("pending: SIGUSR1 %s, SIGRTMIN+1 %s\n", sigismember(&p, SIGUSR1) ? "yes" : "no", sigismember(&p, SIGRTMIN + 1) ? "yes" : "no");
    fflush(stdout); _exit(0);
  } else if (!strcmp(m, "memlock")) {
    getrlimit(RLIMIT_MEMLOCK, &r);
    char *a = anon(128 * 1024, PROT_READ | PROT_WRITE, MAP_PRIVATE);
    printf("locked memory limit: %ld KiB\n", (long)(r.rlim_cur / 1024));
    say("mlock of 32 KiB", rc(mlock(a, 32 * 1024)));
    say("mlock of 128 KiB", rc(mlock(a, 128 * 1024)));
    munlock(a, 128 * 1024);
    say("mmap of 128 KiB with MAP_LOCKED", mapped(anon(128 * 1024, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_LOCKED)));
    say("mlockall of the current mappings", rc(mlockall(MCL_CURRENT)));
    say("mlockall of the future ones", rc(mlockall(MCL_FUTURE)));
    say("mmap of 128 KiB after it", mapped(anon(128 * 1024, PROT_READ | PROT_WRITE, MAP_PRIVATE)));
    say("munlockall", rc(munlockall()));
    struct rlimit zero = { 0, r.rlim_max };
    setrlimit(RLIMIT_MEMLOCK, &zero);
    say("mlock of 4 KiB under a limit of 0", rc(mlock(a, 4096)));
  } else if (!strcmp(m, "raise")) {
    struct rlimit a = { 256, 512 }, b = { 1024, 512 }, c = { 512, 1024 }, e = { 512, 512 };
    say("a lower soft and hard limit of descriptors", setrlimit(RLIMIT_NOFILE, &a) == 0 ? "set" : en(errno));
    say("a soft limit above the hard one", setrlimit(RLIMIT_NOFILE, &b) == 0 ? "set" : en(errno));
    say("a raise of the hard limit", setrlimit(RLIMIT_NOFILE, &c) == 0 ? "set" : en(errno));
    say("prlimit of the same", prlimit(0, RLIMIT_NOFILE, &c, 0) == 0 ? "set" : en(errno));
    say("a raise of the soft limit to the hard one", setrlimit(RLIMIT_NOFILE, &e) == 0 ? "set" : en(errno));
  } else if (!strcmp(m, "select")) {
    static unsigned long set[4096 / (8 * sizeof(unsigned long))];
    const int w = 8 * sizeof(unsigned long);
    struct timeval tv = { 0, 0 };
    int p[2], n;
    getrlimit(RLIMIT_NOFILE, &r);
    r.rlim_cur = r.rlim_max < 4096 ? r.rlim_max : 4096;
    setrlimit(RLIMIT_NOFILE, &r);
    if (r.rlim_cur <= 1500) { say("select past FD_SETSIZE", "no room for descriptor 1500"); return 0; }
    pipe(p); write(p[1], "x", 1); dup2(p[0], 1500);
    set[1500 / w] |= 1UL << (1500 % w);
    n = select(1501, (fd_set *)set, 0, 0, &tv);
    printf("select of 1501 descriptors in a set of 4096 bits: %d ready, 1500 set: %s\n", n, set[1500 / w] & (1UL << (1500 % w)) ? "yes" : "no");
    memset(set, 0, sizeof set); set[1400 / w] |= 1UL << (1400 % w);
    say("select of a closed descriptor 1400", select(1501, (fd_set *)set, 0, 0, &tv) < 0 ? en(errno) : "ok");
    memset(set, 0, sizeof set); set[1500 / w] |= 1UL << (1500 % w); tv.tv_usec = 0;
    n = select(4096, (fd_set *)set, 0, 0, &tv);
    printf("select of 4096 descriptors, past the open ones: %d ready\n", n);
  }
  return 0;
}
C
gcc -w -O0 -o "$d/limits" "$d/limits.c" || exit 1
h=$d/limits
cd "$d" || exit 2
section() { echo "== $1"; }
next() { /bin/echo "the next command: ok"; }
section "ulimit -u 64"; ( ulimit -u 64 && "$h" nproc ); echo "status $?"; next
section "ulimit -n 64"; ( ulimit -n 64 && "$h" nofile ); echo "status $?"; next
section "ulimit -v 262144"; ( ulimit -v 262144 && "$h" vmem ); echo "status $?"; next
section "ulimit -d 65536"; ( ulimit -d 65536 && "$h" data ); echo "status $?"; next
section "ulimit -s 1024"; ( ulimit -s 1024 && "$h" stack ); echo "status $?"; next
# The run's output is a file already past 1 KiB, so the limited programs write into a pipe.
section "ulimit -f 1"; ( ulimit -f 1 && "$h" fsize ) 2>&1 | cat; echo "status ${PIPESTATUS[0]}"; next
section "ulimit -t 3, soft 1"; ( ulimit -t 3 && ulimit -S -t 1 && "$h" cpu ); echo "status $?"; next
section "ulimit -c 0"; ( ulimit -c 0 && "$h" core ); echo "status $?"; next
section "ulimit -i 4"; ( ulimit -i 4 && "$h" sigq ); echo "status $?"; next
section "ulimit -l 64"; ( ulimit -l 64 && "$h" memlock ); echo "status $?"; next
section "a raise past a hard limit"; ( "$h" raise; ulimit -H -n 512 && ulimit -n 1024 ) 2>/dev/null; echo "status $?"; next
section "select past FD_SETSIZE"; ( "$h" select ); echo "status $?"; next
