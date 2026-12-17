# census: compare=output
# Signals as programs meet them, every line a verdict: the order and values of queued real-time
# signals and the merge of standard ones, the queue's limit, faults and their codes, a handler on
# the alternate stack at a stack overflow, which calls restart and which answer EINTR, a stop and a
# continue during a call, the dispositions of SIGCHLD, stops and continues as the parent sees them,
# process groups and orphaned groups, SIGPIPE, POSIX and interval timers, the mask and dispositions
# across fork and exec, pidfds (also an open /proc/<pid> directory used as one), and the status of a
# death by a signal. Where a signal must find a call asleep, a helper process waits until /proc says
# the caller sleeps before it sends, so no line depends on timing.
d=$(mktemp -d); trap 'rm -rf "$d"' EXIT
cat > "$d/s.c" <<'C'
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <setjmp.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/epoll.h>
#include <sys/mman.h>
#include <sys/prctl.h>
#include <sys/resource.h>
#include <sys/select.h>
#include <sys/socket.h>
#include <sys/syscall.h>
#include <sys/time.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>
#ifndef P_PIDFD
#define P_PIDFD 3
#endif
#define P printf
#define ALT (256 * 1024)
static char nb[16][64]; static int nbi;
static char *buf(void) { return nb[nbi++ & 15]; }
static const char *en(int e) { const char *s = strerrorname_np(e); return s ? s : "E?"; }
static const char *R(long r) { return r < 0 ? en(errno) : "ok"; }
static const char *yes(int b) { return b ? "yes" : "no"; }
static const char *sn(int s) {
  char *b = buf(); if (s <= 0) return "none";
  if (s >= SIGRTMIN && s <= SIGRTMAX) snprintf(b, 64, "RTMIN+%d", s - SIGRTMIN); else snprintf(b, 64, "%s", sigabbrev_np(s));
  return b;
}
static const char *cn(int s, int c) {
  static const char *cld[] = {"?", "CLD_EXITED", "CLD_KILLED", "CLD_DUMPED", "CLD_TRAPPED", "CLD_STOPPED", "CLD_CONTINUED"};
  switch (c) { case SI_USER: return "SI_USER"; case SI_QUEUE: return "SI_QUEUE"; case SI_TIMER: return "SI_TIMER";
               case SI_TKILL: return "SI_TKILL"; case SI_KERNEL: return "SI_KERNEL"; }
  if (s == SIGCHLD && c >= 1 && c <= 6) return cld[c];
  if (s == SIGSEGV) return c == SEGV_MAPERR ? "SEGV_MAPERR" : c == SEGV_ACCERR ? "SEGV_ACCERR" : "SEGV_?";
  if (s == SIGBUS) return c == BUS_ADRERR ? "BUS_ADRERR" : "BUS_?";
  if (s == SIGFPE) return c == FPE_INTDIV ? "FPE_INTDIV" : "FPE_?";
  if (s == SIGILL) return c == ILL_ILLOPN ? "ILL_ILLOPN" : "ILL_?";
  return "?";
}
static const char *ws(int st) {
  char *b = buf();
  if (WIFEXITED(st)) snprintf(b, 64, "exit %d", WEXITSTATUS(st));
  else if (WIFSIGNALED(st)) snprintf(b, 64, "killed by %s%s", sn(WTERMSIG(st)), WCOREDUMP(st) ? " with a core" : "");
  else if (WIFSTOPPED(st)) snprintf(b, 64, "stopped by %s", sn(WSTOPSIG(st)));
  else snprintf(b, 64, "continued");
  return b;
}
static const char *reap(pid_t p) { int st; long r; while ((r = waitpid(p, &st, 0)) < 0 && errno == EINTR) ; return r < 0 ? en(errno) : ws(st); }
static void nodump(void) { struct rlimit z = {0, 0}; setrlimit(RLIMIT_CORE, &z); prctl(PR_SET_DUMPABLE, 0); }
static volatile sig_atomic_t got;
static void h_got(int s) { got++; }
static void h_exit7(int s) { _exit(7); }
static void act(int s, void (*h)(int), int flags) { struct sigaction sa; memset(&sa, 0, sizeof sa); sa.sa_handler = h; sa.sa_flags = flags; sigaction(s, &sa, 0); }
static void mask(int how, int a, int b) { sigset_t m; sigemptyset(&m); sigaddset(&m, a); if (b) sigaddset(&m, b); sigprocmask(how, &m, 0); }
static char state(pid_t p) {
  char f[64], b[512]; snprintf(f, sizeof f, "/proc/%d/stat", p);
  int fd = open(f, O_RDONLY); if (fd < 0) return '?';
  long n = read(fd, b, sizeof b - 1); close(fd); if (n <= 0) return '?';
  b[n] = 0; char *q = strrchr(b, ')'); return q && q[1] && q[2] ? q[2] : '?';
}
static void await(pid_t p, char s) { for (int i = 0; i < 2000 && state(p) != s; i++) usleep(5000); usleep(30000); }
/* A helper: once this process sleeps, send sig (0: stop it, then continue it); with fd >= 0, write a byte once it sleeps again. */
static pid_t poke(int sig, int fd) {
  pid_t me = getpid(), h = fork(); if (h) return h;
  await(me, 'S');
  if (sig) kill(me, sig); else { kill(me, SIGSTOP); await(me, 'T'); kill(me, SIGCONT); }
  if (fd >= 0) { usleep(100000); await(me, 'S'); if (write(fd, "x", 1) < 0) _exit(1); }
  _exit(0);
}
static int order[16], norder;
static void h_order(int s) { if (norder < 16) order[norder++] = s; }
static void queues(void) {
  P("== queues\n");
  int a = SIGRTMIN + 1, b = SIGRTMIN + 3, s, n = 0; sigset_t m, pend; siginfo_t si; struct timespec z = {0, 0}; char line[600] = "";
  sigemptyset(&m); sigaddset(&m, a); sigaddset(&m, b); sigaddset(&m, SIGUSR1); sigaddset(&m, SIGUSR2); sigprocmask(SIG_BLOCK, &m, 0);
  for (int v = 1; v <= 5; v++) { union sigval sv = {.sival_int = v}; sigqueue(getpid(), b, sv); sv.sival_int = 10 + v; sigqueue(getpid(), a, sv); }
  for (int i = 0; i < 3; i++) kill(getpid(), SIGUSR1);
  raise(SIGUSR2); sigpending(&pend);
  P("pending: USR1 %s, USR2 %s, RTMIN+1 %s, RTMIN+3 %s\n", yes(sigismember(&pend, SIGUSR1)), yes(sigismember(&pend, SIGUSR2)), yes(sigismember(&pend, a)), yes(sigismember(&pend, b)));
  while (n++ < 40 && (s = sigtimedwait(&m, &si, &z)) > 0) {
    char t[48]; snprintf(t, sizeof t, " %s/%s", sn(s), cn(s, si.si_code)); strcat(line, t);
    if (si.si_code == SI_QUEUE) { snprintf(t, sizeof t, ":%d", si.si_value.sival_int); strcat(line, t); }
  }
  P("taken:%s; then %s\n", line, en(errno));
  for (int i = 0; i < 2; i++) { union sigval sv = {.sival_int = i}; sigqueue(getpid(), b, sv); sigqueue(getpid(), a, sv); }
  raise(SIGUSR2); act(a, h_order, 0); act(b, h_order, 0); act(SIGUSR2, h_order, 0); norder = 0;
  sigprocmask(SIG_UNBLOCK, &m, 0); line[0] = 0;
  for (int i = 0; i < norder; i++) { strcat(line, " "); strcat(line, sn(order[i])); }
  P("handlers on unblock ran in order:%s\n", line);
  act(a, SIG_DFL, 0); act(b, SIG_DFL, 0); act(SIGUSR2, SIG_DFL, 0); sigprocmask(SIG_BLOCK, &m, 0);
  struct rlimit old, lim; getrlimit(RLIMIT_SIGPENDING, &old); lim = old; lim.rlim_cur = 16; setrlimit(RLIMIT_SIGPENDING, &lim);
  union sigval v = {.sival_int = 3}; int k = 0; while (k < 100 && sigqueue(getpid(), b, v) == 0) k++;
  const char *full = en(errno); long r = sigqueue(getpid(), SIGUSR1, v); const char *std = R(r);
  sigset_t u; sigemptyset(&u); sigaddset(&u, SIGUSR1); memset(&si, 0, sizeof si); s = sigtimedwait(&u, &si, &z);
  P("RLIMIT_SIGPENDING 16: %d real-time signals queued, then %s; a standard one past it %s, taken %s with %s\n", k, full, std, sn(s), cn(s, si.si_code));
  n = 0; while (sigtimedwait(&m, &si, &z) > 0) n++;
  P("drained %d\n", n); setrlimit(RLIMIT_SIGPENDING, &old); sigprocmask(SIG_UNBLOCK, &m, 0);
}
static sigjmp_buf jb; static volatile int fsig, fcode; static void *volatile faddr; static char *volatile target;
static void onfault(int s, siginfo_t *si, void *u) { fsig = s; fcode = si->si_code; faddr = si->si_addr; siglongjmp(jb, 1); }
static void f_write(void) { *target = 1; }
static void f_read(void) { (void)*(volatile char *)target; }
static void f_div(void) { volatile int z = 0, x; x = 7 / z; (void)x; }
static void f_ud2(void) { __asm__ volatile("ud2"); }
static void f_int3(void) { __asm__ volatile("int3"); }
static void f_hlt(void) { __asm__ volatile("hlt"); }
static void fault(const char *name, void (*fn)(void), int exact) {
  fsig = 0; faddr = 0; if (!sigsetjmp(jb, 1)) fn();
  P("%s: %s %s%s\n", name, sn(fsig), fsig ? cn(fsig, fcode) : "", !exact ? "" : faddr == (void *)target ? ", at the address" : ", ELSEWHERE");
}
static char *alt;
static int rec(int n) { volatile char b[4096]; b[0] = (char)n; return rec(n + 1) + b[0]; }
static void onstack(int s, siginfo_t *si, void *u) {
  char here; stack_t cur, nw = {.ss_sp = alt, .ss_size = ALT, .ss_flags = 0}; sigaltstack(0, &cur); int r = sigaltstack(&nw, 0);
  _exit(!(&here >= alt && &here < alt + ALT) ? 40 : !(cur.ss_flags & SS_ONSTACK) ? 41 : r == 0 ? 42 : errno == EPERM ? 43 : 44);
}
static void faults(void) {
  P("== faults and their codes\n");
  struct sigaction sa; memset(&sa, 0, sizeof sa); sa.sa_sigaction = onfault; sa.sa_flags = SA_SIGINFO;
  int sigs[] = {SIGSEGV, SIGBUS, SIGFPE, SIGILL, SIGTRAP}; for (int i = 0; i < 5; i++) sigaction(sigs[i], &sa, 0);
  char *m = mmap(0, 4096, PROT_NONE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
  target = m; fault("read of a PROT_NONE page", f_read, 1);
  mprotect(m, 4096, PROT_READ); fault("write to a read-only page", f_write, 1);
  munmap(m, 4096); fault("write to an unmapped page", f_write, 1);
  int fd = memfd_create("probe", 0); target = mmap(0, 4096, PROT_READ, MAP_SHARED, fd, 0);
  fault("read past the end of a mapped file", f_read, 1); munmap(target, 4096); close(fd);
  target = (char *)0x8000000000000000UL; fault("read of a non-canonical address", f_read, 0);
  fault("integer division by zero", f_div, 0); fault("ud2", f_ud2, 0); fault("int3", f_int3, 0); fault("hlt", f_hlt, 0);
  for (int i = 0; i < 5; i++) signal(sigs[i], SIG_DFL);
  static const char *kills[] = {"a fault while SIGSEGV is blocked", "a fault while SIGSEGV is ignored", "abort()", "raise(SIGQUIT)"};
  for (int i = 0; i < 4; i++) {
    pid_t k = fork();
    if (!k) { nodump(); sigaction(SIGSEGV, &sa, 0);
      if (i == 0) mask(SIG_BLOCK, SIGSEGV, 0); if (i == 1) signal(SIGSEGV, SIG_IGN); if (i == 2) abort(); if (i == 3) raise(SIGQUIT);
      target = 0; f_write(); _exit(0); }
    P("%s: %s\n", kills[i], reap(k));
  }
  P("== the alternate stack\n");
  for (int with = 0; with < 2; with++) {
    pid_t k = fork();
    if (!k) { nodump(); struct rlimit rs; getrlimit(RLIMIT_STACK, &rs); if (rs.rlim_cur > (1 << 20)) rs.rlim_cur = 1 << 20; setrlimit(RLIMIT_STACK, &rs);
      alt = malloc(ALT); if (with) { stack_t ss = {.ss_sp = alt, .ss_size = ALT, .ss_flags = 0}; sigaltstack(&ss, 0); }
      struct sigaction so; memset(&so, 0, sizeof so); so.sa_sigaction = onstack; so.sa_flags = SA_SIGINFO | SA_ONSTACK; sigaction(SIGSEGV, &so, 0);
      rec(0); _exit(0); }
    const char *w = reap(k);
    P("stack overflow %s: %s\n", with ? "with an alternate stack" : "without one", !strcmp(w, "exit 43") ? "the handler ran on it, sigaltstack said so and refused a change (EPERM)" : w);
  }
  char small[1024]; stack_t ss = {.ss_sp = small, .ss_size = sizeof small, .ss_flags = 0}; long r1 = sigaltstack(&ss, 0); const char *e1 = R(r1);
  ss.ss_size = ALT; ss.ss_flags = 0x1234; long r2 = sigaltstack(&ss, 0); const char *e2 = R(r2);
  stack_t cur; sigaltstack(0, &cur); P("sigaltstack of 1 KiB %s, with bad flags %s, none set: %s\n", e1, e2, yes(cur.ss_flags & SS_DISABLE));
}
enum { READ, RECV, RECVTO, WAIT, SLEEP, POLL, SELECT, EPOLL, PAUSE, SUSPEND, NCALL };
static const char *names[] = {"read of a pipe", "recv of a socket", "recv with SO_RCVTIMEO", "waitpid", "nanosleep", "poll", "select", "epoll_wait", "pause", "sigsuspend"};
static const char *call(int k, int sig) {
  int p[2], st = 0, e; char c; long r; pid_t kid = 0;
  if (k == RECV || k == RECVTO) socketpair(AF_UNIX, SOCK_STREAM, 0, p); else if (pipe(p) < 0) return "no pipe";
  if (k == RECVTO) { struct timeval tv = {60, 0}; setsockopt(p[0], SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof tv); }
  if (k == WAIT && !(kid = fork())) { while (read(p[0], &c, 1) != 1) ; _exit(5); }
  pid_t h = poke(sig, k <= WAIT ? p[1] : -1);
  struct timespec ts = {60, 0}; struct timeval tv = {60, 0}; sigset_t none; sigemptyset(&none); struct epoll_event ev; int ep = epoll_create1(0);
  switch (k) {
  case READ: r = read(p[0], &c, 1); break;
  case RECV: case RECVTO: r = recv(p[0], &c, 1, 0); break;
  case WAIT: r = waitpid(kid, &st, 0); break;
  case SLEEP: r = nanosleep(&ts, 0); break;
  case POLL: r = poll(0, 0, 60000); break;
  case SELECT: r = select(0, 0, 0, 0, &tv); break;
  case EPOLL: r = epoll_wait(ep, &ev, 1, 60000); break;
  case PAUSE: r = pause(); break;
  default: r = sigsuspend(&none); break;
  }
  e = errno; reap(h); if (kid && r < 0) reap(kid); close(ep); close(p[0]); close(p[1]);
  char *b = buf(); if (r < 0) snprintf(b, 64, "%s", en(e)); else if (k == WAIT) snprintf(b, 64, "%s", ws(st)); else snprintf(b, 64, "%ld", r);
  return b;
}
static void restarts(void) {
  P("== restarts and interruptions\n");
  for (int ra = 0; ra < 2; ra++) {
    act(SIGUSR1, h_got, ra ? SA_RESTART : 0);
    for (int k = 0; k < NCALL; k++) { got = 0; const char *res = call(k, SIGUSR1); P("%s, %s: %s, handler ran %d\n", names[k], ra ? "SA_RESTART" : "no SA_RESTART", res, (int)got); }
  }
  act(SIGUSR1, SIG_DFL, 0);
  pid_t k = fork();
  if (!k) {
    int p[2]; char c; long r; int e; pid_t h; if (pipe(p) < 0) _exit(1);
    h = poke(0, p[1]); r = read(p[0], &c, 1); e = errno; reap(h); P("read across a stop and a continue: %s\n", r == 1 ? "one byte" : en(e));
    struct timespec ts = {0, 400000000}; h = poke(0, -1); r = nanosleep(&ts, 0); e = errno; reap(h); P("nanosleep across a stop and a continue: %s\n", r == 0 ? "completed" : en(e));
    act(SIGUSR2, SIG_IGN, 0); h = poke(SIGUSR2, p[1]); r = read(p[0], &c, 1); e = errno; reap(h); P("read while an ignored signal comes: %s\n", r == 1 ? "one byte" : en(e));
    act(SIGCONT, h_got, 0); got = 0; h = poke(0, p[1]); r = read(p[0], &c, 1); e = errno; reap(h);
    P("read across a stop and a continue with a SIGCONT handler: %s, handler ran %d\n", r == 1 ? "one byte" : en(e), (int)got);
    _exit(0);
  }
  reap(k);
}
static void chld(void) {
  P("== SIGCHLD and what the parent sees\n");
  sigset_t m; sigemptyset(&m); sigaddset(&m, SIGCHLD); sigprocmask(SIG_BLOCK, &m, 0);
  siginfo_t si, wi; struct timespec w = {10, 0}, z = {0, 0}, q = {0, 300000000}; int st, s, e; long r;
  pid_t k = fork(); if (!k) _exit(3);
  s = sigtimedwait(&m, &si, &w); memset(&wi, 0, sizeof wi); waitid(P_PID, k, &wi, WEXITED | WNOWAIT); char zs = state(k);
  P("default: %s %s status %d; a zombie until waited %s; waitid WNOWAIT %s; then %s\n", sn(s), cn(s, si.si_code), si.si_status, yes(zs == 'Z'), cn(SIGCHLD, wi.si_code), reap(k));
  signal(SIGCHLD, SIG_IGN); k = fork(); if (!k) _exit(0);
  r = waitpid(-1, &st, 0); e = errno; P("SIG_IGN: wait answers %s\n", r < 0 ? en(e) : "a status");
  while (sigtimedwait(&m, &si, &z) > 0) ;
  act(SIGCHLD, h_got, SA_NOCLDWAIT); k = fork(); if (!k) _exit(0);
  r = waitpid(-1, &st, 0); e = errno; s = sigtimedwait(&m, &si, &w);
  P("SA_NOCLDWAIT with a handler: wait answers %s; %s still sent with %s\n", r < 0 ? en(e) : "a status", sn(s), cn(s, si.si_code));
  for (int nostop = 0; nostop < 2; nostop++) {
    act(SIGCHLD, h_got, nostop ? SA_NOCLDSTOP : 0);
    k = fork(); if (!k) for (;;) pause();
    kill(k, SIGSTOP); waitpid(k, &st, WUNTRACED); const char *a = ws(st); int s1 = sigtimedwait(&m, &si, nostop ? &q : &w); int c1 = si.si_code, x1 = si.si_status;
    kill(k, SIGCONT); memset(&wi, 0, sizeof wi); waitid(P_PID, k, &wi, WCONTINUED); int s2 = sigtimedwait(&m, &si, nostop ? &q : &w); int c2 = si.si_code;
    kill(k, SIGKILL); const char *b = reap(k); int s3 = sigtimedwait(&m, &si, &w);
    P("%s: %s, %s %s %s; waitid WCONTINUED %s, %s %s; SIGKILL: %s, %s %s\n", nostop ? "SA_NOCLDSTOP" : "no SA_NOCLDSTOP", a, sn(s1), s1 > 0 ? cn(s1, c1) : "-", s1 > 0 ? sn(x1) : "-",
      cn(SIGCHLD, wi.si_code), sn(s2), s2 > 0 ? cn(s2, c2) : "-", b, sn(s3), s3 > 0 ? cn(s3, si.si_code) : "-");
  }
  act(SIGCHLD, SIG_DFL, 0); sigprocmask(SIG_UNBLOCK, &m, 0);
  P("== process groups\n");
  int p[2]; char c;
  for (int t = 0; t < 3; t++) {
    if (pipe(p) < 0) return;
    k = fork();
    if (!k) { if (t) setsid(); else setpgid(0, 0); act(SIGRTMIN + 1, h_exit7, 0); if (write(p[1], "x", 1) < 0) _exit(1); for (;;) pause(); }
    if (read(p[0], &c, 1) < 0) return; close(p[0]); close(p[1]);
    kill(k, t == 2 ? SIGSTOP : SIGTSTP); kill(k, SIGRTMIN + 1); waitpid(k, &st, WUNTRACED); const char *a = ws(st);
    const char *b = "-"; if (WIFSTOPPED(st)) { kill(k, SIGCONT); b = reap(k); }
    P("%s, then a real-time signal whose handler exits 7: %s; continued: %s\n", t == 0 ? "SIGTSTP to a group of the session" : t == 1 ? "SIGTSTP to an orphaned group" : "SIGSTOP to an orphaned group", a, b);
  }
  pid_t a = fork(); if (!a) for (;;) pause();
  pid_t b = fork(); if (!b) for (;;) pause();
  long r1 = setpgid(a, a); const char *e1 = R(r1); long r2 = setpgid(b, a); const char *e2 = R(r2); long r3 = kill(-a, SIGTERM); const char *e3 = R(r3);
  const char *ra = reap(a), *rb = reap(b);
  P("setpgid of two children into one group %s %s; kill of the group %s: %s, %s\n", e1, e2, e3, ra, rb);
  if (pipe2(p, O_CLOEXEC) < 0) return;
  k = fork(); if (!k) { execl("/bin/sleep", "sleep", "100", (char *)0); _exit(127); }
  close(p[1]); if (read(p[0], &c, 1) < 0) return; close(p[0]);
  r1 = setpgid(k, k); e1 = R(r1); kill(k, SIGKILL); reap(k);
  if (pipe(p) < 0) return;
  pid_t sid = fork(); if (!sid) { setsid(); if (write(p[1], "x", 1) < 0) _exit(1); for (;;) pause(); }
  if (read(p[0], &c, 1) < 0) return; close(p[0]); close(p[1]);
  r2 = setpgid(0, sid); e2 = R(r2); kill(sid, SIGKILL); reap(sid);
  k = fork(); if (!k) { setpgid(0, 0); _exit(setsid() < 0 ? errno : 0); }
  waitpid(k, &st, 0); r3 = kill(-0x7ffffff0, 0); e3 = R(r3);
  P("setpgid after its exec %s; into a group of another session %s; setsid of a group leader %s; kill of no group %s\n", e1, e2, WEXITSTATUS(st) ? en(WEXITSTATUS(st)) : "ok", e3);
}
static void pipes(void) {
  P("== SIGPIPE\n");
  int p[2], sv[2], s; long r; siginfo_t si; struct timespec z = {0, 0}; sigset_t m; sigemptyset(&m); sigaddset(&m, SIGPIPE);
  if (pipe(p) < 0) return; close(p[0]);
  pid_t k = fork(); if (!k) { if (write(p[1], "x", 1) < 0) _exit(1); _exit(0); }
  P("write with no reader, default: %s\n", reap(k));
  signal(SIGPIPE, SIG_IGN); r = write(p[1], "x", 1); P("ignored: %s\n", R(r)); signal(SIGPIPE, SIG_DFL);
  sigprocmask(SIG_BLOCK, &m, 0); r = write(p[1], "x", 1); const char *e = R(r); memset(&si, 0, sizeof si); s = sigtimedwait(&m, &si, &z);
  P("blocked: %s, then %s pending with %s from itself %s\n", e, sn(s), cn(s, si.si_code), yes(si.si_pid == getpid())); close(p[1]);
  socketpair(AF_UNIX, SOCK_STREAM, 0, sv); close(sv[1]);
  r = send(sv[0], "x", 1, MSG_NOSIGNAL); e = R(r); s = sigtimedwait(&m, &si, &z); P("send to a closed peer with MSG_NOSIGNAL: %s, signal %s\n", e, sn(s));
  r = send(sv[0], "x", 1, 0); e = R(r); s = sigtimedwait(&m, &si, &z); P("send to a closed peer: %s, signal %s\n", e, sn(s));
  close(sv[0]); sigprocmask(SIG_UNBLOCK, &m, 0);
}
static int burn(int sig) {
  struct timespec a, b; sigset_t p; clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &a);
  for (;;) { for (volatile int i = 0; i < 200000; i++) ; sigpending(&p); if (sigismember(&p, sig)) return 1;
    clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &b); if (b.tv_sec - a.tv_sec > 20) return 0; }
}
static void timers(void) {
  P("== POSIX and interval timers\n");
  int rt = SIGRTMIN + 4, s, id = -1; long r; siginfo_t si; struct timespec w = {10, 0}, z = {0, 0}, q = {0, 50000000}, hz = {0, 100000000};
  sigset_t m; sigemptyset(&m); sigaddset(&m, rt); sigaddset(&m, SIGALRM); sigaddset(&m, SIGVTALRM); sigaddset(&m, SIGPROF); sigprocmask(SIG_BLOCK, &m, 0);
  struct sigevent ev; memset(&ev, 0, sizeof ev); ev.sigev_notify = SIGEV_SIGNAL; ev.sigev_signo = rt; ev.sigev_value.sival_int = 77;
  r = syscall(SYS_timer_create, CLOCK_MONOTONIC, &ev, &id); const char *cr = R(r);
  struct itimerspec its = {{0, 0}, {0, 20000000}}, cur; syscall(SYS_timer_settime, id, 0, &its, 0);
  memset(&si, 0, sizeof si); s = sigtimedwait(&m, &si, &w);
  P("one-shot timer: create %s, %s %s value %d, its own id %s\n", cr, sn(s), cn(s, si.si_code), si.si_value.sival_int, yes(si.si_timerid == id));
  its.it_interval.tv_nsec = its.it_value.tv_nsec = 1000000; syscall(SYS_timer_settime, id, 0, &its, 0); nanosleep(&hz, 0);
  s = sigtimedwait(&m, &si, &w); long ov = syscall(SYS_timer_getoverrun, id);
  P("1 ms timer taken after 100 ms: %s, overrun above 10 %s, timer_getoverrun agrees %s\n", sn(s), yes(si.si_overrun > 10), yes(ov == si.si_overrun));
  syscall(SYS_timer_delete, id); while (sigtimedwait(&m, &si, &z) > 0) ;
  ev.sigev_notify = SIGEV_NONE; syscall(SYS_timer_create, CLOCK_MONOTONIC, &ev, &id);
  its = (struct itimerspec){{0, 0}, {10, 0}}; syscall(SYS_timer_settime, id, 0, &its, 0); syscall(SYS_timer_gettime, id, &cur); s = sigtimedwait(&m, &si, &q);
  P("SIGEV_NONE: counts down %s, signal %s\n", yes(cur.it_value.tv_sec >= 5 && cur.it_value.tv_sec < 10), sn(s)); syscall(SYS_timer_delete, id);
  struct itimerval iv = {{0, 0}, {0, 20000}}, off = {{0, 0}, {0, 0}}; setitimer(ITIMER_REAL, &iv, 0); s = sigtimedwait(&m, &si, &w);
  P("ITIMER_REAL: %s %s\n", sn(s), cn(s, si.si_code));
  unsigned a1 = alarm(5), a2 = alarm(0); P("alarm(5) then alarm(0): %u then %u\n", a1, a2);
  int which[] = {ITIMER_VIRTUAL, ITIMER_PROF}, sig[] = {SIGVTALRM, SIGPROF};
  for (int i = 0; i < 2; i++) {
    iv.it_value.tv_usec = 10000; setitimer(which[i], &iv, 0); int f = burn(sig[i]); memset(&si, 0, sizeof si); s = f ? sigtimedwait(&m, &si, &z) : -1;
    setitimer(which[i], &off, 0); P("%s: %s %s\n", i ? "ITIMER_PROF" : "ITIMER_VIRTUAL", sn(s), s > 0 ? cn(s, si.si_code) : "-");
  }
  clockid_t cl[] = {CLOCK_PROCESS_CPUTIME_ID, CLOCK_THREAD_CPUTIME_ID};
  for (int i = 0; i < 2; i++) {
    ev.sigev_notify = SIGEV_SIGNAL; ev.sigev_value.sival_int = 80 + i; r = syscall(SYS_timer_create, cl[i], &ev, &id); const char *c2 = R(r);
    its = (struct itimerspec){{0, 0}, {0, 10000000}}; syscall(SYS_timer_settime, id, 0, &its, 0); int f = burn(rt); memset(&si, 0, sizeof si); s = f ? sigtimedwait(&m, &si, &z) : -1;
    P("a timer on the %s CPU clock: create %s, %s %s value %d\n", i ? "thread's" : "process's", c2, sn(s), s > 0 ? cn(s, si.si_code) : "-", si.si_value.sival_int); syscall(SYS_timer_delete, id);
  }
  while (sigtimedwait(&m, &si, &z) > 0) ;
  sigprocmask(SIG_UNBLOCK, &m, 0);
}
static void hterm(int s) {}
static int show(const char *when) {
  sigset_t b, p; struct sigaction a, t; stack_t ss; sigprocmask(SIG_BLOCK, 0, &b); sigpending(&p); sigaltstack(0, &ss); sigaction(SIGHUP, 0, &a); sigaction(SIGTERM, 0, &t);
#define DISP(x) ((x).sa_handler == SIG_IGN ? "ignored" : (x).sa_handler == SIG_DFL ? "default" : "caught")
  P("%s: USR2 blocked %s, USR2 pending %s, HUP %s, TERM %s, alternate stack %s\n", when, yes(sigismember(&b, SIGUSR2)), yes(sigismember(&p, SIGUSR2)), DISP(a), DISP(t), ss.ss_flags & SS_DISABLE ? "off" : "on");
  return 0;
}
static void forkexec(const char *self) {
  P("== the mask and dispositions across fork and exec\n");
  mask(SIG_BLOCK, SIGUSR2, 0); signal(SIGHUP, SIG_IGN); act(SIGTERM, hterm, 0); raise(SIGUSR2);
  alt = malloc(ALT); stack_t ss = {.ss_sp = alt, .ss_size = ALT, .ss_flags = 0}; sigaltstack(&ss, 0);
  show("before fork");
  pid_t k = fork(); if (!k) { show("after fork"); _exit(0); } reap(k);
  k = fork(); if (!k) { raise(SIGUSR2); execl(self, self, "show", (char *)0); _exit(127); } reap(k);
  sigset_t m; sigemptyset(&m); sigaddset(&m, SIGUSR2); struct timespec z = {0, 0}; siginfo_t si; sigtimedwait(&m, &si, &z);
  sigprocmask(SIG_UNBLOCK, &m, 0); signal(SIGHUP, SIG_DFL); signal(SIGTERM, SIG_DFL); ss.ss_flags = SS_DISABLE; sigaltstack(&ss, 0);
}
static void pidfds(void) {
  P("== pidfds\n");
  pid_t k = fork(); if (!k) for (;;) pause();
  int fd = syscall(SYS_pidfd_open, k, 0); const char *o = R(fd); struct pollfd q = {fd, POLLIN, 0}; int before = poll(&q, 1, 0);
  long r = syscall(SYS_pidfd_send_signal, fd, SIGTERM, 0, 0); const char *sr = R(r); int after = poll(&q, 1, 10000);
  siginfo_t si; memset(&si, 0, sizeof si); r = waitid((idtype_t)P_PIDFD, fd, &si, WEXITED); const char *wr = R(r);
  P("pidfd_open of a child %s, readable while it runs %d, pidfd_send_signal %s, readable once it ended %d, waitid P_PIDFD %s %s %s\n", o, before, sr, after, wr, cn(SIGCHLD, si.si_code), sn(si.si_status));
  r = syscall(SYS_pidfd_send_signal, fd, SIGTERM, 0, 0); P("a signal through it after the wait: %s\n", R(r)); close(fd);
  long a = syscall(SYS_pidfd_open, 0x7ffffff0, 0); const char *ea = R(a); long b = syscall(SYS_pidfd_open, -1, 0); const char *eb = R(b);
  long c = syscall(SYS_pidfd_open, getpid(), 1); const char *ec = R(c); P("pidfd_open of no process %s, of -1 %s, with flag 1 %s\n", ea, eb, ec);
  k = fork(); if (!k) for (;;) pause();
  char path[64]; snprintf(path, sizeof path, "/proc/%d", k); int dfd = open(path, O_RDONLY | O_DIRECTORY);
  r = syscall(SYS_pidfd_send_signal, dfd, SIGTERM, 0, 0); const char *pr = R(r); if (r < 0) kill(k, SIGTERM);
  P("pidfd_send_signal through an open /proc/<pid> directory: %s, the child %s\n", pr, reap(k)); close(dfd);
  int rt = SIGRTMIN + 5, me = syscall(SYS_pidfd_open, getpid(), 0); sigset_t m; sigemptyset(&m); sigaddset(&m, rt); sigprocmask(SIG_BLOCK, &m, 0);
  siginfo_t in; memset(&in, 0, sizeof in); in.si_signo = rt; in.si_code = SI_QUEUE; in.si_pid = getpid(); in.si_uid = getuid(); in.si_value.sival_int = 9;
  r = syscall(SYS_pidfd_send_signal, me, rt, &in, 0); const char *s1 = R(r); struct timespec z = {0, 0}; memset(&si, 0, sizeof si); int s = sigtimedwait(&m, &si, &z);
  P("to itself with a siginfo of SI_QUEUE: %s, taken %s %s value %d\n", s1, sn(s), cn(s, si.si_code), si.si_value.sival_int);
  k = fork(); if (!k) for (;;) pause();
  int kf = syscall(SYS_pidfd_open, k, 0); in.si_signo = SIGTERM; in.si_code = SI_USER; r = syscall(SYS_pidfd_send_signal, kf, SIGTERM, &in, 0); const char *fr = R(r);
  kill(k, SIGKILL); P("a forged SI_USER siginfo to a child: %s, the child %s\n", fr, reap(k)); close(kf); close(me); sigprocmask(SIG_UNBLOCK, &m, 0);
}
int main(int argc, char **argv) {
  setvbuf(stdout, 0, _IOLBF, 0);
  if (argc > 1 && !strcmp(argv[1], "show")) return show("after exec");
  /* What the launcher left (ignored or blocked signals) is not the question: start from the defaults. */
  sigset_t all; sigemptyset(&all); sigprocmask(SIG_SETMASK, &all, 0);
  for (int i = 1; i < 65; i++) if (i != SIGKILL && i != SIGSTOP) signal(i, SIG_DFL);
  if (argc > 2) { nodump(); kill(getpid(), atoi(argv[2])); return 0; }
  queues(); faults(); restarts(); chld(); pipes(); timers(); forkexec(argv[0]); pidfds();
  return 0;
}
C
gcc -w -O0 -o "$d/s" "$d/s.c" || exit 1
"$d/s"; echo "rc=$?"
echo "== deaths by a signal as the shell reports them"
# The helper mode of the program resets the signal to its default before it sends it to itself.
for s in TERM KILL INT QUIT SEGV USR1 ALRM; do
  { "$d/s" die "$(kill -l "$s")"; } 2>/dev/null; rc=$?; echo "$s: status $rc, kill -l names $(kill -l $rc)"
done
# env --default-signal undoes a disposition the launcher may have left ignored.
env --default-signal=PIPE yes | head -1 >/dev/null; echo "yes | head -1: ${PIPESTATUS[*]}"
{ timeout -s TERM 0.2 env --default-signal=TERM sleep 30; } 2>/dev/null; echo "timeout -s TERM: $?"
{ timeout --preserve-status -s TERM 0.2 env --default-signal=TERM sleep 30; } 2>/dev/null; echo "timeout --preserve-status -s TERM: $?"
{ timeout --preserve-status -s KILL 0.2 sleep 30; } 2>/dev/null; echo "timeout --preserve-status -s KILL: $?"
echo "== traps"
env --default-signal bash <<'SH'
trap '' USR1; bash -c 'trap -p USR1; trap "echo caught" USR1; trap -p USR1'; trap - USR1
trap 'echo trapped USR1' USR1; kill -USR1 $$; echo "after the kill"; trap - USR1
(trap 'echo subshell caught TERM; exit 3' TERM; kill -TERM $BASHPID; echo not reached); echo "subshell status $?"
SH
