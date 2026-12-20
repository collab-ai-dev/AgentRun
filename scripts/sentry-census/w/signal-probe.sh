# census: compare=output
# Signals as programs meet them, every line a verdict that does not depend on timing, so the native
# output is the expected one: the queue of real-time signals (in order of number, and of value within
# one number) and the merge of a standard one; faults and their codes, handled on an alternate stack
# and left by siglongjmp, a stack overflow included, and a thousand in a row; SA_RESTART and an
# interrupted read and sleep; sigwaitinfo, sigtimedwait, signalfd and sigsuspend; a stop and a
# continue as the parent sees them, and waitid's WNOWAIT; SA_NOCLDWAIT and an ignored SIGCHLD; a
# process group; SIGPIPE; POSIX timers to the process and to one thread, an overrun while blocked,
# and the interval timers of CPU time; the mask and dispositions across exec; a pidfd; deaths by a
# signal and a kill of a stopped process; then the shell's traps, waits and timeout statuses.
set -e
d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT
cat > "$d/s.c" <<'C'
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <pthread.h>
#include <setjmp.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/resource.h>
#include <sys/signalfd.h>
#include <sys/syscall.h>
#include <sys/time.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#define P printf
static const char *en(int e) { const char *s = strerrorname_np(e); return s ? s : "E?"; }
static char abuf[8][32];
static int abi;
static const char *ab(int s) { /* SIGUSR2 and the like */
  char *b = abuf[abi++ & 7];
  const char *a = sigabbrev_np(s);
  snprintf(b, 32, "SIG%s", a ? a : "?");
  return b;
}
static void act(int s, void (*h)(int), int flags) {
  struct sigaction sa;
  memset(&sa, 0, sizeof sa);
  sa.sa_handler = h;
  sa.sa_flags = flags;
  sigaction(s, &sa, NULL);
}
static void actinfo(int s, void (*h)(int, siginfo_t *, void *), int flags, int fullmask) {
  struct sigaction sa;
  memset(&sa, 0, sizeof sa);
  sa.sa_sigaction = h;
  sa.sa_flags = SA_SIGINFO | flags;
  if (fullmask) sigfillset(&sa.sa_mask);
  sigaction(s, &sa, NULL);
}
static void mask1(int how, int s) {
  sigset_t m;
  sigemptyset(&m);
  sigaddset(&m, s);
  sigprocmask(how, &m, NULL);
}
static double cpu(void) {
  struct timespec t;
  clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &t);
  return t.tv_sec + t.tv_nsec / 1e9;
}
static void msleep(int ms) {
  struct timespec t = {ms / 1000, (ms % 1000) * 1000000L};
  while (nanosleep(&t, &t) < 0 && errno == EINTR) {
  }
}
static int reap(pid_t p) {
  int st = 0;
  while (waitpid(p, &st, 0) < 0 && errno == EINTR) {
  }
  return st;
}

/* 1: the real-time queue */
static volatile int rt_n, rt_sig[128], rt_val[128], usr1_n;
static void h_rt(int s, siginfo_t *si, void *u) {
  (void)u;
  if (rt_n < 128) {
    rt_sig[rt_n] = s;
    rt_val[rt_n] = si->si_value.sival_int;
  }
  rt_n++;
}
static void h_usr1(int s) { (void)s; usr1_n++; }
static void queue(void) {
  sigset_t m;
  sigemptyset(&m);
  for (int k = 0; k < 4; k++) {
    actinfo(SIGRTMIN + k, h_rt, 0, 1);
    sigaddset(&m, SIGRTMIN + k);
  }
  act(SIGUSR1, h_usr1, 0);
  sigaddset(&m, SIGUSR1);
  sigprocmask(SIG_BLOCK, &m, NULL);
  for (int i = 0; i < 100; i++) {
    union sigval v = {.sival_int = i};
    sigqueue(getpid(), SIGRTMIN + 3 - (i % 4), v);
  }
  for (int i = 0; i < 10; i++) kill(getpid(), SIGUSR1);
  sigprocmask(SIG_UNBLOCK, &m, NULL);
  int bynum = 1, order = 1, n = rt_n < 128 ? rt_n : 128;
  for (int i = 1; i < n; i++) {
    if (rt_sig[i] < rt_sig[i - 1]) bynum = 0;
    if (rt_sig[i] == rt_sig[i - 1] && rt_val[i] <= rt_val[i - 1]) order = 0;
  }
  P("rt signals: %d delivered, by number %s, in order %s; SIGUSR1 sent 10, delivered %d\n", rt_n, bynum ? "yes" : "no",
    order ? "yes" : "no", usr1_n);
}

/* 2-10: faults on the alternate stack */
static sigjmp_buf jb;
static volatile int f_sig, f_code;
static void *volatile f_addr;
static void h_fault(int s, siginfo_t *si, void *u) {
  (void)u;
  f_sig = s;
  f_code = si->si_code;
  f_addr = si->si_addr;
  siglongjmp(jb, 1);
}
static const char *code(int s, int c) {
  if (s == SIGSEGV && c == SEGV_MAPERR) return "SEGV_MAPERR";
  if (s == SIGSEGV && c == SEGV_ACCERR) return "SEGV_ACCERR";
  if (s == SIGBUS && c == BUS_ADRERR) return "BUS_ADRERR";
  if (s == SIGFPE && c == FPE_INTDIV) return "FPE_INTDIV";
  if (s == SIGILL && c == ILL_ILLOPN) return "ILL_ILLOPN";
  if (s == SIGTRAP && c == SI_KERNEL) return "SI_KERNEL";
  if (s == SIGTRAP && c == TRAP_BRKPT) return "TRAP_BRKPT";
  return "other";
}
static const char *sigtext(int s) { return s ? strsignal(s) : "no signal"; }
static volatile char *volatile target;
static volatile int zero;
static void w_target(void) { *target = 1; }
static void r_target(void) { (void)*target; }
static void divide(void) { volatile int r = 10 / zero; (void)r; }
static void ud2(void) { __asm__ volatile("ud2"); }
static void int3(void) { __asm__ volatile("int3"); }
static int deep(int n) {
  volatile char b[1024];
  b[0] = (char)n;
  int r = deep(n + 1);
  b[1023] = (char)r;
  return b[0] + r;
}
static void overflow(void) { (void)deep(0); }
static int fault(void (*fn)(void)) {
  f_sig = 0;
  f_code = 0;
  f_addr = NULL;
  if (sigsetjmp(jb, 1) == 0) {
    fn();
    return 0;
  }
  return 1;
}
static void faults(void) {
  static char alt[64 * 1024];
  stack_t ss = {.ss_sp = alt, .ss_size = sizeof alt, .ss_flags = 0};
  sigaltstack(&ss, NULL);
  int sigs[] = {SIGSEGV, SIGBUS, SIGFPE, SIGILL, SIGTRAP};
  for (int i = 0; i < 5; i++) actinfo(sigs[i], h_fault, SA_ONSTACK | SA_NODEFER, 0);
  long pg = sysconf(_SC_PAGESIZE);

  char *ro = mmap(NULL, pg, PROT_READ, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
  target = ro + 8;
  fault(w_target);
  P("fault: write to a read-only page: %s %s, at the address %s\n", sigtext(f_sig), code(f_sig, f_code),
    f_addr == ro + 8 ? "yes" : "no");
  munmap(ro, pg);

  target = (volatile char *)16;
  fault(r_target);
  P("fault: read of an unmapped page: %s %s\n", sigtext(f_sig), code(f_sig, f_code));

  char path[] = "/tmp/sigprobe-XXXXXX";
  f_sig = 0;
  f_code = 0;
  int fd = mkstemp(path);
  if (fd >= 0) {
    unlink(path);
    if (ftruncate(fd, 16) == 0) {
      char *m = mmap(NULL, 2 * pg, PROT_READ, MAP_SHARED, fd, 0);
      if (m != MAP_FAILED) {
        target = m + pg + 1;
        fault(r_target);
        munmap(m, 2 * pg);
      }
    }
    close(fd);
  }
  P("fault: past the end of a mapped file: %s %s\n", sigtext(f_sig), code(f_sig, f_code));

  fault(divide);
  P("fault: integer division by zero: %s %s\n", sigtext(f_sig), code(f_sig, f_code));
  fault(ud2);
  P("fault: ud2: %s %s\n", sigtext(f_sig), code(f_sig, f_code));
  fault(int3);
  P("fault: int3: %s %s\n", sigtext(f_sig), code(f_sig, f_code));

  struct rlimit st = {8 << 20, 8 << 20};
  struct rlimit old;
  getrlimit(RLIMIT_STACK, &old);
  if (old.rlim_max != RLIM_INFINITY && old.rlim_max < st.rlim_max) st.rlim_cur = st.rlim_max = old.rlim_max;
  setrlimit(RLIMIT_STACK, &st);
  fault(overflow);
  P("fault: stack overflow on the alternate stack: %s\n", sigtext(f_sig));

  target = (volatile char *)16;
  int n = 0;
  for (int i = 0; i < 1000; i++) n += fault(r_target);
  if (n != 1000) _exit(1);
  P("fault: 1000 faults handled in a row\n");
}

/* 11-13: restarts and interruptions */
static volatile int alarms;
static void h_alarm(int s) { (void)s; alarms++; }
static void restarts(void) {
  int p[2];
  char c;
  if (pipe(p) < 0) return;
  act(SIGALRM, h_alarm, SA_RESTART);
  alarms = 0;
  pid_t k = fork();
  if (k == 0) {
    msleep(300);
    if (write(p[1], "x", 1) < 0) _exit(1);
    _exit(0);
  }
  ualarm(100000, 0);
  long r = read(p[0], &c, 1);
  P("SA_RESTART: read %ld after %d alarm\n", r, alarms);
  reap(k);
  close(p[0]);
  close(p[1]);

  if (pipe(p) < 0) return;
  act(SIGALRM, h_alarm, 0);
  ualarm(50000, 0);
  r = read(p[0], &c, 1);
  P("no SA_RESTART: read %ld %s\n", r, r < 0 ? en(errno) : "data");
  close(p[0]);
  close(p[1]);

  struct timespec req = {2, 0}, rem = {0, 0};
  ualarm(50000, 0);
  int e = clock_nanosleep(CLOCK_MONOTONIC, 0, &req, &rem);
  P("clock_nanosleep interrupted: %s, remaining over a second: %s\n", e ? en(e) : "0", rem.tv_sec >= 1 ? "yes" : "no");
  act(SIGALRM, SIG_DFL, 0);
}

/* 14-17: taking a signal synchronously */
static volatile int usr2_n;
static void h_usr2(int s) { (void)s; usr2_n++; }
static void synchronous(void) {
  sigset_t m;
  sigemptyset(&m);
  sigaddset(&m, SIGUSR2);
  sigprocmask(SIG_BLOCK, &m, NULL);
  union sigval v = {.sival_int = 7};
  sigqueue(getpid(), SIGUSR2, v);
  siginfo_t si;
  memset(&si, 0, sizeof si);
  int s = sigwaitinfo(&m, &si);
  if (s > 0)
    P("sigwaitinfo: %s value %d code %s uid %s\n", ab(s), si.si_value.sival_int,
      si.si_code == SI_QUEUE ? "SI_QUEUE" : "other", si.si_uid == getuid() ? "own" : "other");
  else
    P("sigwaitinfo: %s\n", en(errno));

  struct timespec t = {0, 50000000};
  s = sigtimedwait(&m, &si, &t);
  P("sigtimedwait with none pending: %s\n", s < 0 ? en(errno) : ab(s));

  int fd = signalfd(-1, &m, SFD_CLOEXEC);
  kill(getpid(), SIGUSR2);
  struct signalfd_siginfo fi;
  memset(&fi, 0, sizeof fi);
  long r = fd >= 0 ? read(fd, &fi, sizeof fi) : -1;
  if (r < 0)
    P("signalfd: %s\n", en(errno));
  else
    P("signalfd: %ld bytes, signal %s, code %s, pid %s\n", r, ab((int)fi.ssi_signo),
      fi.ssi_code == SI_USER ? "SI_USER" : "other", (pid_t)fi.ssi_pid == getpid() ? "own" : "other");
  if (fd >= 0) close(fd);

  act(SIGUSR2, h_usr2, 0);
  pid_t parent = getpid(), k = fork();
  if (k == 0) {
    msleep(50);
    kill(parent, SIGUSR2);
    _exit(0);
  }
  sigset_t none;
  sigemptyset(&none);
  int rs = sigsuspend(&none);
  P("sigsuspend: %d %s\n", rs, rs < 0 ? en(errno) : "");
  reap(k);
}

/* 18-23: children and their parent */
static void pauser(void) {
  for (;;) pause();
}
static void children(void) {
  pid_t k = fork();
  if (k == 0) pauser();
  int st;
  kill(k, SIGSTOP);
  waitpid(k, &st, WUNTRACED);
  if (WIFSTOPPED(st))
    P("stop: stopped by %s\n", strsignal(WSTOPSIG(st)));
  else
    P("stop: status %x\n", st);
  kill(k, SIGCONT);
  waitpid(k, &st, WCONTINUED);
  P("continue: %s\n", WIFCONTINUED(st) ? "continued" : "not continued");
  kill(k, SIGTERM);
  siginfo_t si;
  memset(&si, 0, sizeof si);
  if (waitid(P_PID, k, &si, WEXITED | WNOWAIT) == 0)
    P("waitid WNOWAIT: code %s, signal %s\n", si.si_code == CLD_KILLED ? "CLD_KILLED" : "other", strsignal(si.si_status));
  else
    P("waitid WNOWAIT: %s\n", en(errno));
  st = reap(k);
  if (WIFSIGNALED(st))
    P("then waitpid: signaled by %s\n", strsignal(WTERMSIG(st)));
  else
    P("then waitpid: status %x\n", st);

  act(SIGCHLD, SIG_DFL, SA_NOCLDWAIT);
  for (int i = 0; i < 5; i++)
    if (fork() == 0) _exit(0);
  msleep(100);
  int r = wait(NULL);
  P("SA_NOCLDWAIT: wait %s\n", r < 0 ? en(errno) : "reaped");
  act(SIGCHLD, SIG_DFL, 0);

  act(SIGCHLD, SIG_IGN, 0);
  for (int i = 0; i < 5; i++)
    if (fork() == 0) _exit(0);
  msleep(100);
  r = wait(NULL);
  P("SIGCHLD ignored: wait %s\n", r < 0 ? en(errno) : "reaped");
  act(SIGCHLD, SIG_DFL, 0);

  pid_t g[3];
  for (int i = 0; i < 3; i++) {
    g[i] = fork();
    if (g[i] == 0) {
      setpgid(0, i ? g[0] : 0);
      pauser();
    }
    setpgid(g[i], g[0]);
  }
  msleep(50);
  kill(-g[0], SIGTERM);
  int ended = 0;
  for (int i = 0; i < 3; i++) {
    st = reap(g[i]);
    ended += WIFSIGNALED(st) && WTERMSIG(st) == SIGTERM;
  }
  P("process group: %d of 3 ended by SIGTERM\n", ended);

  k = fork();
  if (k == 0) {
    int p[2];
    if (pipe(p) < 0) _exit(2);
    close(p[0]);
    if (write(p[1], "x", 1) < 0) _exit(3);
    _exit(0);
  }
  st = reap(k);
  if (WIFSIGNALED(st))
    P("SIGPIPE default: killed by %s\n", ab(WTERMSIG(st)));
  else
    P("SIGPIPE default: exit %d\n", WEXITSTATUS(st));

  act(SIGPIPE, SIG_IGN, 0);
  int p[2];
  if (pipe(p) == 0) {
    close(p[0]);
    long w = write(p[1], "x", 1);
    P("SIGPIPE ignored: write %s\n", w < 0 ? en(errno) : "ok");
    close(p[1]);
  }
  act(SIGPIPE, SIG_DFL, 0);
}

/* 24-27: timers */
static volatile int rt5_n, rt5_val, rt5_tid;
static void h_rt5(int s, siginfo_t *si, void *u) {
  (void)s;
  (void)u;
  rt5_val = si->si_value.sival_int;
  rt5_tid = gettid();
  rt5_n++;
}
static volatile int pauser_tid;
static void *pause_thread(void *a) {
  (void)a;
  pauser_tid = gettid();
  for (;;) pause();
  return NULL;
}
static volatile int vt_n, prof_n;
static void h_vt(int s) { (void)s; vt_n++; }
static void h_prof(int s) { (void)s; prof_n++; }
static void timers(void) {
  actinfo(SIGRTMIN + 5, h_rt5, 0, 0);
  timer_t t;
  struct sigevent ev;
  memset(&ev, 0, sizeof ev);
  ev.sigev_notify = SIGEV_SIGNAL;
  ev.sigev_signo = SIGRTMIN + 5;
  ev.sigev_value.sival_int = 42;
  if (timer_create(CLOCK_MONOTONIC, &ev, &t) == 0) {
    struct itimerspec its = {{0, 0}, {0, 20000000}};
    timer_settime(t, 0, &its, NULL);
    for (int i = 0; i < 100 && !rt5_n; i++) msleep(10);
    timer_delete(t);
  }
  if (rt5_n)
    P("timer_create: value %d\n", rt5_val);
  else
    P("timer_create: no signal\n");

  pthread_t th;
  if (pthread_create(&th, NULL, pause_thread, NULL) == 0) {
    for (int i = 0; i < 1000 && !pauser_tid; i++) msleep(1);
    mask1(SIG_BLOCK, SIGRTMIN + 5);
    int before = rt5_n;
    memset(&ev, 0, sizeof ev);
    ev.sigev_notify = SIGEV_THREAD_ID;
    ev._sigev_un._tid = pauser_tid;
    ev.sigev_signo = SIGRTMIN + 5;
    ev.sigev_value.sival_int = 43;
    if (timer_create(CLOCK_MONOTONIC, &ev, &t) == 0) {
      struct itimerspec its = {{0, 0}, {0, 20000000}};
      timer_settime(t, 0, &its, NULL);
      for (int i = 0; i < 100 && rt5_n == before; i++) msleep(10);
      timer_delete(t);
    }
    if (rt5_n != before)
      P("timer to a thread: value %d, the thread %s\n", rt5_val, rt5_tid == pauser_tid ? "yes" : "no");
    else
      P("timer to a thread: no signal\n");
    pthread_cancel(th);
    pthread_join(th, NULL);
    mask1(SIG_UNBLOCK, SIGRTMIN + 5);
  }

  sigset_t m6;
  sigemptyset(&m6);
  sigaddset(&m6, SIGRTMIN + 6);
  sigprocmask(SIG_BLOCK, &m6, NULL);
  memset(&ev, 0, sizeof ev);
  ev.sigev_notify = SIGEV_SIGNAL;
  ev.sigev_signo = SIGRTMIN + 6;
  int counted = 0;
  if (timer_create(CLOCK_MONOTONIC, &ev, &t) == 0) {
    struct itimerspec its = {{0, 1000000}, {0, 1000000}};
    timer_settime(t, 0, &its, NULL);
    msleep(100);
    siginfo_t si;
    if (sigwaitinfo(&m6, &si) > 0) counted = timer_getoverrun(t) > 10;
    timer_delete(t);
    struct timespec z = {0, 0};
    while (sigtimedwait(&m6, &si, &z) > 0) {
    }
  }
  P("timer overrun while blocked: %s\n", counted ? "counted" : "not counted");

  act(SIGVTALRM, h_vt, SA_RESTART);
  act(SIGPROF, h_prof, SA_RESTART);
  struct itimerval iv = {{0, 10000}, {0, 10000}}, off = {{0, 0}, {0, 0}};
  setitimer(ITIMER_VIRTUAL, &iv, NULL);
  setitimer(ITIMER_PROF, &iv, NULL);
  double c0 = cpu();
  while (cpu() - c0 < 0.3)
    for (volatile int i = 0; i < 200000; i++) {
    }
  setitimer(ITIMER_VIRTUAL, &off, NULL);
  setitimer(ITIMER_PROF, &off, NULL);
  P("ITIMER_VIRTUAL fired: %s; ITIMER_PROF fired: %s\n", vt_n > 5 ? "yes" : "no", prof_n > 5 ? "yes" : "no");
  act(SIGVTALRM, SIG_DFL, 0);
  act(SIGPROF, SIG_DFL, 0);
}

/* 28-31: exec, a pidfd, deaths */
static void h_quit(int s) { (void)s; }
static void ends(void) {
  pid_t k = fork();
  if (k == 0) {
    sigset_t m;
    sigemptyset(&m);
    sigaddset(&m, SIGUSR1);
    sigaddset(&m, SIGHUP);
    sigprocmask(SIG_SETMASK, &m, NULL);
    act(SIGINT, SIG_IGN, 0);
    act(SIGQUIT, h_quit, 0);
    execl("/bin/sh", "sh", "-c",
          "while read -r k v; do case $k in SigBlk:|SigIgn:) printf 'across exec: %s\\t%s\\n' \"$k\" \"$v\";; esac; "
          "done < /proc/$$/status",
          (char *)NULL);
    _exit(127);
  }
  reap(k);

  k = fork();
  if (k == 0) pauser();
  int pfd = (int)syscall(SYS_pidfd_open, k, 0);
  struct pollfd pp = {.fd = pfd, .events = POLLIN};
  P("pidfd: ready while alive %d\n", poll(&pp, 1, 0));
  P("pidfd_send_signal: %ld\n", syscall(SYS_pidfd_send_signal, pfd, SIGKILL, NULL, 0));
  P("pidfd: ready at the end %d\n", poll(&pp, 1, 5000));
  int st = reap(k);
  if (WIFSIGNALED(st) && WTERMSIG(st) == SIGKILL)
    P("pidfd: the child killed\n");
  else
    P("pidfd: the child status %x\n", st);
  if (pfd >= 0) close(pfd);

  int deaths[] = {SIGABRT, SIGSEGV, SIGTERM, SIGKILL, SIGQUIT};
  for (int i = 0; i < 5; i++) {
    k = fork();
    if (k == 0) {
      signal(deaths[i], SIG_DFL);
      sigset_t none;
      sigemptyset(&none);
      sigprocmask(SIG_SETMASK, &none, NULL);
      raise(deaths[i]);
      _exit(0);
    }
    st = reap(k);
    P("death by %s: signaled %d, core %d\n", strsignal(deaths[i]), WIFSIGNALED(st) ? 1 : 0, WCOREDUMP(st) ? 1 : 0);
  }

  k = fork();
  if (k == 0) {
    raise(SIGSTOP);
    _exit(0);
  }
  waitpid(k, &st, WUNTRACED);
  kill(k, SIGKILL);
  st = reap(k);
  P("kill of a stopped process: %s\n", WIFSIGNALED(st) && WTERMSIG(st) == SIGKILL ? "killed" : "not killed");
}

int main(void) {
  setvbuf(stdout, NULL, _IONBF, 0);
  struct rlimit z = {0, 0};
  setrlimit(RLIMIT_CORE, &z);
  for (int s = 1; s < NSIG; s++)
    if (s != SIGKILL && s != SIGSTOP) signal(s, SIG_DFL);
  sigset_t none;
  sigemptyset(&none);
  sigprocmask(SIG_SETMASK, &none, NULL);
  queue();
  faults();
  restarts();
  synchronous();
  children();
  timers();
  ends();
  return 0;
}
C
gcc -w -O1 -pthread -o "$d/s" "$d/s.c"
"$d/s"
echo "== the shell: a trap, a wait interrupted, a child's status"
bash -c 'trap "echo trapped USR1" USR1; sleep 2 & s=$!; (sleep 0.2; kill -USR1 $$) & wait $s; echo "wait status $?"; wait'
bash -c 'sleep 5 & p=$!; kill -TERM $p; wait $p; echo "status of a TERM: $?"'
bash -c 'timeout -s INT 0.2 sleep 5; echo "timeout INT: $?"; timeout 0.2 sleep 5; echo "timeout TERM: $?"'
