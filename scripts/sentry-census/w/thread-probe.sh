# census: compare=output
# Threads and futexes under contention, as language runtimes and servers use them: a mutex, a bounded
# queue under a mutex and two condition variables, a barrier, a read-write lock, thread churn
# (joined and detached), raw futex waits and wakes, a signal to one thread, cancellation of a thread
# blocked in read, glibc's broadcast of a set-id call to threads that sleep, fork and posix_spawn
# from several threads at once, robust and priority-inheritance mutexes, a thread's name, and an exec
# from a thread that is not the leader. A second program ends processes of 9 threads while 8 of them
# block in read: by SIGKILL, then by exit() from one thread. Every line is a count or a verdict that
# does not depend on timing, so the native run gives the expected lines.
set -e
d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT
cat > "$d/thr.c" <<'C'
#define _GNU_SOURCE
#include <errno.h>
#include <linux/futex.h>
#include <pthread.h>
#include <sched.h>
#include <signal.h>
#include <spawn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/prctl.h>
#include <sys/select.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#define P printf
extern char **environ;
static const char *en(int e) { const char *s = strerrorname_np(e); return s ? s : "E?"; }
static long futex(volatile int *w, int op, int val, const struct timespec *t, int val3) {
  return syscall(SYS_futex, w, op, val, t, NULL, val3);
}
static void msleep(int ms) {
  struct timespec t = {ms / 1000, (ms % 1000) * 1000000L};
  while (nanosleep(&t, &t) < 0 && errno == EINTR) {
  }
}
static int spawn(pthread_t *t, void *(*fn)(void *), void *arg) { return pthread_create(t, NULL, fn, arg) == 0; }

/* 1: a mutex */
static pthread_mutex_t mu = PTHREAD_MUTEX_INITIALIZER;
static long counter;
static void *incr(void *a) {
  pthread_mutex_t *m = a;
  for (int i = 0; i < 20000; i++) {
    pthread_mutex_lock(m);
    counter++;
    pthread_mutex_unlock(m);
  }
  return NULL;
}
static void mutex(void) {
  for (int round = 0; round < 2; round++) {
    pthread_t t[64];
    int n = 0;
    for (int i = 0; i < 64; i++) n += spawn(&t[n], incr, &mu);
    for (int i = 0; i < n; i++) pthread_join(t[i], NULL);
  }
  P("mutex: %ld of 1280000\n", counter);
}

/* 2: a bounded queue */
enum { RING = 64, PROD = 8, CONS = 8, EACH = 25000 };
static long ring[RING];
static int head, tail, count;
static pthread_mutex_t qm = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t notfull = PTHREAD_COND_INITIALIZER, notempty = PTHREAD_COND_INITIALIZER;
static long long qsum;
static long qitems;
static void put(long v) {
  pthread_mutex_lock(&qm);
  while (count == RING) pthread_cond_wait(&notfull, &qm);
  ring[tail] = v;
  tail = (tail + 1) % RING;
  count++;
  pthread_cond_signal(&notempty);
  pthread_mutex_unlock(&qm);
}
static void *producer(void *a) {
  long k = (long)a;
  for (long i = 1; i <= EACH; i++) put(k * EACH + i);
  return NULL;
}
static void *consumer(void *a) {
  (void)a;
  long long s = 0;
  long n = 0;
  for (;;) {
    pthread_mutex_lock(&qm);
    while (count == 0) pthread_cond_wait(&notempty, &qm);
    long v = ring[head];
    head = (head + 1) % RING;
    count--;
    pthread_cond_signal(&notfull);
    pthread_mutex_unlock(&qm);
    if (v == 0) break;
    s += v;
    n++;
  }
  pthread_mutex_lock(&qm);
  qsum += s;
  qitems += n;
  pthread_mutex_unlock(&qm);
  return NULL;
}
static void queue(void) {
  pthread_t p[PROD], c[CONS];
  int np = 0, nc = 0;
  for (long i = 0; i < CONS; i++) nc += spawn(&c[nc], consumer, NULL);
  for (long i = 0; i < PROD; i++) np += spawn(&p[np], producer, (void *)i);
  for (int i = 0; i < np; i++) pthread_join(p[i], NULL);
  for (int i = 0; i < nc; i++) put(0);
  for (int i = 0; i < nc; i++) pthread_join(c[i], NULL);
  long long n = (long long)PROD * EACH;
  P("queue: %ld items, sum %s\n", qitems, qsum == n * (n + 1) / 2 ? "right" : "wrong");
}

/* 3: a barrier */
static pthread_barrier_t bar;
static int arrived, early;
static void *barrier_thread(void *a) {
  (void)a;
  for (int r = 0; r < 2000; r++) {
    __atomic_add_fetch(&arrived, 1, __ATOMIC_SEQ_CST);
    pthread_barrier_wait(&bar);
    if (__atomic_load_n(&arrived, __ATOMIC_SEQ_CST) != 16 * (r + 1)) __atomic_add_fetch(&early, 1, __ATOMIC_SEQ_CST);
    pthread_barrier_wait(&bar);
  }
  return NULL;
}
static void barrier(void) {
  pthread_barrier_init(&bar, NULL, 16);
  pthread_t t[16];
  int n = 0;
  for (int i = 0; i < 16; i++) n += spawn(&t[n], barrier_thread, NULL);
  for (int i = 0; i < n; i++) pthread_join(t[i], NULL);
  P("barrier: 2000 rounds, early leavers %d\n", n == 16 ? early : -1);
}

/* 4: a read-write lock */
static pthread_rwlock_t rw = PTHREAD_RWLOCK_INITIALIZER;
static volatile long ra, rb;
static long torn;
static void *rw_reader(void *x) {
  (void)x;
  long bad = 0;
  for (int i = 0; i < 50000; i++) {
    pthread_rwlock_rdlock(&rw);
    if (ra != rb) bad++;
    pthread_rwlock_unlock(&rw);
  }
  __atomic_add_fetch(&torn, bad, __ATOMIC_SEQ_CST);
  return NULL;
}
static void *rw_writer(void *x) {
  (void)x;
  for (int i = 0; i < 20000; i++) {
    pthread_rwlock_wrlock(&rw);
    ra++;
    sched_yield();
    rb++;
    pthread_rwlock_unlock(&rw);
  }
  return NULL;
}
static void rwlock(void) {
  pthread_t t[10];
  int n = 0;
  for (int i = 0; i < 8; i++) n += spawn(&t[n], rw_reader, NULL);
  for (int i = 0; i < 2; i++) n += spawn(&t[n], rw_writer, NULL);
  for (int i = 0; i < n; i++) pthread_join(t[i], NULL);
  P("rwlock: writes %ld, torn reads %ld\n", ra, torn);
}

/* 5-6: churn */
static int ran;
static void *churn_thread(void *a) {
  (void)a;
  __atomic_add_fetch(&ran, 1, __ATOMIC_SEQ_CST);
  return NULL;
}
static void churn(void) {
  int made = 0;
  for (int b = 0; b < 200; b++) {
    pthread_t t[50];
    int n = 0;
    for (int i = 0; i < 50; i++) n += spawn(&t[n], churn_thread, NULL);
    for (int i = 0; i < n; i++) pthread_join(t[i], NULL);
    made += n;
  }
  P("churn: %d threads created and joined\n", made);
  pthread_attr_t at;
  pthread_attr_init(&at);
  pthread_attr_setdetachstate(&at, PTHREAD_CREATE_DETACHED);
  int detached = 0;
  for (int i = 0; i < 2000; i++) {
    pthread_t t;
    detached += pthread_create(&t, &at, churn_thread, NULL) == 0;
  }
  while (__atomic_load_n(&ran, __ATOMIC_SEQ_CST) < made + detached) sched_yield();
  P("churn: %d detached threads ran\n", __atomic_load_n(&ran, __ATOMIC_SEQ_CST) - made);
}

/* 7-10: raw futexes */
static volatile int fword;
static void *futex_waiter(void *a) {
  (void)a;
  while (__atomic_load_n(&fword, __ATOMIC_SEQ_CST) == 0) futex(&fword, FUTEX_WAIT_PRIVATE, 0, NULL, 0);
  return NULL;
}
static void futexes(void) {
  pthread_t t[16];
  int n = 0;
  for (int i = 0; i < 16; i++) n += spawn(&t[n], futex_waiter, NULL);
  msleep(100);
  __atomic_store_n(&fword, 1, __ATOMIC_SEQ_CST);
  long woken = 0;
  for (int i = 0; i < 50 && woken < 16; i++) {
    long r = futex(&fword, FUTEX_WAKE_PRIVATE, 16, NULL, 0);
    if (r > 0) woken += r;
    if (woken < 16) msleep(1);
  }
  int ended = 0;
  for (int i = 0; i < n; i++) ended += pthread_join(t[i], NULL) == 0;
  P("futex: %d waiters ended\n", ended);

  volatile int w = 5;
  long r = futex(&w, FUTEX_WAIT_PRIVATE, 4, NULL, 0);
  P("futex: wait on a changed word: %s\n", r < 0 ? en(errno) : "woken");
  struct timespec rel = {0, 20000000};
  r = futex(&w, FUTEX_WAIT_PRIVATE, 5, &rel, 0);
  P("futex: timed wait: %s\n", r < 0 ? en(errno) : "woken");
  struct timespec abs;
  clock_gettime(CLOCK_MONOTONIC, &abs);
  abs.tv_nsec += 20000000;
  if (abs.tv_nsec >= 1000000000) {
    abs.tv_sec++;
    abs.tv_nsec -= 1000000000;
  }
  r = futex(&w, FUTEX_WAIT_BITSET_PRIVATE, 5, &abs, FUTEX_BITSET_MATCH_ANY);
  P("futex: bitset wait to an absolute time: %s\n", r < 0 ? en(errno) : "woken");
}

/* 11: a signal to one thread */
static volatile int target_tid, handled_tid, target_stop;
static void h_usr1(int s) {
  (void)s;
  handled_tid = gettid();
}
static void *target_thread(void *a) {
  (void)a;
  target_tid = gettid();
  while (!target_stop) msleep(1);
  return NULL;
}
static void tgkill_one(void) {
  struct sigaction sa;
  memset(&sa, 0, sizeof sa);
  sa.sa_handler = h_usr1;
  sigaction(SIGUSR1, &sa, NULL);
  pthread_t t;
  if (!spawn(&t, target_thread, NULL)) {
    P("tgkill: no thread\n");
    return;
  }
  for (int i = 0; i < 1000 && !target_tid; i++) msleep(1);
  sigset_t m;
  sigemptyset(&m);
  sigaddset(&m, SIGUSR1);
  pthread_sigmask(SIG_BLOCK, &m, NULL);
  syscall(SYS_tgkill, getpid(), target_tid, SIGUSR1);
  for (int i = 0; i < 1000 && !handled_tid; i++) msleep(1);
  P("tgkill: handled by the target thread: %s\n", handled_tid && handled_tid == target_tid ? "yes" : "no");
  target_stop = 1;
  pthread_join(t, NULL);
  pthread_sigmask(SIG_UNBLOCK, &m, NULL);
}

/* 12: cancellation */
static int cpipe[2];
static void *reader_thread(void *a) {
  (void)a;
  char c;
  for (;;)
    if (read(cpipe[0], &c, 1) <= 0) msleep(1);
  return NULL;
}
static void cancel(void) {
  pthread_t t;
  if (pipe(cpipe) < 0 || !spawn(&t, reader_thread, NULL)) {
    P("cancel: no thread\n");
    return;
  }
  msleep(50);
  pthread_cancel(t);
  void *v = NULL;
  pthread_join(t, &v);
  P("cancel: a thread in read: %s\n", v == PTHREAD_CANCELED ? "canceled" : "not canceled");
  close(cpipe[0]);
  close(cpipe[1]);
}

/* 13: the set-id broadcast against sleeping threads (and the sleepers of 18) */
static volatile int sleepers_stop;
static void *sleeper(void *a) {
  long kind = (long)a % 3;
  volatile int w = 0;
  while (!sleepers_stop) {
    struct timespec t = {0, 2000000};
    if (kind == 0) {
      nanosleep(&t, NULL);
    } else if (kind == 1) {
      futex(&w, FUTEX_WAIT_PRIVATE, 0, &t, 0);
    } else {
      struct timeval tv = {0, 2000};
      select(0, NULL, NULL, NULL, &tv);
    }
  }
  return NULL;
}
static void setxid(void) {
  pthread_t t[24];
  int n = 0;
  for (long i = 0; i < 24; i++) n += spawn(&t[n], sleeper, (void *)i);
  msleep(50);
  gid_t g = getgid();
  int ok = 0;
  for (int i = 0; i < 200; i++) ok += setresgid(g, g, g) == 0;
  P("setxid broadcast to %d waiting threads: %d of 200\n", n, ok);
  sleepers_stop = 1;
  for (int i = 0; i < n; i++) pthread_join(t[i], NULL);
  sleepers_stop = 0;
}

/* 14: fork and posix_spawn from 4 threads at once */
static int forks_ok, spawns_ok;
static void *forker(void *a) {
  (void)a;
  for (int i = 0; i < 50; i++) {
    pid_t k = fork();
    if (k == 0) {
      char *m = malloc(65536);
      if (!m) _exit(1);
      memset(m, 7, 65536);
      _exit(m[65535]);
    }
    int st;
    if (k > 0 && waitpid(k, &st, 0) == k && WIFEXITED(st) && WEXITSTATUS(st) == 7)
      __atomic_add_fetch(&forks_ok, 1, __ATOMIC_SEQ_CST);
    pid_t s;
    char *argv[] = {"true", NULL};
    if (posix_spawn(&s, "/bin/true", NULL, NULL, argv, environ) == 0 && waitpid(s, &st, 0) == s && WIFEXITED(st) &&
        WEXITSTATUS(st) == 0)
      __atomic_add_fetch(&spawns_ok, 1, __ATOMIC_SEQ_CST);
  }
  return NULL;
}
static void forks(void) {
  pthread_t t[4];
  int n = 0;
  for (int i = 0; i < 4; i++) n += spawn(&t[n], forker, NULL);
  for (int i = 0; i < n; i++) pthread_join(t[i], NULL);
  P("fork from 4 threads: %d of 200; posix_spawn: %d of 200\n", forks_ok, spawns_ok);
}

/* 15-16: robust and priority-inheritance mutexes */
static void robust(void) {
  pthread_mutex_t *m = mmap(NULL, sizeof *m, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
  if (m == MAP_FAILED) {
    P("robust: %s\n", en(errno));
    return;
  }
  pthread_mutexattr_t at;
  pthread_mutexattr_init(&at);
  pthread_mutexattr_setpshared(&at, PTHREAD_PROCESS_SHARED);
  pthread_mutexattr_setrobust(&at, PTHREAD_MUTEX_ROBUST);
  pthread_mutex_init(m, &at);
  pid_t k = fork();
  if (k == 0) {
    pthread_mutex_lock(m);
    _exit(0);
  }
  waitpid(k, NULL, 0);
  int r = pthread_mutex_lock(m);
  P("robust: lock after the owner died: %s\n", r ? en(r) : "0");
  if (r == EOWNERDEAD) pthread_mutex_consistent(m);
  if (r == 0 || r == EOWNERDEAD) pthread_mutex_unlock(m);
  r = pthread_mutex_lock(m);
  P("robust: lock again: %s\n", r ? en(r) : "0");
  if (r == 0) pthread_mutex_unlock(m);
  munmap(m, sizeof *m);
}
static pthread_mutex_t pim;
static void pi(void) {
  pthread_mutexattr_t at;
  pthread_mutexattr_init(&at);
  pthread_mutexattr_setprotocol(&at, PTHREAD_PRIO_INHERIT);
  int r = pthread_mutex_init(&pim, &at);
  P("pi mutex: init %d\n", r);
  counter = 0;
  pthread_t t[8];
  int n = 0;
  for (int i = 0; i < 8; i++) n += spawn(&t[n], incr, &pim);
  for (int i = 0; i < n; i++) pthread_join(t[i], NULL);
  P("pi mutex: %ld of 160000\n", counter);
}

/* 17-18: a name, and an exec from a thread that is not the leader */
static char oldpid[32];
static void *execer(void *a) {
  (void)a;
  execl("/bin/sh", "sh", "-c",
        "p=$1; set -- /proc/$$/task/*; "
        "if [ \"$$\" = \"$p\" ] && [ \"$*\" = \"/proc/$$/task/$$\" ]; then w='same pid'; else w='another pid'; fi; "
        "echo \"exec from a thread: $w, one thread: $#\"",
        "sh", oldpid, (char *)NULL);
  P("exec from a thread: returned\n");
  exit(1);
}

int main(void) {
  setvbuf(stdout, NULL, _IONBF, 0);
  mutex();
  queue();
  barrier();
  rwlock();
  churn();
  futexes();
  tgkill_one();
  cancel();
  setxid();
  forks();
  robust();
  pi();
  char name[17] = {0};
  prctl(PR_SET_NAME, "probe-main");
  prctl(PR_GET_NAME, name);
  P("thread name: %s\n", name);
  pthread_t s[4], e;
  for (long i = 0; i < 4; i++) spawn(&s[i], sleeper, (void *)i);
  snprintf(oldpid, sizeof oldpid, "%d", getpid());
  if (!spawn(&e, execer, NULL)) {
    P("exec from a thread: no thread\n");
    return 1;
  }
  pthread_join(e, NULL);
  return 1;
}
C
cat > "$d/grp.c" <<'C'
#define _GNU_SOURCE
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

static int pfd[2];
static void *blocker(void *a) {
  (void)a;
  char c;
  for (;;)
    if (read(pfd[0], &c, 1) <= 0) pause();
  return NULL;
}
static void *exiter(void *a) {
  (void)a;
  struct timespec t = {0, 50000000};
  nanosleep(&t, NULL);
  exit(9);
}
int main(int argc, char **argv) {
  (void)argv;
  setvbuf(stdout, NULL, _IONBF, 0);
  int ex = argc > 1;
  if (pipe(pfd) < 0) return 2;
  for (int r = 1; r <= 50; r++) {
    pid_t k = fork();
    if (k == 0) {
      pthread_t t;
      for (int i = 0; i < 8; i++) pthread_create(&t, NULL, blocker, NULL);
      if (ex) pthread_create(&t, NULL, exiter, NULL);
      for (;;) pause();
    }
    if (!ex) {
      struct timespec t = {0, 20000000};
      nanosleep(&t, NULL);
      kill(k, SIGKILL);
    }
    int st = 0;
    waitpid(k, &st, 0);
    int ok = ex ? WIFEXITED(st) && WEXITSTATUS(st) == 9 : WIFSIGNALED(st) && WTERMSIG(st) == SIGKILL;
    if (!ok) {
      printf("round %d: status %x\n", r, st);
      return 1;
    }
  }
  printf("%s: 50 processes of 9 threads ended\n", ex ? "exit from a thread" : "kill of the group");
  return 0;
}
C
gcc -w -O2 -pthread -o "$d/thr" "$d/thr.c"
gcc -w -O2 -pthread -o "$d/grp" "$d/grp.c"
"$d/thr"
"$d/grp"
"$d/grp" exit
