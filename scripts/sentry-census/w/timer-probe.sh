# census: compare=output
# Time as programs wait on it. Every line is a verdict with a margin that a loaded guest keeps, never
# a measured time: each blocking call with a timeout of 50 ms returns neither early (under 49 ms) nor
# past 3 s; a sleep that a signal interrupts tells what is left, and one across a stop and a continue
# completes; the CPU clock of each thread and of the process drive timers (one timer per thread on
# its own CPU clock, as Go's profiler sets them) and agree with getrusage; a new thread counts its
# CPU time, usage and switches from its own start; timerfd counts its expirations; hundreds of
# timerfds and POSIX timers at random times each fire once and never early; alarm; the monotonic
# clock never goes back, in a thread or between threads. Then Go: many sleeping goroutines, a ticker,
# timers reset and stopped, deadlines of a context and of a connection, and a CPU profile held to
# the CPU time used.
set -e
d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT
cat > "$d/t.c" <<'C'
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <linux/aio_abi.h>
#include <linux/futex.h>
#include <mqueue.h>
#include <netinet/in.h>
#include <poll.h>
#include <pthread.h>
#include <semaphore.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/epoll.h>
#include <sys/ipc.h>
#include <sys/resource.h>
#include <sys/select.h>
#include <sys/sem.h>
#include <sys/socket.h>
#include <sys/syscall.h>
#include <sys/time.h>
#include <sys/timerfd.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>
#ifndef SYS_epoll_pwait2
#define SYS_epoll_pwait2 441
#endif

#define P printf
#define MS 1000000L
static const char *en(int e) { const char *s = strerrorname_np(e); return s ? s : "E?"; }
static int64_t ns(clockid_t c) {
  struct timespec t;
  clock_gettime(c, &t);
  return (int64_t)t.tv_sec * 1000000000 + t.tv_nsec;
}
static int64_t mono(void) { return ns(CLOCK_MONOTONIC); }
static struct timespec ahead(clockid_t c, long add) {
  struct timespec t;
  clock_gettime(c, &t);
  t.tv_nsec += add;
  while (t.tv_nsec >= 1000000000) {
    t.tv_sec++;
    t.tv_nsec -= 1000000000;
  }
  return t;
}
static void msleep(int ms) {
  struct timespec t = {ms / 1000, (ms % 1000) * MS};
  while (nanosleep(&t, &t) < 0 && errno == EINTR) {
  }
}
static double tv(struct timeval t) { return t.tv_sec + t.tv_usec / 1e6; }
static double rcpu(int who) {
  struct rusage ru;
  getrusage(who, &ru);
  return tv(ru.ru_utime) + tv(ru.ru_stime);
}
static const char *yes(int b) { return b ? "yes" : "no"; }
static int64_t t0;
static void start(void) { t0 = mono(); }
/* r: the call's result, negative for an error whose number is e. */
static void report(const char *call, long r, int e) {
  int64_t el = mono() - t0;
  char a[32];
  if (r < 0)
    snprintf(a, sizeof a, "%s", en(e));
  else
    snprintf(a, sizeof a, "%ld", r);
  P("%-44s %s, %s\n", call, a, el < 49 * MS ? "EARLY" : el > 3000 * MS ? "LATE" : "on time");
}
static void report_e(const char *call, int e) { report(call, e ? -1 : 0, e); }
static long fx(volatile int *w, int op, int v, const struct timespec *t, int v3) {
  return syscall(SYS_futex, w, op, v, t, NULL, v3);
}

static sem_t taken, release;
static pthread_mutex_t held = PTHREAD_MUTEX_INITIALIZER;
static void *holder(void *a) {
  (void)a;
  pthread_mutex_lock(&held);
  sem_post(&taken);
  while (sem_wait(&release) < 0 && errno == EINTR) {
  }
  pthread_mutex_unlock(&held);
  return NULL;
}

static void waits(void) {
  struct timespec d50 = {0, 50 * MS}, abs;
  long r;
  int e;
  start();
  r = nanosleep(&d50, NULL);
  report("nanosleep", r, errno);
  start();
  e = clock_nanosleep(CLOCK_MONOTONIC, 0, &d50, NULL);
  report_e("clock_nanosleep MONOTONIC", e);
  abs = ahead(CLOCK_MONOTONIC, 50 * MS);
  start();
  e = clock_nanosleep(CLOCK_MONOTONIC, TIMER_ABSTIME, &abs, NULL);
  report_e("clock_nanosleep MONOTONIC TIMER_ABSTIME", e);
  abs = ahead(CLOCK_REALTIME, 50 * MS);
  start();
  e = clock_nanosleep(CLOCK_REALTIME, TIMER_ABSTIME, &abs, NULL);
  report_e("clock_nanosleep REALTIME TIMER_ABSTIME", e);
  abs = ahead(CLOCK_BOOTTIME, 50 * MS);
  start();
  e = clock_nanosleep(CLOCK_BOOTTIME, TIMER_ABSTIME, &abs, NULL);
  report_e("clock_nanosleep BOOTTIME TIMER_ABSTIME", e);

  int p[2];
  if (pipe(p) < 0) return;
  struct pollfd pf = {.fd = p[0], .events = POLLIN};
  start();
  r = poll(&pf, 1, 50);
  report("poll", r, errno);
  start();
  r = ppoll(&pf, 1, &d50, NULL);
  report("ppoll", r, errno);
  fd_set rs;
  FD_ZERO(&rs);
  FD_SET(p[0], &rs);
  struct timeval tv50 = {0, 50000};
  start();
  r = select(p[0] + 1, &rs, NULL, NULL, &tv50);
  report("select", r, errno);
  FD_ZERO(&rs);
  FD_SET(p[0], &rs);
  start();
  r = pselect(p[0] + 1, &rs, NULL, NULL, &d50, NULL);
  report("pselect", r, errno);
  int ep = epoll_create1(0);
  struct epoll_event ev = {.events = EPOLLIN}, evs[4];
  epoll_ctl(ep, EPOLL_CTL_ADD, p[0], &ev);
  start();
  r = epoll_wait(ep, evs, 4, 50);
  report("epoll_wait", r, errno);
  start();
  r = syscall(SYS_epoll_pwait2, ep, evs, 4, &d50, NULL, 8);
  report("epoll_pwait2", r, errno);
  close(ep);

  static volatile int w;
  start();
  r = fx(&w, FUTEX_WAIT, 0, &d50, 0);
  report("futex FUTEX_WAIT", r, errno);
  abs = ahead(CLOCK_MONOTONIC, 50 * MS);
  start();
  r = fx(&w, FUTEX_WAIT_BITSET, 0, &abs, FUTEX_BITSET_MATCH_ANY);
  report("futex FUTEX_WAIT_BITSET MONOTONIC", r, errno);
  abs = ahead(CLOCK_REALTIME, 50 * MS);
  start();
  r = fx(&w, FUTEX_WAIT_BITSET | FUTEX_CLOCK_REALTIME, 0, &abs, FUTEX_BITSET_MATCH_ANY);
  report("futex FUTEX_WAIT_BITSET REALTIME", r, errno);

  pthread_mutex_t m = PTHREAD_MUTEX_INITIALIZER;
  pthread_cond_t c = PTHREAD_COND_INITIALIZER;
  pthread_mutex_lock(&m);
  abs = ahead(CLOCK_REALTIME, 50 * MS);
  start();
  e = pthread_cond_timedwait(&c, &m, &abs);
  report_e("pthread_cond_timedwait", e);
  abs = ahead(CLOCK_MONOTONIC, 50 * MS);
  start();
  e = pthread_cond_clockwait(&c, &m, CLOCK_MONOTONIC, &abs);
  report_e("pthread_cond_clockwait MONOTONIC", e);
  pthread_mutex_unlock(&m);
  sem_t s;
  sem_init(&s, 0, 0);
  abs = ahead(CLOCK_REALTIME, 50 * MS);
  start();
  r = sem_timedwait(&s, &abs);
  report("sem_timedwait", r, errno);
  sem_init(&taken, 0, 0);
  sem_init(&release, 0, 0);
  pthread_t h;
  if (pthread_create(&h, NULL, holder, NULL) == 0) {
    while (sem_wait(&taken) < 0 && errno == EINTR) {
    }
    msleep(20);
    abs = ahead(CLOCK_REALTIME, 50 * MS);
    start();
    e = pthread_mutex_timedlock(&held, &abs);
    report_e("pthread_mutex_timedlock", e);
    if (e == 0) pthread_mutex_unlock(&held);
    sem_post(&release);
    pthread_join(h, NULL);
  }

  struct timeval rto = {0, 50000};
  struct sockaddr_in a = {.sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK)};
  char b[64];
  int u = socket(AF_INET, SOCK_DGRAM, 0);
  bind(u, (struct sockaddr *)&a, sizeof a);
  setsockopt(u, SOL_SOCKET, SO_RCVTIMEO, &rto, sizeof rto);
  start();
  r = recv(u, b, 16, 0);
  report("recv with SO_RCVTIMEO", r, errno);
  close(u);
  int l = socket(AF_INET, SOCK_STREAM, 0);
  bind(l, (struct sockaddr *)&a, sizeof a);
  listen(l, 4);
  setsockopt(l, SOL_SOCKET, SO_RCVTIMEO, &rto, sizeof rto);
  start();
  r = accept(l, NULL, NULL);
  report("accept with SO_RCVTIMEO", r, errno);
  if (r >= 0) close((int)r);
  close(l);

  uint64_t n;
  int tf = timerfd_create(CLOCK_MONOTONIC, 0);
  struct itimerspec its = {{0, 0}, {0, 50 * MS}};
  timerfd_settime(tf, 0, &its, NULL);
  start();
  r = read(tf, &n, 8) == 8 ? 0 : -1;
  report("read of a timerfd", r, errno);
  close(tf);
  tf = timerfd_create(CLOCK_REALTIME, 0);
  its.it_value = ahead(CLOCK_REALTIME, 50 * MS);
  timerfd_settime(tf, TFD_TIMER_ABSTIME, &its, NULL);
  start();
  r = read(tf, &n, 8) == 8 ? 0 : -1;
  report("read of a timerfd REALTIME TFD_TIMER_ABSTIME", r, errno);
  close(tf);

  sigset_t m9;
  sigemptyset(&m9);
  sigaddset(&m9, SIGRTMIN + 9);
  sigprocmask(SIG_BLOCK, &m9, NULL);
  start();
  r = sigtimedwait(&m9, NULL, &d50);
  report("sigtimedwait", r, errno);
  aio_context_t ctx = 0;
  if (syscall(SYS_io_setup, 4, &ctx) == 0) {
    struct io_event ie[1];
    start();
    r = syscall(SYS_io_getevents, ctx, 1, 1, ie, &d50);
    report("io_getevents of none", r, errno);
    syscall(SYS_io_destroy, ctx);
  } else {
    start();
    report("io_getevents of none", -1, errno);
  }
  char qn[64];
  snprintf(qn, sizeof qn, "/timer-probe-%d", getpid());
  struct mq_attr qa = {.mq_maxmsg = 4, .mq_msgsize = 16};
  mqd_t q = mq_open(qn, O_CREAT | O_RDWR, 0600, &qa);
  if (q != (mqd_t)-1) {
    abs = ahead(CLOCK_REALTIME, 50 * MS);
    start();
    r = mq_timedreceive(q, b, sizeof b, NULL, &abs);
    report("mq_timedreceive", r, errno);
    mq_close(q);
    mq_unlink(qn);
  } else {
    start();
    report("mq_timedreceive", -1, errno);
  }
  int sid = semget(IPC_PRIVATE, 1, IPC_CREAT | 0600);
  if (sid >= 0) {
    struct sembuf op = {0, -1, 0};
    start();
    r = semtimedop(sid, &op, 1, &d50);
    report("semtimedop", r, errno);
    semctl(sid, 0, IPC_RMID);
  } else {
    start();
    report("semtimedop", -1, errno);
  }
  close(p[0]);
  close(p[1]);
}

/* A sleep that a signal interrupts, and one across a stop. */
static pthread_t main_thread;
static void h_none(int s) { (void)s; }
static void *poker(void *a) {
  (void)a;
  msleep(100);
  pthread_kill(main_thread, SIGUSR1);
  return NULL;
}
static void interrupted(void) {
  struct sigaction sa;
  memset(&sa, 0, sizeof sa);
  sa.sa_handler = h_none;
  sigaction(SIGUSR1, &sa, NULL);
  main_thread = pthread_self();
  pthread_t t;
  struct timespec req = {2, 0}, rem = {0, 0};
  pthread_create(&t, NULL, poker, NULL);
  long r = nanosleep(&req, &rem);
  int e = errno;
  pthread_join(t, NULL);
  double left = rem.tv_sec + rem.tv_nsec / 1e9;
  P("nanosleep of 2 s, a signal at 100 ms: %s, the rest between 0.5 and 1.95 s %s\n", r < 0 ? en(e) : "0",
    yes(r < 0 && left > 0.5 && left <= 1.95));
  struct timespec abs = ahead(CLOCK_MONOTONIC, 2000 * MS);
  pthread_create(&t, NULL, poker, NULL);
  e = clock_nanosleep(CLOCK_MONOTONIC, TIMER_ABSTIME, &abs, NULL);
  pthread_join(t, NULL);
  P("clock_nanosleep TIMER_ABSTIME, a signal at 100 ms: %s\n", e ? en(e) : "0");

  pid_t k = fork();
  if (k == 0) {
    int64_t c0 = mono();
    struct timespec s300 = {0, 300 * MS};
    int rr = nanosleep(&s300, NULL);
    int64_t el = mono() - c0;
    _exit(rr == 0 && el >= 300 * MS && el < 3000 * MS ? 0 : 1);
  }
  msleep(50);
  kill(k, SIGSTOP);
  msleep(100);
  kill(k, SIGCONT);
  int st = 0;
  while (waitpid(k, &st, 0) < 0 && errno == EINTR) {
  }
  P("a sleep of 300 ms across SIGSTOP and SIGCONT completes: %s\n", yes(WIFEXITED(st) && WEXITSTATUS(st) == 0));
}

/* CPU clocks: a timer on each thread's own clock, one on the process's clock. */
static volatile int foreign;
static __thread int own_ticks;
static volatile long proc_ticks;
static void h_tick(int s, siginfo_t *si, void *u) {
  (void)s;
  (void)u;
  if (si->si_value.sival_int == gettid())
    own_ticks++;
  else
    __atomic_add_fetch(&foreign, 1, __ATOMIC_SEQ_CST);
}
static void h_ptick(int s, siginfo_t *si, void *u) {
  (void)s;
  (void)u;
  __atomic_add_fetch(&proc_ticks, 1 + si->si_overrun, __ATOMIC_SEQ_CST);
}
static double tcpu(void) { return ns(CLOCK_THREAD_CPUTIME_ID) / 1e9; }
struct spin {
  int ticks, ok;
  double cpu;
};
static void *spinner(void *a) {
  struct spin *s = a;
  clockid_t c;
  timer_t t;
  struct sigevent ev;
  memset(&ev, 0, sizeof ev);
  ev.sigev_notify = SIGEV_THREAD_ID;
  ev._sigev_un._tid = gettid();
  ev.sigev_signo = SIGRTMIN + 3;
  ev.sigev_value.sival_int = gettid();
  if (pthread_getcpuclockid(pthread_self(), &c) != 0 || timer_create(c, &ev, &t) != 0) return NULL;
  struct itimerspec its = {{0, 10 * MS}, {0, 10 * MS}};
  timer_settime(t, 0, &its, NULL);
  double c0 = tcpu();
  while (tcpu() - c0 < 0.3)
    for (volatile int i = 0; i < 20000; i++) {
    }
  timer_delete(t);
  s->ticks = own_ticks;
  s->cpu = tcpu();
  s->ok = 1;
  return NULL;
}
static void actinfo(int sig, void (*h)(int, siginfo_t *, void *)) {
  struct sigaction sa;
  memset(&sa, 0, sizeof sa);
  sa.sa_sigaction = h;
  sa.sa_flags = SA_SIGINFO | SA_RESTART;
  sigaction(sig, &sa, NULL);
}
static void cpuclocks(void) {
  actinfo(SIGRTMIN + 3, h_tick);
  actinfo(SIGRTMIN + 4, h_ptick);
  timer_t pt;
  struct sigevent ev;
  memset(&ev, 0, sizeof ev);
  ev.sigev_notify = SIGEV_SIGNAL;
  ev.sigev_signo = SIGRTMIN + 4;
  int have = timer_create(CLOCK_PROCESS_CPUTIME_ID, &ev, &pt) == 0;
  double r0 = rcpu(RUSAGE_SELF), p0 = ns(CLOCK_PROCESS_CPUTIME_ID) / 1e9;
  struct itimerspec its = {{0, 10 * MS}, {0, 10 * MS}}, off = {{0, 0}, {0, 0}};
  if (have) timer_settime(pt, 0, &its, NULL);
  struct spin s[4];
  pthread_t t[4];
  memset(s, 0, sizeof s);
  for (int i = 0; i < 4; i++) pthread_create(&t[i], NULL, spinner, &s[i]);
  for (int i = 0; i < 4; i++) pthread_join(t[i], NULL);
  if (have) {
    timer_settime(pt, 0, &off, NULL);
    timer_delete(pt);
  }
  double r1 = rcpu(RUSAGE_SELF), p1 = ns(CLOCK_PROCESS_CPUTIME_ID) / 1e9;
  int each = 1;
  double sum = 0;
  for (int i = 0; i < 4; i++) {
    each &= s[i].ok && s[i].ticks >= 15 && s[i].ticks <= 45;
    sum += s[i].cpu;
  }
  P("4 threads, a timer of 10 ms on each one's CPU clock over 300 ms of it: 15 to 45 ticks each %s, each to its own "
    "thread %s\n",
    yes(each), yes(foreign == 0));
  double used = p1 - p0, want = used / 0.01;
  P("a timer of 10 ms on the process's CPU clock: its ticks match the CPU time %s\n",
    yes(have && proc_ticks >= want / 2 && proc_ticks <= 1.5 * want + 2));
  double ru = r1 - r0, v[3] = {ru, used, sum};
  int agree = 1;
  for (int i = 0; i < 3; i++)
    for (int j = 0; j < 3; j++) {
      double hi = v[i] > v[j] ? v[i] : v[j], diff = v[i] > v[j] ? v[i] - v[j] : v[j] - v[i];
      if (diff > hi / 5) agree = 0;
    }
  P("getrusage, the process's CPU clock and the threads' own clocks agree within a fifth: %s\n", yes(agree));
}

/* A new thread counts from its start. */
static volatile int fired;
static volatile double fired_cpu;
static void h_fresh(int s) {
  (void)s;
  fired_cpu = tcpu();
  fired = 1;
}
struct fresh {
  double clock, rcpu;
  long nvcsw, status;
  int timer;
};
static long status_switches(void) {
  char b[4096];
  int fd = open("/proc/thread-self/status", O_RDONLY);
  if (fd < 0) return -1;
  long n = read(fd, b, sizeof b - 1);
  close(fd);
  if (n <= 0) return -1;
  b[n] = 0;
  char *q = strstr(b, "\nvoluntary_ctxt_switches:");
  return q ? atol(q + strlen("\nvoluntary_ctxt_switches:")) : -1;
}
static void *fresh_thread(void *a) {
  struct fresh *f = a;
  f->clock = tcpu();
  struct rusage ru;
  getrusage(RUSAGE_THREAD, &ru);
  f->rcpu = tv(ru.ru_utime) + tv(ru.ru_stime);
  f->nvcsw = ru.ru_nvcsw;
  f->status = status_switches();
  clockid_t c;
  timer_t t;
  struct sigevent ev;
  memset(&ev, 0, sizeof ev);
  ev.sigev_notify = SIGEV_THREAD_ID;
  ev._sigev_un._tid = gettid();
  ev.sigev_signo = SIGRTMIN + 8;
  if (pthread_getcpuclockid(pthread_self(), &c) != 0 || timer_create(c, &ev, &t) != 0) return NULL;
  struct itimerspec its = {{0, 0}, {0, 100 * MS}};
  timer_settime(t, TIMER_ABSTIME, &its, NULL);
  int64_t w0 = mono();
  while (!fired && mono() - w0 < 10000 * MS)
    for (volatile int i = 0; i < 20000; i++) {
    }
  timer_delete(t);
  f->timer = fired;
  return NULL;
}
static void fresh(void) {
  struct sigaction sa;
  memset(&sa, 0, sizeof sa);
  sa.sa_handler = h_fresh;
  sa.sa_flags = SA_RESTART;
  sigaction(SIGRTMIN + 8, &sa, NULL);
  struct fresh f;
  memset(&f, 0, sizeof f);
  f.status = -1;
  pthread_t t;
  pthread_create(&t, NULL, fresh_thread, &f);
  pthread_join(t, NULL);
  P("a new thread starts near 0: its CPU clock %s, getrusage of the thread %s, its switches %s and in status %s\n",
    yes(f.clock < 0.05), yes(f.rcpu < 0.05), yes(f.nvcsw < 50), yes(f.status >= 0 && f.status < 50));
  P("an absolute timer of 100 ms on a new thread's CPU clock fires after 80 to 300 ms of it: %s\n",
    yes(f.timer && fired_cpu >= 0.08 && fired_cpu <= 0.3));
}

/* timerfd and many timers at random times. */
static volatile int hits[500], posix_fired;
static void h_hit(int s, siginfo_t *si, void *u) {
  (void)s;
  (void)u;
  int i = si->si_value.sival_int;
  if (i >= 0 && i < 500 && hits[i]++ == 0) posix_fired++;
}
static volatile int alarmed;
static void h_alarm(int s) {
  (void)s;
  alarmed = 1;
}
static int64_t back;
static int64_t shared_max;
static void *reader(void *a) {
  (void)a;
  int64_t prev = 0, bad = 0;
  for (int i = 0; i < 200000; i++) {
    int64_t m = __atomic_load_n(&shared_max, __ATOMIC_SEQ_CST);
    int64_t t = mono();
    if (t < prev || t < m) bad++;
    prev = t;
    int64_t cur = __atomic_load_n(&shared_max, __ATOMIC_SEQ_CST);
    while (cur < t && !__atomic_compare_exchange_n(&shared_max, &cur, t, 0, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST)) {
    }
  }
  __atomic_add_fetch(&back, bad, __ATOMIC_SEQ_CST);
  return NULL;
}
static void timerfds(void) {
  int tf = timerfd_create(CLOCK_MONOTONIC, 0);
  struct itimerspec its = {{0, 10 * MS}, {0, 10 * MS}};
  uint64_t n = 0;
  int64_t arm = mono();
  timerfd_settime(tf, 0, &its, NULL);
  msleep(105);
  int64_t a = mono();
  long r = read(tf, &n, 8);
  int64_t b = mono();
  int64_t lo = (a - arm) / (10 * MS) - 1, hi = (b - arm) / (10 * MS) + 1;
  P("a timerfd of 10 ms counts its expirations: %s\n", yes(r == 8 && (int64_t)n >= lo && (int64_t)n <= hi));
  struct itimerspec one = {{0, 0}, {1, 0}}, cur;
  timerfd_settime(tf, 0, &one, NULL);
  timerfd_gettime(tf, &cur);
  int64_t left = (int64_t)cur.it_value.tv_sec * 1000000000 + cur.it_value.tv_nsec;
  P("timerfd_gettime: under what was set and near it %s\n", yes(left > 900 * MS && left <= 1000 * MS));
  close(tf);

  enum { N = 200 };
  int fds[N], ms[N], seen[N];
  int64_t armed[N];
  unsigned s = 7;
  int ep = epoll_create1(0), ok = 1, twice = 0, early = 0, got = 0;
  for (int i = 0; i < N; i++) {
    s = s * 1103515245u + 12345u;
    ms[i] = 1 + (int)((s >> 16) % 100);
    seen[i] = 0;
    fds[i] = timerfd_create(CLOCK_MONOTONIC, TFD_NONBLOCK);
    struct epoll_event ev = {.events = EPOLLIN, .data.u32 = (uint32_t)i};
    if (fds[i] < 0 || epoll_ctl(ep, EPOLL_CTL_ADD, fds[i], &ev) < 0) ok = 0;
  }
  for (int i = 0; i < N; i++) {
    struct itimerspec it = {{0, 0}, {ms[i] / 1000, (ms[i] % 1000) * MS}};
    armed[i] = mono();
    if (fds[i] >= 0) timerfd_settime(fds[i], 0, &it, NULL);
  }
  int64_t w0 = mono();
  while (got < N && mono() - w0 < 5000 * MS) {
    struct epoll_event evs[64];
    int k = epoll_wait(ep, evs, 64, 100);
    for (int j = 0; j < k; j++) {
      int i = (int)evs[j].data.u32;
      uint64_t c = 0;
      if (read(fds[i], &c, 8) != 8) continue;
      if (seen[i] || c != 1) twice = 1;
      if (!seen[i]) got++;
      seen[i] = 1;
      if (mono() - armed[i] < (int64_t)ms[i] * MS) early = 1;
    }
  }
  for (int i = 0; i < N; i++)
    if (fds[i] >= 0) close(fds[i]);
  close(ep);
  P("200 timerfds at random times through epoll: all fired %s, none twice %s, none early %s\n", yes(ok && got == N),
    yes(!twice), yes(!early));

  struct sigaction sa;
  memset(&sa, 0, sizeof sa);
  sa.sa_sigaction = h_hit;
  sa.sa_flags = SA_SIGINFO | SA_RESTART;
  sigaction(SIGRTMIN + 7, &sa, NULL);
  static timer_t pt[500];
  int made[500];
  s = 11;
  for (int i = 0; i < 500; i++) {
    s = s * 1103515245u + 12345u;
    int m = 1 + (int)((s >> 16) % 100);
    struct sigevent ev;
    memset(&ev, 0, sizeof ev);
    ev.sigev_notify = SIGEV_SIGNAL;
    ev.sigev_signo = SIGRTMIN + 7;
    ev.sigev_value.sival_int = i;
    made[i] = timer_create(CLOCK_MONOTONIC, &ev, &pt[i]) == 0;
    struct itimerspec it = {{0, 0}, {m / 1000, (m % 1000) * MS}};
    if (made[i]) timer_settime(pt[i], 0, &it, NULL);
  }
  w0 = mono();
  while (posix_fired < 500 && mono() - w0 < 5000 * MS) msleep(10);
  msleep(50);
  int each = 1, once = 1;
  for (int i = 0; i < 500; i++) {
    if (made[i]) timer_delete(pt[i]);
    each &= made[i] && hits[i] >= 1;
    once &= hits[i] <= 1;
  }
  P("500 POSIX timers at random times: each fired %s, each once %s\n", yes(each), yes(once));

  memset(&sa, 0, sizeof sa);
  sa.sa_handler = h_alarm;
  sigaction(SIGALRM, &sa, NULL);
  alarm(5);
  int64_t a0 = mono();
  unsigned before = alarm(1);
  while (!alarmed && mono() - a0 < 10000 * MS) pause();
  int64_t el = mono() - a0;
  P("alarm: the one before had %u s left; SIGALRM after 0.9 to 3 s %s\n", before,
    yes(alarmed && el > 900 * MS && el < 3000 * MS));

  pthread_t t[8];
  for (int i = 0; i < 8; i++) pthread_create(&t[i], NULL, reader, NULL);
  for (int i = 0; i < 8; i++) pthread_join(t[i], NULL);
  P("MONOTONIC never goes back, in a thread or between 8: %s\n", yes(back == 0));

  int64_t m = mono(), bt = ns(CLOCK_BOOTTIME);
  struct timespec rt;
  clock_gettime(CLOCK_REALTIME, &rt);
  time_t tt = time(NULL);
  struct timeval g;
  gettimeofday(&g, NULL);
  long lo2 = rt.tv_sec, hi2 = rt.tv_sec;
  if (tt < lo2) lo2 = tt;
  if (tt > hi2) hi2 = tt;
  if (g.tv_sec < lo2) lo2 = g.tv_sec;
  if (g.tv_sec > hi2) hi2 = g.tv_sec;
  P("BOOTTIME not behind MONOTONIC %s; REALTIME, time() and gettimeofday within 1 s %s\n", yes(bt >= m),
    yes(hi2 - lo2 <= 1));
  struct timespec r1 = {0, 0}, r2 = {0, 0};
  clock_getres(CLOCK_MONOTONIC, &r1);
  clock_getres(CLOCK_MONOTONIC_COARSE, &r2);
  P("clock_getres: MONOTONIC %ld ns, MONOTONIC_COARSE %ld ns\n", r1.tv_sec * 1000000000 + r1.tv_nsec,
    r2.tv_sec * 1000000000 + r2.tv_nsec);
}

int main(void) {
  setvbuf(stdout, NULL, _IONBF, 0);
  waits();
  interrupted();
  cpuclocks();
  fresh();
  timerfds();
  return 0;
}
C
gcc -w -O2 -pthread -o "$d/t" "$d/t.c" -lrt
"$d/t"
mkdir "$d/go"
printf 'module timerprobe\n\ngo 1.18\n' > "$d/go/go.mod"
cat > "$d/go/main.go" <<'GO'
package main

import (
	"context"
	"fmt"
	"math/rand"
	"net"
	"os"
	"os/exec"
	"regexp"
	"runtime/pprof"
	"strconv"
	"sync"
	"sync/atomic"
	"syscall"
	"time"
)

var sink int64

func sleeps() {
	start := time.Now()
	var early int64
	var wg sync.WaitGroup
	for i := 0; i < 10000; i++ {
		wg.Add(1)
		go func(i int) {
			defer wg.Done()
			r := rand.New(rand.NewSource(int64(i)))
			for k := 0; k < 5; k++ {
				d := time.Duration(1+r.Intn(20)) * time.Millisecond
				t0 := time.Now()
				time.Sleep(d)
				if time.Since(t0) < d {
					atomic.AddInt64(&early, 1)
				}
			}
		}(i)
	}
	wg.Wait()
	fmt.Println("go: 10000 goroutines, 5 sleeps each: early", atomic.LoadInt64(&early), "within 30 s",
		time.Since(start) < 30*time.Second)
}

func ticker() {
	start := time.Now()
	t := time.NewTicker(10 * time.Millisecond)
	end := time.After(200 * time.Millisecond)
	n := 0
loop:
	for {
		select {
		case <-t.C:
			n++
		case <-end:
			break loop
		}
	}
	t.Stop()
	want := int(time.Since(start) / (10 * time.Millisecond))
	fmt.Println("go: a ticker of 10 ms counts its ticks:", n >= want-2 && n <= want+1)
}

func resets() {
	var fired int64
	ts := make([]*time.Timer, 1000)
	for i := range ts {
		ts[i] = time.AfterFunc(time.Hour, func() { atomic.AddInt64(&fired, 1) })
	}
	for k := 0; k < 100; k++ {
		for _, t := range ts {
			t.Reset(time.Duration(10+k) * time.Millisecond)
		}
	}
	for i := 0; i < len(ts); i += 2 {
		ts[i].Stop()
	}
	time.Sleep(600 * time.Millisecond)
	fmt.Println("go: 1000 timers reset 100 times, half of them stopped: fired", atomic.LoadInt64(&fired))
}

func contextDeadline() {
	t0 := time.Now()
	ctx, cancel := context.WithTimeout(context.Background(), 50*time.Millisecond)
	defer cancel()
	<-ctx.Done()
	el := time.Since(t0)
	fmt.Println("go: a context of 50 ms:", ctx.Err(), el >= 50*time.Millisecond && el < 3*time.Second)
}

// dial gives one end of a TCP loopback connection whose peer accepts it and holds it for 3 s.
func dial() (net.Conn, error) {
	l, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		return nil, err
	}
	go func() {
		c, err := l.Accept()
		l.Close()
		if err == nil {
			time.Sleep(3 * time.Second)
			c.Close()
		}
	}()
	return net.Dial("tcp", l.Addr().String())
}

func readDeadline() {
	c, err := dial()
	if err != nil {
		fmt.Println("go: a read deadline of 50 ms:", err)
		return
	}
	defer c.Close()
	t0 := time.Now()
	c.SetReadDeadline(t0.Add(50 * time.Millisecond))
	_, err = c.Read(make([]byte, 1))
	el := time.Since(t0)
	ne, ok := err.(net.Error)
	fmt.Println("go: a read deadline of 50 ms:", ok && ne.Timeout(), el >= 50*time.Millisecond && el < 3*time.Second)
}

func movedDeadline() {
	c, err := dial()
	if err != nil {
		fmt.Println("go: a deadline moved during the read ends it:", err)
		return
	}
	defer c.Close()
	c.SetReadDeadline(time.Now().Add(time.Hour))
	go func() {
		time.Sleep(30 * time.Millisecond)
		c.SetReadDeadline(time.Now().Add(20 * time.Millisecond))
	}()
	t0 := time.Now()
	_, err = c.Read(make([]byte, 1))
	fmt.Println("go: a deadline moved during the read ends it:", err != nil, time.Since(t0) < 2*time.Second)
}

func cpuSeconds() float64 {
	var ru syscall.Rusage
	syscall.Getrusage(syscall.RUSAGE_SELF, &ru)
	return float64(ru.Utime.Sec+ru.Stime.Sec) + float64(ru.Utime.Usec+ru.Stime.Usec)/1e6
}

func profile() {
	const label = "go: a CPU profile of 4 busy goroutines matches the CPU time they used:"
	f, err := os.Create("cpu.prof")
	if err != nil {
		fmt.Println(label, err)
		return
	}
	before := cpuSeconds()
	if err := pprof.StartCPUProfile(f); err != nil {
		fmt.Println(label, err)
		return
	}
	var wg sync.WaitGroup
	for i := 0; i < 4; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			end := time.Now().Add(time.Second)
			x := 0
			for time.Now().Before(end) {
				for k := 0; k < 100000; k++ {
					x += k
				}
			}
			atomic.AddInt64(&sink, int64(x))
		}()
	}
	wg.Wait()
	pprof.StopCPUProfile()
	f.Close()
	used := cpuSeconds() - before
	out, _ := exec.Command("go", "tool", "pprof", "-top", "-nodecount=1", "cpu.prof").CombinedOutput()
	ok := false
	if m := regexp.MustCompile(`Total samples = ([0-9.]+)(ms|s)\b`).FindSubmatch(out); m != nil && used > 0 {
		v, _ := strconv.ParseFloat(string(m[1]), 64)
		if string(m[2]) == "ms" {
			v /= 1000
		}
		r := v / used
		ok = r > 0.7 && r < 1.3
	}
	fmt.Println(label, ok)
}

func main() {
	sleeps()
	ticker()
	resets()
	contextDeadline()
	readDeadline()
	movedDeadline()
	profile()
}
GO
cd "$d/go"
GOFLAGS=-mod=mod GOTOOLCHAIN=local go build -o tp .
./tp
