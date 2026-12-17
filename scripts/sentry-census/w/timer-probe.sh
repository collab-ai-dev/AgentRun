# census: compare=output
# Time as programs wait on it. Every line is a verdict with a margin that a loaded guest keeps, never
# a measured time: each blocking call with a timeout of 50 ms returns neither early nor past 3 s; a
# sleep that a signal interrupts tells what is left, and one across a stop and a continue completes;
# the CPU clocks of a thread and of the process drive itimers and POSIX timers (also one timer per
# thread on its own CPU clock, as Go's profiler sets them) in proportion to the CPU time, and agree
# with getrusage, times and /proc/self/stat; a new thread after one that ran and ended counts its CPU
# time, usage and switches from its own start; timerfd counts its expirations; hundreds of POSIX
# timers and timerfds at random times each fire once and never early; the monotonic clocks never go
# back, in a thread or between threads. Then Go: many sleeping goroutines, a ticker, timers reset and
# stopped, deadlines of a context and of connections, and a CPU profile held to the CPU time used.
# "Early" allows 1 ms of measuring error, 12 ms for socket timeouts (the kernel counts those in ticks).
d=$(mktemp -d); trap 'rm -rf "$d"' EXIT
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
#include <stdatomic.h>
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
#include <sys/times.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>
#define P printf
#define MS 1000000L
static const char *en(int e) { const char *s = strerrorname_np(e); return s ? s : "E?"; }
static double clk(clockid_t c) { struct timespec t; clock_gettime(c, &t); return t.tv_sec + t.tv_nsec * 1e-9; }
static double mono(void) { return clk(CLOCK_MONOTONIC); }
static struct timespec plus(struct timespec t, long ns) { t.tv_nsec += ns; while (t.tv_nsec >= 1000000000L) { t.tv_nsec -= 1000000000L; t.tv_sec++; } return t; }
static struct timespec at(clockid_t c, long ns) { struct timespec t; clock_gettime(c, &t); return plus(t, ns); }
static int before(struct timespec a, struct timespec b) { return a.tv_sec < b.tv_sec || (a.tv_sec == b.tv_sec && a.tv_nsec < b.tv_nsec); }
static double tvs(struct timeval t) { return t.tv_sec + t.tv_usec * 1e-6; }
static const char *near(double a, double b) { double d = a > b ? a - b : b - a; return d <= 0.05 + 0.1 * (a > b ? a : b) ? "yes" : "NO"; }
static const char *prop(double n, double want) { return n < 0.5 * want - 2 ? "NO, too few" : n > 1.25 * want + 3 ? "NO, too many" : "yes"; }
static void judge(const char *call, double t0, double want, double tol, const char *res) {
  double el = mono() - t0;
  P("%s: %s, %s\n", call, res, el < want - tol ? "EARLY" : el > want + 3 ? "LOST" : "not early, not lost");
}
/* t0 is read before the deadline is made, so an absolute deadline cannot make a call look early. */
#define RUN(name, tol, setup, call, res) do { double t0 = mono(); setup; long r = (long)(call); int e = errno; (void)e; judge(name, t0, 0.05, tol, res); } while (0)
#define RC (r < 0 ? en(e) : r == 0 ? "0" : "ready")
#define PT (r ? en((int)r) : "0")
static void rset(fd_set *s, int fd) { FD_ZERO(s); FD_SET(fd, s); }
static pthread_mutex_t mu = PTHREAD_MUTEX_INITIALIZER; static pthread_rwlock_t rw = PTHREAD_RWLOCK_INITIALIZER; static sem_t held, release;
static void *holder(void *a) { pthread_mutex_lock(&mu); pthread_rwlock_rdlock(&rw); sem_post(&held); sem_wait(&release); pthread_rwlock_unlock(&rw); pthread_mutex_unlock(&mu); return 0; }
static void timeouts(void) {
  P("== blocking calls with a timeout of 50 ms\n");
  struct timespec ts = {0, 50 * MS}, a; struct timeval tv; int p[2], sv[2]; char c; uint64_t n = 0; fd_set rs; siginfo_t si;
  if (pipe(p) < 0) return;
  sigset_t m; sigemptyset(&m); sigaddset(&m, SIGUSR2); sigaddset(&m, SIGALRM); sigprocmask(SIG_BLOCK, &m, 0);
  RUN("nanosleep", 0.001, (void)0, nanosleep(&ts, 0), RC);
  RUN("clock_nanosleep MONOTONIC", 0.001, (void)0, clock_nanosleep(CLOCK_MONOTONIC, 0, &ts, 0), PT);
  RUN("clock_nanosleep BOOTTIME", 0.001, (void)0, clock_nanosleep(CLOCK_BOOTTIME, 0, &ts, 0), PT);
  RUN("clock_nanosleep REALTIME", 0.001, (void)0, clock_nanosleep(CLOCK_REALTIME, 0, &ts, 0), PT);
  RUN("clock_nanosleep MONOTONIC absolute", 0.001, a = at(CLOCK_MONOTONIC, 50 * MS), clock_nanosleep(CLOCK_MONOTONIC, TIMER_ABSTIME, &a, 0), PT);
  RUN("clock_nanosleep REALTIME absolute", 0.001, a = at(CLOCK_REALTIME, 50 * MS), clock_nanosleep(CLOCK_REALTIME, TIMER_ABSTIME, &a, 0), PT);
  RUN("usleep", 0.001, (void)0, usleep(50000), RC);
  RUN("select of an empty pipe", 0.001, (rset(&rs, p[0]), tv = (struct timeval){0, 50000}), select(p[0] + 1, &rs, 0, 0, &tv), RC);
  RUN("pselect of an empty pipe", 0.001, (rset(&rs, p[0]), a = ts), pselect(p[0] + 1, &rs, 0, 0, &a, &m), RC);
  struct pollfd pf = {p[0], POLLIN, 0};
  RUN("poll of an empty pipe", 0.001, (void)0, poll(&pf, 1, 50), RC);
  RUN("ppoll of an empty pipe", 0.001, (void)0, ppoll(&pf, 1, &ts, &m), RC);
  int ep = epoll_create1(0); struct epoll_event ev = {.events = EPOLLIN}; epoll_ctl(ep, EPOLL_CTL_ADD, p[0], &ev);
  RUN("epoll_wait", 0.001, (void)0, epoll_wait(ep, &ev, 1, 50), RC);
  RUN("epoll_pwait", 0.001, (void)0, epoll_pwait(ep, &ev, 1, 50, &m), RC);
  RUN("epoll_pwait2", 0.001, (void)0, syscall(441, ep, &ev, 1, &ts, 0, 8), RC);
  RUN("sigtimedwait", 0.001, (void)0, sigtimedwait(&m, &si, &ts), RC);
  int fx = 0;
  RUN("futex wait", 0.001, (void)0, syscall(SYS_futex, &fx, FUTEX_WAIT_PRIVATE, 0, &ts, 0, 0), RC);
  RUN("futex wait_bitset to a MONOTONIC deadline", 0.001, a = at(CLOCK_MONOTONIC, 50 * MS), syscall(SYS_futex, &fx, FUTEX_WAIT_BITSET_PRIVATE, 0, &a, 0, FUTEX_BITSET_MATCH_ANY), RC);
  RUN("futex wait_bitset to a REALTIME deadline", 0.001, a = at(CLOCK_REALTIME, 50 * MS), syscall(SYS_futex, &fx, FUTEX_WAIT_BITSET_PRIVATE | FUTEX_CLOCK_REALTIME, 0, &a, 0, FUTEX_BITSET_MATCH_ANY), RC);
  pthread_cond_t cv = PTHREAD_COND_INITIALIZER; pthread_mutex_t cm = PTHREAD_MUTEX_INITIALIZER; pthread_mutex_lock(&cm);
  RUN("pthread_cond_timedwait", 0.001, a = at(CLOCK_REALTIME, 50 * MS), pthread_cond_timedwait(&cv, &cm, &a), PT);
  RUN("pthread_cond_clockwait MONOTONIC", 0.001, a = at(CLOCK_MONOTONIC, 50 * MS), pthread_cond_clockwait(&cv, &cm, CLOCK_MONOTONIC, &a), PT);
  pthread_mutex_unlock(&cm);
  pthread_t th; sem_init(&held, 0, 0); sem_init(&release, 0, 0); pthread_create(&th, 0, holder, 0); sem_wait(&held);
  RUN("pthread_mutex_timedlock of a held mutex", 0.001, a = at(CLOCK_REALTIME, 50 * MS), pthread_mutex_timedlock(&mu, &a), PT);
  RUN("pthread_mutex_clocklock MONOTONIC of a held mutex", 0.001, a = at(CLOCK_MONOTONIC, 50 * MS), pthread_mutex_clocklock(&mu, CLOCK_MONOTONIC, &a), PT);
  RUN("pthread_rwlock_timedwrlock of a read-held lock", 0.001, a = at(CLOCK_REALTIME, 50 * MS), pthread_rwlock_timedwrlock(&rw, &a), PT);
  RUN("pthread_timedjoin_np of a waiting thread", 0.001, a = at(CLOCK_REALTIME, 50 * MS), pthread_timedjoin_np(th, 0, &a), PT);
  sem_post(&release); pthread_join(th, 0);
  sem_t s0; sem_init(&s0, 0, 0);
  RUN("sem_timedwait", 0.001, a = at(CLOCK_REALTIME, 50 * MS), sem_timedwait(&s0, &a), RC);
  RUN("sem_clockwait MONOTONIC", 0.001, a = at(CLOCK_MONOTONIC, 50 * MS), sem_clockwait(&s0, CLOCK_MONOTONIC, &a), RC);
  int sid = semget(IPC_PRIVATE, 1, 0600); struct sembuf sb = {0, -1, 0};
  RUN("semtimedop", 0.001, (void)0, semtimedop(sid, &sb, 1, &ts), RC); semctl(sid, 0, IPC_RMID);
  char qn[64], mb[64]; snprintf(qn, sizeof qn, "/census-timer-%d", getpid()); struct mq_attr ma = {.mq_maxmsg = 4, .mq_msgsize = 64};
  mqd_t q = mq_open(qn, O_RDWR | O_CREAT | O_EXCL, 0600, &ma);
  RUN("mq_timedreceive", 0.001, a = at(CLOCK_REALTIME, 50 * MS), mq_timedreceive(q, mb, sizeof mb, 0, &a), RC); mq_close(q); mq_unlink(qn);
  socketpair(AF_UNIX, SOCK_STREAM, 0, sv); tv = (struct timeval){0, 50000}; setsockopt(sv[0], SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof tv);
  RUN("recv with SO_RCVTIMEO", 0.012, (void)0, recv(sv[0], &c, 1, 0), RC);
  char *big = calloc(1, 1 << 16); while (send(sv[0], big, 1 << 16, MSG_DONTWAIT) > 0) ;
  setsockopt(sv[0], SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof tv);
  RUN("send with SO_SNDTIMEO to a full socket", 0.012, (void)0, send(sv[0], big, 1 << 16, 0), RC); close(sv[0]); close(sv[1]);
  struct sockaddr_in sa = {.sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK)};
  int u = socket(AF_INET, SOCK_DGRAM, 0); bind(u, (struct sockaddr *)&sa, sizeof sa); setsockopt(u, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof tv);
  RUN("recvfrom of UDP with SO_RCVTIMEO", 0.012, (void)0, recvfrom(u, &c, 1, 0, 0, 0), RC); close(u);
  int l = socket(AF_INET, SOCK_STREAM, 0); bind(l, (struct sockaddr *)&sa, sizeof sa); listen(l, 1); setsockopt(l, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof tv);
  RUN("accept of TCP with SO_RCVTIMEO", 0.012, (void)0, accept(l, 0, 0), RC); close(l);
  int tf = timerfd_create(CLOCK_MONOTONIC, 0); struct itimerspec its = {{0, 0}, {0, 50 * MS}};
  RUN("read of a timerfd armed for 50 ms", 0.001, timerfd_settime(tf, 0, &its, 0), read(tf, &n, 8), r == 8 ? (n == 1 ? "one expiration" : "WRONG COUNT") : RC); close(tf);
  aio_context_t ctx = 0; syscall(SYS_io_setup, 4, &ctx); struct io_event iev;
  RUN("io_getevents", 0.001, (void)0, syscall(SYS_io_getevents, ctx, 1, 1, &iev, &ts), RC); syscall(SYS_io_destroy, ctx);
  timer_t t; struct sigevent sev; memset(&sev, 0, sizeof sev); sev.sigev_notify = SIGEV_SIGNAL; sev.sigev_signo = SIGUSR2; timer_create(CLOCK_MONOTONIC, &sev, &t);
  RUN("sigwaitinfo for a POSIX timer of 50 ms", 0.001, timer_settime(t, 0, &its, 0), sigwaitinfo(&m, &si), r == SIGUSR2 ? "its signal" : RC); timer_delete(t);
  struct itimerval iv = {{0, 0}, {0, 50000}};
  RUN("sigwaitinfo for ITIMER_REAL of 50 ms", 0.001, setitimer(ITIMER_REAL, &iv, 0), sigwaitinfo(&m, &si), r == SIGALRM ? "its signal" : RC);
  close(ep); close(p[0]); close(p[1]); sigprocmask(SIG_UNBLOCK, &m, 0);
}
static volatile sig_atomic_t got;
static void h_got(int s) { got++; }
static char state(pid_t p) {
  char f[64], b[512]; snprintf(f, sizeof f, "/proc/%d/stat", p);
  int fd = open(f, O_RDONLY); if (fd < 0) return '?';
  long n = read(fd, b, sizeof b - 1); close(fd); if (n <= 0) return '?';
  b[n] = 0; char *q = strrchr(b, ')'); return q && q[1] && q[2] ? q[2] : '?';
}
static void await(pid_t p, char s) { for (int i = 0; i < 2000 && state(p) != s; i++) usleep(5000); usleep(30000); }
/* A helper that waits until this process sleeps, then sends sig, or with 0 stops it and continues it. */
static pid_t poke(int sig) {
  pid_t me = getpid(), h = fork(); if (h) return h;
  await(me, 'S'); if (sig) kill(me, sig); else { kill(me, SIGSTOP); await(me, 'T'); kill(me, SIGCONT); }
  _exit(0);
}
static void reap(pid_t p) { int st; while (waitpid(p, &st, 0) < 0 && errno == EINTR) ; }
static const char *tell(double el, double left) {
  if (!(left > 0 && left < 2)) return "time left WRONG";
  return el + left < 2 - 0.001 ? "time left SHORT" : el + left > 5 ? "time left LONG" : "time left right";
}
static void interrupted(void) {
  P("== sleeps that a signal interrupts or a stop holds\n");
  struct sigaction sa; memset(&sa, 0, sizeof sa); sa.sa_handler = h_got; sigaction(SIGUSR1, &sa, 0);
  struct timespec req = {2, 0}, rem = {0, 0}; struct timeval tv = {2, 0}; double t0, el; long r; int e; pid_t h;
  h = poke(SIGUSR1); t0 = mono(); r = nanosleep(&req, &rem); e = errno; el = mono() - t0; reap(h);
  P("nanosleep(2 s) interrupted: %s, %s\n", r ? en(e) : "0", tell(el, rem.tv_sec + rem.tv_nsec * 1e-9));
  rem = (struct timespec){0, 0}; h = poke(SIGUSR1); t0 = mono(); r = clock_nanosleep(CLOCK_MONOTONIC, 0, &req, &rem); el = mono() - t0; reap(h);
  P("clock_nanosleep(2 s) interrupted: %s, %s\n", r ? en(r) : "0", tell(el, rem.tv_sec + rem.tv_nsec * 1e-9));
  struct timespec dl = at(CLOCK_MONOTONIC, 2000 * MS); rem = (struct timespec){7, 7}; h = poke(SIGUSR1); r = clock_nanosleep(CLOCK_MONOTONIC, TIMER_ABSTIME, &dl, &rem); reap(h);
  P("clock_nanosleep to a deadline interrupted: %s, time left written %s\n", r ? en(r) : "0", rem.tv_sec == 7 && rem.tv_nsec == 7 ? "no" : "YES");
  h = poke(SIGUSR1); t0 = mono(); r = select(0, 0, 0, 0, &tv); e = errno; el = mono() - t0; reap(h);
  P("select(2 s) interrupted: %s, %s\n", r < 0 ? en(e) : "0", tell(el, tvs(tv)));
  h = poke(SIGUSR1); unsigned s = sleep(2); reap(h); P("sleep(2) interrupted: returns 1 or 2 %s\n", s == 1 || s == 2 ? "yes" : "NO");
  pid_t k = fork();
  if (!k) {
    struct timespec q = {0, 300 * MS}, now; h = poke(0); t0 = mono(); r = nanosleep(&q, 0); el = mono() - t0; reap(h);
    P("nanosleep(300 ms) across a stop and a continue: %s, %s\n", r ? "EINTR" : "completed", el < 0.299 ? "EARLY" : el > 5 ? "LOST" : "not early, not lost");
    dl = at(CLOCK_MONOTONIC, 300 * MS); h = poke(0); r = clock_nanosleep(CLOCK_MONOTONIC, TIMER_ABSTIME, &dl, 0); clock_gettime(CLOCK_MONOTONIC, &now); reap(h);
    P("clock_nanosleep to a deadline across a stop and a continue: %s, %s\n", r ? en(r) : "completed", before(now, dl) ? "EARLY" : "not early");
    _exit(0);
  }
  reap(k);
}
static volatile sig_atomic_t hits;
static void on_prof(int s) { hits++; }
static _Atomic long expired, wrong;
static void on_rt(int s, siginfo_t *si, void *u) { atomic_fetch_add(&expired, 1 + si->si_overrun); }
static __thread volatile long my_hits; static __thread pid_t my_tid;
static void on_thr(int s, siginfo_t *si, void *u) { if (gettid() == my_tid) my_hits += 1 + si->si_overrun; else atomic_fetch_add(&wrong, 1); }
static void spin(clockid_t c, double s) { double a = clk(c); while (clk(c) - a < s) for (volatile int i = 0; i < 20000; i++) ; }
static void *spinner(void *a) { spin(CLOCK_THREAD_CPUTIME_ID, 0.25); return 0; }
static void *thr_timer(void *arg) {
  long idle = (long)arg; my_tid = gettid(); my_hits = 0; timer_t t;
  struct sigevent ev; memset(&ev, 0, sizeof ev); ev.sigev_notify = SIGEV_THREAD_ID; ev._sigev_un._tid = my_tid; ev.sigev_signo = SIGPROF;
  if (timer_create(CLOCK_THREAD_CPUTIME_ID, &ev, &t)) return (void *)0L;
  struct itimerspec its = {{0, 10 * MS}, {0, 10 * MS}}; double c0 = clk(CLOCK_THREAD_CPUTIME_ID); timer_settime(t, 0, &its, 0);
  if (idle) { struct timespec q = {0, 300 * MS}; while (nanosleep(&q, &q) < 0 && errno == EINTR) ; } else spin(CLOCK_THREAD_CPUTIME_ID, 0.25);
  timer_delete(t); double used = clk(CLOCK_THREAD_CPUTIME_ID) - c0;
  return (void *)(long)(idle ? my_hits <= 1 : !strcmp(prop(my_hits, used / 0.01), "yes"));
}
static void *thr_usage(void *a) {
  spin(CLOCK_THREAD_CPUTIME_ID, 0.1); struct rusage ru; getrusage(RUSAGE_THREAD, &ru);
  return (void *)(long)!strcmp(near(clk(CLOCK_THREAD_CPUTIME_ID), tvs(ru.ru_utime) + tvs(ru.ru_stime)), "yes");
}
static void *burner(void *a) { spin(CLOCK_THREAD_CPUTIME_ID, 0.2); struct timespec q = {0, 100000}; for (int i = 0; i < 300; i++) nanosleep(&q, 0); return 0; }
static void *fresh(void *a) {
  struct rusage r0, r1; double c0 = clk(CLOCK_THREAD_CPUTIME_ID); getrusage(RUSAGE_THREAD, &r0);
  int zero = c0 < 0.05 && tvs(r0.ru_utime) + tvs(r0.ru_stime) < 0.05 && r0.ru_nvcsw + r0.ru_nivcsw < 100;
  spin(CLOCK_THREAD_CPUTIME_ID, 0.1); struct timespec q = {0, 100000}; for (int i = 0; i < 50; i++) nanosleep(&q, 0);
  getrusage(RUSAGE_THREAD, &r1); double c1 = clk(CLOCK_THREAD_CPUTIME_ID);
  int counts = c1 >= 0.1 && r1.ru_nvcsw - r0.ru_nvcsw >= 50 && !strcmp(near(c1, tvs(r1.ru_utime) + tvs(r1.ru_stime)), "yes");
  return (void *)(long)(zero | counts << 1);
}
static double stat_ticks(void) {
  char b[1024]; int fd = open("/proc/self/stat", O_RDONLY); long n = fd < 0 ? -1 : read(fd, b, sizeof b - 1); if (fd >= 0) close(fd); if (n <= 0) return -1;
  b[n] = 0; char *q = strrchr(b, ')'); unsigned long u, s; if (!q) return -1; q += 2;
  for (int i = 0; i < 11 && q; i++) { q = strchr(q, ' '); if (q) q++; }
  return q && sscanf(q, "%lu %lu", &u, &s) == 2 ? (double)(u + s) : -1;
}
static void cpu(void) {
  P("== CPU clocks and the timers they drive\n");
  struct sigaction sa; memset(&sa, 0, sizeof sa); sa.sa_handler = on_prof; sa.sa_flags = SA_RESTART; sigaction(SIGPROF, &sa, 0); sigaction(SIGVTALRM, &sa, 0);
  struct itimerval iv = {{0, 10000}, {0, 10000}}, off = {{0, 0}, {0, 0}}; struct rusage r0, r1; pthread_t th[5]; void *v;
  hits = 0; double c0 = clk(CLOCK_PROCESS_CPUTIME_ID); setitimer(ITIMER_PROF, &iv, 0); spin(CLOCK_PROCESS_CPUTIME_ID, 0.5); setitimer(ITIMER_PROF, &off, 0);
  P("ITIMER_PROF of 10 ms over 0.5 s of CPU: signals in proportion to the CPU time %s\n", prop(hits, (clk(CLOCK_PROCESS_CPUTIME_ID) - c0) / 0.01));
  hits = 0; getrusage(RUSAGE_SELF, &r0); setitimer(ITIMER_VIRTUAL, &iv, 0); spin(CLOCK_PROCESS_CPUTIME_ID, 0.5); setitimer(ITIMER_VIRTUAL, &off, 0); getrusage(RUSAGE_SELF, &r1);
  P("ITIMER_VIRTUAL of 10 ms over 0.5 s of CPU: signals in proportion to the user time %s\n", prop(hits, (tvs(r1.ru_utime) - tvs(r0.ru_utime)) / 0.01));
  struct sigaction sr; memset(&sr, 0, sizeof sr); sr.sa_sigaction = on_rt; sr.sa_flags = SA_SIGINFO | SA_RESTART; sigaction(SIGRTMIN + 1, &sr, 0);
  timer_t t; struct sigevent ev; memset(&ev, 0, sizeof ev); ev.sigev_notify = SIGEV_SIGNAL; ev.sigev_signo = SIGRTMIN + 1; timer_create(CLOCK_PROCESS_CPUTIME_ID, &ev, &t);
  struct itimerspec its = {{0, 10 * MS}, {0, 10 * MS}}; expired = 0; c0 = clk(CLOCK_PROCESS_CPUTIME_ID); timer_settime(t, 0, &its, 0);
  for (int i = 0; i < 4; i++) pthread_create(&th[i], 0, spinner, 0);
  for (int i = 0; i < 4; i++) pthread_join(th[i], 0);
  timer_delete(t);
  P("a POSIX timer of 10 ms on the process CPU clock while 4 threads spin: expirations in proportion %s\n", prop(expired, (clk(CLOCK_PROCESS_CPUTIME_ID) - c0) / 0.01));
  sr.sa_sigaction = on_thr; sigaction(SIGPROF, &sr, 0); wrong = 0; int ok = 0, idle_ok = 0;
  for (long i = 0; i < 5; i++) pthread_create(&th[i], 0, thr_timer, (void *)(long)(i == 4));
  for (int i = 0; i < 5; i++) { pthread_join(th[i], &v); if (i < 4) ok += (long)v; else idle_ok = (long)v; }
  P("4 spinning threads, each with a timer on its own CPU clock: in proportion %d of 4; an idle thread's timer fired at most once %s; signals on another thread %ld\n", ok, idle_ok ? "yes" : "NO", (long)wrong);
  struct rusage ru; struct tms tm; getrusage(RUSAGE_SELF, &ru); double pc = clk(CLOCK_PROCESS_CPUTIME_ID); times(&tm); double hz = sysconf(_SC_CLK_TCK);
  P("the process CPU clock against getrusage %s, times %s, /proc/self/stat %s\n", near(pc, tvs(ru.ru_utime) + tvs(ru.ru_stime)), near(pc, (tm.tms_utime + tm.tms_stime) / hz), near(pc, stat_ticks() / hz));
  pthread_create(&th[0], 0, thr_usage, 0); pthread_join(th[0], &v); P("a thread's CPU clock against getrusage(RUSAGE_THREAD) %s\n", v ? "yes" : "NO");
  int z = 0, cnt = 0;
  for (int i = 0; i < 4; i++) { pthread_create(&th[0], 0, burner, 0); pthread_join(th[0], 0); pthread_create(&th[0], 0, fresh, 0); pthread_join(th[0], &v); z += (long)v & 1; cnt += ((long)v >> 1) & 1; }
  P("a new thread after one that ran and ended: starts from zero %d of 4; counts its CPU time, usage and switches from there %d of 4\n", z, cnt);
  signal(SIGPROF, SIG_DFL); signal(SIGVTALRM, SIG_DFL); signal(SIGRTMIN + 1, SIG_DFL);
}
static void tfd(void) {
  P("== timerfd\n");
  int tf = timerfd_create(CLOCK_MONOTONIC, 0); struct itimerspec its = {{0, 10 * MS}, {0, 10 * MS}}, cur; uint64_t n = 0;
  double a = mono(); timerfd_settime(tf, 0, &its, 0); double b = mono(); struct timespec q = {0, 200 * MS}; nanosleep(&q, 0);
  double c = mono(); long r = read(tf, &n, 8); double e = mono(); long lo = (long)((c - b) / 0.01) - 1, hi = (long)((e - a) / 0.01) + 1;
  P("a 10 ms timerfd read after 200 ms: %s, expirations counted %s\n", r == 8 ? "8 bytes" : en(errno), (long)n >= lo && (long)n <= hi ? "right" : "WRONG");
  its = (struct itimerspec){{0, 0}, {10, 0}}; timerfd_settime(tf, 0, &its, 0); timerfd_gettime(tf, &cur);
  P("armed for 10 s: time left between 5 and 10 s %s\n", cur.it_value.tv_sec >= 5 && cur.it_value.tv_sec < 10 ? "yes" : "NO");
  fcntl(tf, F_SETFL, fcntl(tf, F_GETFL) | O_NONBLOCK); r = read(tf, &n, 8); P("a nonblocking read before it fires: %s\n", r < 0 ? en(errno) : "data");
  its = (struct itimerspec){{0, 0}, {1, 0}}; timerfd_settime(tf, TFD_TIMER_ABSTIME, &its, 0); struct pollfd pf = {tf, POLLIN, 0}; int pr = poll(&pf, 1, 5000); n = 0; r = read(tf, &n, 8);
  P("an absolute time long past: readable %d, count %llu\n", pr, (unsigned long long)n);
  its = (struct itimerspec){{0, 0}, {0, 0}}; timerfd_settime(tf, 0, &its, 0); timerfd_gettime(tf, &cur);
  P("disarmed: time left zero %s\n", cur.it_value.tv_sec == 0 && cur.it_value.tv_nsec == 0 ? "yes" : "NO"); close(tf);
}
enum { NT = 300, NF = 200 };
static timer_t tm_[NT]; static struct timespec dl[NT + NF]; static int fired[NT + NF], fds[NF];
static void many(void) {
  P("== hundreds of timers at random times\n");
  unsigned seed = 20261216; int sig = SIGRTMIN + 2, made = 0, open_ = 0, got = 0, early = 0, extra = 0, unknown = 0, once = 0;
  sigset_t m; sigemptyset(&m); sigaddset(&m, sig); sigprocmask(SIG_BLOCK, &m, 0);
  struct timespec base, now, w = {5, 0}, q = {0, 200 * MS}; siginfo_t si; clock_gettime(CLOCK_MONOTONIC, &base);
  for (int i = 0; i < NT; i++) {
    struct sigevent ev; memset(&ev, 0, sizeof ev); ev.sigev_notify = SIGEV_SIGNAL; ev.sigev_signo = sig; ev.sigev_value.sival_int = i;
    if (timer_create(CLOCK_MONOTONIC, &ev, &tm_[i])) break;
    made++; struct itimerspec its = {{0, 0}, plus(base, (20 + rand_r(&seed) % 780) * MS)}; dl[i] = its.it_value; timer_settime(tm_[i], TIMER_ABSTIME, &its, 0);
  }
  while (got < made && sigtimedwait(&m, &si, &w) > 0) {
    clock_gettime(CLOCK_MONOTONIC, &now); int i = si.si_value.sival_int;
    if (i < 0 || i >= made) { unknown++; continue; }
    early += before(now, dl[i]); fired[i]++; got++;
  }
  while (sigtimedwait(&m, &si, &q) > 0) extra++;
  for (int i = 0; i < made; i++) { once += fired[i] == 1; timer_delete(tm_[i]); }
  P("%d POSIX timers made: fired once each %d, early %d, again %d, unknown %d\n", made, once, early, extra, unknown);
  int ep = epoll_create1(0); clock_gettime(CLOCK_MONOTONIC, &base); struct epoll_event evs[64];
  for (int i = 0; i < NF; i++) {
    if ((fds[i] = timerfd_create(CLOCK_MONOTONIC, TFD_NONBLOCK)) < 0) break;
    open_++; struct itimerspec its = {{0, 0}, plus(base, (20 + rand_r(&seed) % 780) * MS)}; dl[NT + i] = its.it_value;
    timerfd_settime(fds[i], TFD_TIMER_ABSTIME, &its, 0); struct epoll_event ev = {.events = EPOLLIN, .data.u32 = i}; epoll_ctl(ep, EPOLL_CTL_ADD, fds[i], &ev);
  }
  got = early = 0;
  while (got < open_) {
    int n = epoll_wait(ep, evs, 64, 5000); if (n <= 0) break; clock_gettime(CLOCK_MONOTONIC, &now);
    for (int j = 0; j < n; j++) { int i = evs[j].data.u32; uint64_t c = 0; if (read(fds[i], &c, 8) != 8) continue; early += before(now, dl[NT + i]); fired[NT + i] += c; got++; }
  }
  int n = epoll_wait(ep, evs, 64, 200); once = 0;
  for (int i = 0; i < open_; i++) { once += fired[NT + i] == 1; close(fds[i]); }
  close(ep); P("%d timerfds in one epoll: fired once each %d, early %d, ready again %d\n", open_, once, early, n > 0 ? n : 0);
  sigprocmask(SIG_UNBLOCK, &m, 0);
}
static _Atomic long long last[3]; static _Atomic long back_in, back_between, cpu_back;
static void *mono_thread(void *a) {
  static const clockid_t cl[3] = {CLOCK_MONOTONIC, CLOCK_MONOTONIC_RAW, CLOCK_BOOTTIME}; long long prev[3] = {0, 0, 0}, pc = 0;
  for (int i = 0; i < 300000; i++) {
    int k = i % 3; long long seen = atomic_load(&last[k]); struct timespec t; clock_gettime(cl[k], &t); long long v = t.tv_sec * 1000000000LL + t.tv_nsec;
    if (v < prev[k]) atomic_fetch_add(&back_in, 1);
    if (v < seen) atomic_fetch_add(&back_between, 1);
    prev[k] = v; while (v > seen && !atomic_compare_exchange_weak(&last[k], &seen, v)) ;
    if (i % 100 == 0) { clock_gettime(CLOCK_THREAD_CPUTIME_ID, &t); v = t.tv_sec * 1000000000LL + t.tv_nsec; if (v < pc) atomic_fetch_add(&cpu_back, 1); pc = v; }
  }
  return 0;
}
static void monotonic(void) {
  P("== clocks that never go back\n");
  pthread_t th[4]; for (int i = 0; i < 4; i++) pthread_create(&th[i], 0, mono_thread, 0);
  for (int i = 0; i < 4; i++) pthread_join(th[i], 0);
  P("MONOTONIC, MONOTONIC_RAW and BOOTTIME in 4 threads: back within a thread %ld, back from what another thread saw %ld; a thread's CPU clock back %ld\n", (long)back_in, (long)back_between, (long)cpu_back);
}
int main(void) {
  setvbuf(stdout, 0, _IOLBF, 0);
  sigset_t all; sigemptyset(&all); sigprocmask(SIG_SETMASK, &all, 0);
  timeouts(); interrupted(); cpu(); tfd(); many(); monotonic();
  return 0;
}
C
gcc -w -O1 -pthread -o "$d/t" "$d/t.c" -lrt || exit 1
"$d/t"; echo "rc=$?"
echo "== the shell's waits of 50 ms"
judge() {
  local el=$(( ${EPOCHREALTIME/./} - t0 )) w="not early, not lost"
  if (( el < 48000 )); then w=EARLY; elif (( el > 3050000 )); then w=LOST; fi
  echo "$1: status $2, $w"
}
t0=${EPOCHREALTIME/./}; sleep 0.05; judge "sleep 0.05" $?
t0=${EPOCHREALTIME/./}; timeout 0.05 env --default-signal=TERM sleep 10; judge "timeout 0.05 sleep 10" $?
mkfifo "$d/f"; exec 3<>"$d/f"
t0=${EPOCHREALTIME/./}; read -t 0.05 -u 3 x; judge "read -t 0.05 of an empty fifo" $?
exec 3>&-
echo "== Go"
mkdir "$d/g"; printf 'module censustimer\n\ngo 1.18\n' > "$d/g/go.mod"
cat > "$d/g/main.go" <<'GO'
package main

import (
	"bytes"
	"compress/gzip"
	"context"
	"encoding/binary"
	"errors"
	"fmt"
	"io"
	"math/rand"
	"net"
	"os"
	"runtime/pprof"
	"sync"
	"sync/atomic"
	"syscall"
	"time"
)

var sink uint64

// judge allows 1 ms of measuring error below the wait and 3 s above it.
func judge(el, want time.Duration) string {
	if el < want-time.Millisecond {
		return "EARLY"
	} else if el > want+3*time.Second {
		return "LOST"
	}
	return "not early, not lost"
}

func timedOut(err error) bool { return errors.Is(err, os.ErrDeadlineExceeded) }

func drain(c <-chan time.Time) { select { case <-c: default: } }

// sleepers starts n goroutines that each wait one random time on wait and counts those that woke early.
func sleepers(n int, seed int64, wait func(r *rand.Rand) (time.Duration, time.Duration)) (woke, early, again int64) {
	r := rand.New(rand.NewSource(seed))
	var wg sync.WaitGroup
	for i := 0; i < n; i++ {
		wg.Add(1)
		go func(rr *rand.Rand) {
			defer wg.Done()
			el, want := wait(rr)
			if el < 0 { atomic.AddInt64(&again, 1) } else if el < want { atomic.AddInt64(&early, 1) }
			atomic.AddInt64(&woke, 1)
		}(rand.New(rand.NewSource(r.Int63())))
	}
	wg.Wait()
	return
}

func goTimers() {
	start := time.Now()
	woke, early, _ := sleepers(10000, 20261216, func(r *rand.Rand) (time.Duration, time.Duration) {
		d := time.Duration(10+r.Intn(490)) * time.Millisecond
		t0 := time.Now(); time.Sleep(d)
		return time.Since(t0), d
	})
	fmt.Printf("10000 goroutines asleep for random times: woke %d, early %d, all within 30 s %v\n", woke, early, time.Since(start) < 30*time.Second)
	t0 := time.Now()
	tk := time.NewTicker(10 * time.Millisecond)
	for i := 0; i < 20; i++ { <-tk.C }
	el := time.Since(t0)
	tk.Stop(); drain(tk.C)
	t1 := time.Now()
	tk.Reset(20 * time.Millisecond)
	<-tk.C; <-tk.C
	el2 := time.Since(t1)
	tk.Stop(); drain(tk.C)
	quiet := true
	select {
	case <-tk.C: quiet = false
	case <-time.After(100 * time.Millisecond):
	}
	fmt.Printf("ticker of 10 ms, 20 ticks: %s; Reset to 20 ms, 2 ticks: %s; no tick after Stop %v\n", judge(el, 200*time.Millisecond), judge(el2, 40*time.Millisecond), quiet)
	tm := time.NewTimer(time.Hour)
	stopped := tm.Stop()
	t0 = time.Now(); tm.Reset(30 * time.Millisecond); <-tm.C; el = time.Since(t0)
	fmt.Printf("timer: Stop before it fired %v; Reset to 30 ms: %s; Stop after it fired %v\n", stopped, judge(el, 30*time.Millisecond), tm.Stop())
	// Each timer is reset five times; one that fired between two resets leaves its value, which is taken.
	woke, early, again := sleepers(1000, 7, func(r *rand.Rand) (time.Duration, time.Duration) {
		t := time.NewTimer(time.Hour)
		var want time.Duration
		var t0 time.Time
		for k := 0; k < 5; k++ {
			if !t.Stop() { <-t.C }
			want = time.Duration(10+r.Intn(290)) * time.Millisecond
			t0 = time.Now(); t.Reset(want)
		}
		<-t.C
		el := time.Since(t0)
		select {
		case <-t.C: return -1, want
		case <-time.After(50 * time.Millisecond): return el, want
		}
	})
	fmt.Printf("1000 timers reset 5 times each: fired %d, early %d, fired again %d\n", woke, early, again)
	var calls, never int32
	done := make(chan time.Duration, 1)
	t1 = time.Now()
	time.AfterFunc(20*time.Millisecond, func() { atomic.AddInt32(&calls, 1); done <- time.Since(t1) })
	gs := time.AfterFunc(time.Second, func() { atomic.AddInt32(&never, 1) }).Stop()
	d := <-done
	time.Sleep(50 * time.Millisecond)
	fmt.Printf("AfterFunc of 20 ms: ran %d time(s), %s; one stopped before it fired: Stop %v, ran %d\n", atomic.LoadInt32(&calls), judge(d, 20*time.Millisecond), gs, atomic.LoadInt32(&never))
	t0 = time.Now()
	ctx, cancel := context.WithTimeout(context.Background(), 50*time.Millisecond)
	<-ctx.Done(); el = time.Since(t0); cancel()
	past, cancel2 := context.WithDeadline(context.Background(), time.Now().Add(-time.Second))
	cancel2()
	t1 = time.Now()
	parent, cancel3 := context.WithTimeout(context.Background(), 60*time.Millisecond)
	child, cancel4 := context.WithTimeout(parent, time.Hour)
	<-child.Done(); el2 = time.Since(t1); cancel4(); cancel3()
	ex := context.DeadlineExceeded
	fmt.Printf("context.WithTimeout of 50 ms: exceeded %v, %s; a deadline already past: exceeded at once %v; the child of a 60 ms parent: exceeded %v, %s\n",
		errors.Is(ctx.Err(), ex), judge(el, 50*time.Millisecond), errors.Is(past.Err(), ex), errors.Is(child.Err(), ex), judge(el2, 60*time.Millisecond))
}

type reader interface {
	SetReadDeadline(time.Time) error
	Read([]byte) (int, error)
}

// readWithin reads with a deadline 50 ms on and tells whether it timed out, and when.
func readWithin(what string, c reader, buf []byte) {
	t0 := time.Now()
	c.SetReadDeadline(t0.Add(50 * time.Millisecond))
	_, err := c.Read(buf)
	fmt.Printf("%s read with a deadline 50 ms on: timeout %v, %s\n", what, timedOut(err), judge(time.Since(t0), 50*time.Millisecond))
}

type packetReader struct{ net.PacketConn }

func (p packetReader) Read(b []byte) (int, error) { n, _, err := p.ReadFrom(b); return n, err }

func conns(dir string) {
	buf := make([]byte, 1<<20)
	ln, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil { fmt.Println("tcp listen failed"); return }
	defer ln.Close()
	accepted := make(chan net.Conn, 1)
	go func() { c, _ := ln.Accept(); accepted <- c }()
	c, err := net.Dial("tcp", ln.Addr().String())
	if err != nil { fmt.Println("tcp dial failed"); return }
	defer c.Close()
	if peer := <-accepted; peer != nil { defer peer.Close() }
	readWithin("TCP", c, buf)
	c.SetReadDeadline(time.Now().Add(-time.Second))
	t0 := time.Now()
	_, err = c.Read(buf)
	fmt.Printf("TCP read with a deadline already past: timeout %v, at once %v\n", timedOut(err), time.Since(t0) < 2*time.Second)
	t0 = time.Now()
	c.SetWriteDeadline(t0.Add(200 * time.Millisecond))
	var werr error
	for i := 0; werr == nil && i < 1024; i++ { _, werr = c.Write(buf) } // the peer reads nothing, so the buffers fill
	fmt.Printf("TCP writes with a deadline 200 ms on, to a peer that reads nothing: timeout %v, %s\n", timedOut(werr), judge(time.Since(t0), 200*time.Millisecond))
	if u, err := net.ListenPacket("udp", "127.0.0.1:0"); err == nil { readWithin("UDP", packetReader{u}, buf); u.Close() }
	if ul, err := net.Listen("unix", dir+"/u.sock"); err == nil {
		go func() {
			if uc, err := ul.Accept(); err == nil { io.Copy(io.Discard, uc); uc.Close() }
		}()
		if cc, err := net.Dial("unix", dir+"/u.sock"); err == nil { readWithin("Unix socket", cc, buf); cc.Close() }
		ul.Close()
	}
	if pr, pw, err := os.Pipe(); err == nil { readWithin("pipe", pr, buf); pr.Close(); pw.Close() }
}

func cpuSince(r0 *syscall.Rusage) float64 {
	var r syscall.Rusage
	syscall.Getrusage(syscall.RUSAGE_SELF, &r)
	tv := func(t syscall.Timeval) float64 { return float64(t.Sec) + float64(t.Usec)/1e6 }
	return tv(r.Utime) + tv(r.Stime) - tv(r0.Utime) - tv(r0.Stime)
}

// fields walks one protocol buffer message: f gets each field's number, wire type, varint and bytes.
func fields(b []byte, f func(num, wt int, v uint64, sub []byte)) bool {
	for i := 0; i < len(b); {
		k, n := binary.Uvarint(b[i:])
		if n <= 0 { return false }
		i += n
		switch num, wt := int(k>>3), int(k&7); wt {
		case 0:
			v, m := binary.Uvarint(b[i:])
			if m <= 0 { return false }
			i += m
			f(num, wt, v, nil)
		case 1: i += 8
		case 2:
			l, m := binary.Uvarint(b[i:])
			if m <= 0 || i+m+int(l) > len(b) { return false }
			f(num, wt, 0, b[i+m:i+m+int(l)])
			i += m + int(l)
		case 5: i += 4
		default: return false
		}
	}
	return true
}

// cpuOfProfile sums the second value (CPU nanoseconds) of every sample of a gzipped pprof profile.
func cpuOfProfile(gz []byte) (float64, int, bool) {
	zr, err := gzip.NewReader(bytes.NewReader(gz))
	if err != nil { return 0, 0, false }
	raw, err := io.ReadAll(zr)
	if err != nil { return 0, 0, false }
	var total int64
	samples := 0
	ok := fields(raw, func(num, wt int, v uint64, sub []byte) {
		if num != 2 || wt != 2 { return }
		samples++
		var vals []int64
		fields(sub, func(n2, w2 int, v2 uint64, s2 []byte) {
			if n2 == 2 && w2 == 0 { vals = append(vals, int64(v2)) }
			for j := 0; n2 == 2 && j < len(s2); { // a packed list
				x, k := binary.Uvarint(s2[j:])
				if k <= 0 { break }
				j += k
				vals = append(vals, int64(x))
			}
		})
		if len(vals) >= 2 { total += vals[1] }
	})
	return float64(total) / 1e9, samples, ok
}

func profile() {
	var buf bytes.Buffer
	if err := pprof.StartCPUProfile(&buf); err != nil { fmt.Println("StartCPUProfile failed"); return }
	var r0 syscall.Rusage
	syscall.Getrusage(syscall.RUSAGE_SELF, &r0)
	var stop int32
	var wg sync.WaitGroup
	for i := 0; i < 4; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			x := uint64(1)
			for atomic.LoadInt32(&stop) == 0 {
				for j := 0; j < 100000; j++ { x = x*6364136223846793005 + 1442695040888963407 }
			}
			atomic.AddUint64(&sink, x)
		}()
	}
	for start := time.Now(); cpuSince(&r0) < 1.5 && time.Since(start) < 60*time.Second; { time.Sleep(20 * time.Millisecond) }
	atomic.StoreInt32(&stop, 1)
	wg.Wait()
	used := cpuSince(&r0)
	pprof.StopCPUProfile()
	got, samples, ok := cpuOfProfile(buf.Bytes())
	ratio := got / (used + 1e-9)
	fmt.Printf("a CPU profile while 4 goroutines spin: read %v, samples %v, its CPU time held to what getrusage counted %v\n", ok, samples > 0, ratio >= 0.5 && ratio <= 1.25)
}

func main() {
	if len(os.Args) < 2 { fmt.Println("usage: gt DIR"); os.Exit(2) }
	goTimers()
	conns(os.Args[1])
	profile()
}
GO
export GOTOOLCHAIN=local GOFLAGS= GOWORK=off
(cd "$d/g" && go build -o "$d/gt" .) || exit 1
"$d/gt" "$d"; echo "rc=$?"
