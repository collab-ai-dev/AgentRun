# census: compare=output
# Threads and futexes under contention, as language runtimes and servers use them: plain,
# error-checking, recursive, robust and priority-inheritance mutexes, spin locks, raw futex waits,
# wakes and requeues (also between processes), condition variables, barriers, read-write locks,
# thread churn with key destructors, signals sent to one thread, cancellation at each kind of point,
# glibc's broadcast of a set-id call to every thread while they block, fork and posix_spawn from a
# process of many threads, and an exec from a thread that is not the leader. Every line is a count,
# an errno name or a verdict that does not depend on timing, so the native run gives the expected
# lines; a wait for another thread is bounded so that a lost wake prints a wrong count, not a hang.
d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT
cat > "$d/thr.c" <<'C'
#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <grp.h>
#include <limits.h>
#include <poll.h>
#include <pthread.h>
#include <semaphore.h>
#include <signal.h>
#include <spawn.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>
#include <linux/futex.h>
#include <sys/epoll.h>
#include <sys/mman.h>
#include <sys/syscall.h>
#include <sys/wait.h>

extern char **environ;
static char rbuf[8][32];
static int rnext;
static const char *R(long r) {
    char *b = rbuf[rnext++ % 8];
    if (r < 0) snprintf(b, 32, "%s", strerrorname_np((int)-r));
    else if (r == 0) snprintf(b, 32, "ok");
    else snprintf(b, 32, "%ld", r);
    return b;
}
static long fx(void *a, int op, int v, const void *t, void *a2, int v3) {
    long r = syscall(SYS_futex, a, op, v, t, a2, v3);
    return r < 0 ? -errno : r;
}
static void ms(int n) {
    struct timespec t = {n / 1000, (n % 1000) * 1000000L};
    while (nanosleep(&t, &t) && errno == EINTR) {}
}
#define UNTIL(cond) for (int w_ = 0; w_ < 5000 && !(cond); w_++) ms(1)
#define GO(t, f, a) do { if (pthread_create(&(t), NULL, f, (void *)(intptr_t)(a))) { puts("pthread_create failed"); exit(2); } } while (0)
static int count_tasks(void) {
    DIR *d = opendir("/proc/self/task");
    int n = 0;
    if (!d) return -1;
    for (struct dirent *e; (e = readdir(d));) n += e->d_name[0] != '.';
    closedir(d);
    return n;
}

static pthread_mutex_t m1 = PTHREAD_MUTEX_INITIALIZER, *mx;
static pthread_spinlock_t spl;
static atomic_int fw;
static long counter;
static int o1, o2;
static void *inc_mutex(void *a) { for (int i = 0; i < 20000; i++) { pthread_mutex_lock(mx); counter++; pthread_mutex_unlock(mx); } return a; }
static void *inc_spin(void *a) { for (int i = 0; i < 20000; i++) { pthread_spin_lock(&spl); counter++; pthread_spin_unlock(&spl); } return a; }
static void flk(atomic_int *f) {
    int c = 0;
    if (atomic_compare_exchange_strong(f, &c, 1)) return;
    if (c != 2) c = atomic_exchange(f, 2);
    while (c != 0) { fx(f, FUTEX_WAIT_PRIVATE, 2, NULL, NULL, 0); c = atomic_exchange(f, 2); }
}
static void funl(atomic_int *f) { if (atomic_fetch_sub(f, 1) != 1) { atomic_store(f, 0); fx(f, FUTEX_WAKE_PRIVATE, 1, NULL, NULL, 0); } }
static void *inc_futex(void *a) { for (int i = 0; i < 20000; i++) { flk(&fw); counter++; funl(&fw); } return a; }
static long crowd(int n, void *(*f)(void *)) {
    pthread_t t[16];
    counter = 0;
    for (int i = 0; i < n; i++) GO(t[i], f, i);
    for (int i = 0; i < n; i++) pthread_join(t[i], NULL);
    return counter;
}
static void *unlock_try(void *a) { o1 = pthread_mutex_unlock(mx); o2 = pthread_mutex_trylock(mx); if (!o2) pthread_mutex_unlock(mx); return a; }
static void *try_only(void *a) { o2 = pthread_mutex_trylock(mx); if (!o2) pthread_mutex_unlock(mx); return a; }
static void *die_holding(void *a) { pthread_mutex_lock(mx); return a; }
static void other(void *(*f)(void *)) { pthread_t t; GO(t, f, 0); pthread_join(t, NULL); }
static void mkmutex(pthread_mutex_t *m, int type, int robust, int proto, int pshared) {
    pthread_mutexattr_t a;
    pthread_mutexattr_init(&a);
    pthread_mutexattr_settype(&a, type);
    pthread_mutexattr_setrobust(&a, robust);
    pthread_mutexattr_setprotocol(&a, proto);
    pthread_mutexattr_setpshared(&a, pshared);
    pthread_mutex_init(m, &a);
}

static atomic_int tickets, took, fa, fb, rq_done;
static void *ticket_waiter(void *a) {
    for (;;) {
        int t = atomic_load(&tickets);
        if (t > 0) { if (atomic_compare_exchange_weak(&tickets, &t, t - 1)) { took++; return a; } continue; }
        fx(&tickets, FUTEX_WAIT_PRIVATE, 0, NULL, NULL, 0);
    }
}
static void *rq_waiter(void *a) { while (atomic_load(&fa) == 0) fx(&fa, FUTEX_WAIT_PRIVATE, 0, NULL, NULL, 0); rq_done++; return a; }

#define QN 16
static int q[QN], qh, qt, qc, consumed, waiting, go_, woke;
static long qsum;
static pthread_mutex_t qm = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t notfull = PTHREAD_COND_INITIALIZER, notempty = PTHREAD_COND_INITIALIZER, bc = PTHREAD_COND_INITIALIZER;
static void *producer(void *a) {
    int p = (int)(intptr_t)a;
    for (int i = 0; i < 10000; i++) {
        pthread_mutex_lock(&qm);
        while (qc == QN) pthread_cond_wait(&notfull, &qm);
        q[qt] = p * 10000 + i; qt = (qt + 1) % QN; qc++;
        pthread_cond_signal(&notempty);
        pthread_mutex_unlock(&qm);
    }
    return a;
}
static void *consumer(void *a) {
    pthread_mutex_lock(&qm);
    for (;;) {
        while (qc == 0 && consumed < 40000) pthread_cond_wait(&notempty, &qm);
        if (consumed == 40000) break;
        qsum += q[qh]; qh = (qh + 1) % QN; qc--; consumed++;
        pthread_cond_signal(&notfull);
        if (consumed == 40000) pthread_cond_broadcast(&notempty);
    }
    pthread_mutex_unlock(&qm);
    return a;
}
static void *bwaiter(void *a) { pthread_mutex_lock(&qm); waiting++; while (!go_) pthread_cond_wait(&bc, &qm); woke++; pthread_mutex_unlock(&qm); return a; }

static pthread_barrier_t bar;
static atomic_int serial, barbad;
static void *barrier_thread(void *a) {
    for (int i = 0; i < 1000; i++) { int r = pthread_barrier_wait(&bar); if (r == PTHREAD_BARRIER_SERIAL_THREAD) serial++; else if (r) barbad++; }
    return a;
}
static pthread_rwlock_t rw = PTHREAD_RWLOCK_INITIALIZER, rw2, rw3;
static long pa, pb;
static atomic_long torn;
static atomic_int got3;
static void *rw_writer(void *a) { for (int i = 0; i < 10000; i++) { pthread_rwlock_wrlock(&rw); pa++; pb++; pthread_rwlock_unlock(&rw); } return a; }
static void *rw_reader(void *a) { for (int i = 0; i < 20000; i++) { pthread_rwlock_rdlock(&rw); if (pa != pb) torn++; pthread_rwlock_unlock(&rw); } return a; }
static void *rw_tries(void *a) { o1 = pthread_rwlock_trywrlock(&rw2); o2 = pthread_rwlock_tryrdlock(&rw2); if (!o2) pthread_rwlock_unlock(&rw2); return a; }
static void *rw3_writer(void *a) { pthread_rwlock_wrlock(&rw3); got3 = 1; pthread_rwlock_unlock(&rw3); return a; }

static pthread_key_t key;
static atomic_long dtor_n, churn_n, det_n;
static void dtor(void *v) { (void)v; dtor_n++; }
static void *churn(void *a) { pthread_setspecific(key, (void *)1); churn_n++; return a; }
static void *detached(void *a) { pthread_setspecific(key, (void *)1); det_n++; return a; }

static __thread int myslot = -1;
static atomic_int hits[8], usr2_who = -1, rt_ok, stage, t_pend, u_pend, released;
static void h_usr1(int s) { (void)s; if (myslot >= 0 && myslot < 8) hits[myslot]++; }
static void h_usr2(int s) { (void)s; usr2_who = myslot; }
static void h_rt(int s, siginfo_t *si, void *c) { (void)s; (void)c; if (si->si_code == SI_QUEUE && si->si_value.sival_int == 42 && myslot == 3) rt_ok = 1; }
static void *sig_thread(void *a) {
    myslot = (int)(intptr_t)a;
    sigset_t s, u;
    sigemptyset(&u); sigaddset(&u, SIGUSR2);
    if (myslot == 12) pthread_sigmask(SIG_UNBLOCK, &u, NULL);
    if (myslot == 20) {  /* the target of a blocked thread-directed signal */
        stage = 1; UNTIL(stage == 2);
        sigpending(&s); t_pend = sigismember(&s, SIGUSR2); stage = 3;
        UNTIL(stage == 4);
        pthread_sigmask(SIG_UNBLOCK, &u, NULL);
        return a;
    }
    if (myslot == 21) { UNTIL(stage == 3); sigpending(&s); u_pend = sigismember(&s, SIGUSR2); stage = 4; return a; }
    UNTIL(released);
    return a;
}

static atomic_int cleaned, past_cancel, holding, ready, fstop, sready, sok, ssame;
static int cp[2];
static pthread_mutex_t cm = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t cc = PTHREAD_COND_INITIALIZER;
static void clean(void *a) { (void)a; cleaned++; }
static void clean_unlock(void *a) { pthread_mutex_unlock(a); cleaned++; }
static void *c_read(void *a) { char c; pthread_cleanup_push(clean, NULL); ready = 1; for (;;) read(cp[0], &c, 1); pthread_cleanup_pop(0); return a; }
static void *c_cond(void *a) { pthread_mutex_lock(&cm); pthread_cleanup_push(clean_unlock, &cm); ready = 1; for (;;) pthread_cond_wait(&cc, &cm); pthread_cleanup_pop(0); return a; }
static void *c_sleep(void *a) { pthread_cleanup_push(clean, NULL); ready = 1; for (;;) sleep(100); pthread_cleanup_pop(0); return a; }
static void *c_async(void *a) { volatile long n = 0; pthread_setcanceltype(PTHREAD_CANCEL_ASYNCHRONOUS, NULL); ready = 1; for (;;) n++; return a; }
static void *c_off(void *a) {
    pthread_setcancelstate(PTHREAD_CANCEL_DISABLE, NULL);
    ready = 1; UNTIL(holding == 2);
    past_cancel = 1;
    pthread_setcancelstate(PTHREAD_CANCEL_ENABLE, NULL);
    pthread_testcancel();
    past_cancel = 2;
    return a;
}
static const char *cancel_one(void *(*f)(void *)) {
    pthread_t t;
    void *res;
    cleaned = 0; ready = 0; holding = 0;
    GO(t, f, 0);
    UNTIL(ready);
    ms(20);
    pthread_cancel(t);
    holding = 2;
    pthread_join(t, &res);
    return res == PTHREAD_CANCELED ? "PTHREAD_CANCELED" : "returned";
}

static int sp[2][2], pp[2], ep[2], epfd;
static sem_t ssem;
static uid_t U0[3];
static gid_t G0[3];
static void *blocked(void *a) {
    int k = (int)(intptr_t)a, ok = 0;
    char c = 0;
    sready++;
    if (k < 2) ok = read(sp[k][0], &c, 1) == 1 && c == 'x';
    else if (k < 4) { pthread_mutex_lock(&cm); while (!released) pthread_cond_wait(&cc, &cm); pthread_mutex_unlock(&cm); ok = 1; }
    else if (k == 4) { while (!released) { struct timespec t = {0, 100000000}; nanosleep(&t, NULL); } ok = 1; }
    else if (k == 5) { struct pollfd p = {pp[0], POLLIN, 0}; int r; while ((r = poll(&p, 1, -1)) < 0 && errno == EINTR) {} ok = r == 1; }
    else if (k == 6) { int r; while ((r = sem_wait(&ssem)) && errno == EINTR) {} ok = r == 0; }
    else { struct epoll_event e; int r; while ((r = epoll_wait(epfd, &e, 1, -1)) < 0 && errno == EINTR) {} ok = r == 1; }
    uid_t u[3]; gid_t g[3];
    getresuid(&u[0], &u[1], &u[2]); getresgid(&g[0], &g[1], &g[2]);
    sok += ok;
    ssame += !memcmp(u, U0, sizeof u) && !memcmp(g, G0, sizeof g);
    return a;
}

static pthread_mutex_t held = PTHREAD_MUTEX_INITIALIZER;
static char *self;
static void *holder(void *a) { pthread_mutex_lock(&held); holding = 1; UNTIL(fstop); pthread_mutex_unlock(&held); return a; }
static void *busy(void *a) { while (!fstop) { free(malloc(1000 + 37 * (size_t)(intptr_t)a)); pthread_mutex_lock(&m1); counter++; pthread_mutex_unlock(&m1); } return a; }
static atomic_int spawned_ok;
static void *spawner(void *a) {
    for (int i = 0; i < 25; i++) {
        pid_t p; int st;
        char *av[] = {"true", NULL};
        if (posix_spawn(&p, "/bin/true", NULL, NULL, av, environ) == 0 && waitpid(p, &st, 0) == p && WIFEXITED(st) && !WEXITSTATUS(st)) spawned_ok++;
    }
    return a;
}
static void *exec_thread(void *a) {
    char pid[32];
    snprintf(pid, sizeof pid, "%d", getpid());
    char *av[] = {self, "after-exec", pid, NULL};
    execv(self, av);
    _exit(9);
}
static void *reader_forever(void *a) { char c; read(cp[0], &c, 1); return a; }

int main(int argc, char **argv) {
    self = argv[0];
    if (argc > 2 && !strcmp(argv[1], "after-exec"))
        return getpid() == atoi(argv[2]) && gettid() == getpid() && count_tasks() == 1 ? 0 : 3;
    setvbuf(stdout, NULL, _IOLBF, 0);
    pthread_t t[64];
    mx = &m1;
    printf("mutex: 16 threads x 20000 increments: %ld\n", crowd(16, inc_mutex));
    pthread_mutex_t em, rm;
    mkmutex(&em, PTHREAD_MUTEX_ERRORCHECK, PTHREAD_MUTEX_STALLED, PTHREAD_PRIO_NONE, 0);
    mx = &em; pthread_mutex_lock(&em);
    int relock = pthread_mutex_lock(&em);
    other(unlock_try);
    printf("mutex errorcheck: relock %s, unlock by another thread %s, its trylock %s\n", R(-relock), R(-o1), R(-o2));
    pthread_mutex_unlock(&em);
    mkmutex(&rm, PTHREAD_MUTEX_RECURSIVE, PTHREAD_MUTEX_STALLED, PTHREAD_PRIO_NONE, 0);
    mx = &rm;
    for (int i = 0; i < 3; i++) pthread_mutex_lock(&rm);
    other(unlock_try);
    int a1 = o1, a2 = o2;
    for (int i = 0; i < 3; i++) pthread_mutex_unlock(&rm);
    other(unlock_try);
    printf("mutex recursive: 3 deep, another thread's unlock %s and trylock %s; after 3 unlocks its trylock %s\n", R(-a1), R(-a2), R(-o2));
    pthread_spin_init(&spl, PTHREAD_PROCESS_PRIVATE);
    printf("spinlock: 8 threads x 20000 increments: %ld\n", crowd(8, inc_spin));
    printf("futex lock: 8 threads x 20000 increments: %ld\n", crowd(8, inc_futex));

    atomic_int w = 0;
    struct timespec t10 = {0, 10000000};
    printf("futex: wait on a changed value %s, wait 10 ms %s, wake with no waiter %ld, bitset 0 %s, unaligned word %s\n", R(fx(&w, FUTEX_WAIT_PRIVATE, 1, NULL, NULL, 0)), R(fx(&w, FUTEX_WAIT_PRIVATE, 0, &t10, NULL, 0)),
           fx(&w, FUTEX_WAKE_PRIVATE, 1, NULL, NULL, 0), R(fx(&w, FUTEX_WAIT_BITSET_PRIVATE, 0, NULL, NULL, 0)),
           R(fx((char *)&w + 1, FUTEX_WAKE_PRIVATE, 1, NULL, NULL, 0)));
    for (int i = 0; i < 6; i++) GO(t[i], ticket_waiter, i);
    for (int i = 0; i < 6; i++) { atomic_fetch_add(&tickets, 1); fx(&tickets, FUTEX_WAKE_PRIVATE, 1, NULL, NULL, 0); }
    for (int i = 0; i < 6; i++) pthread_join(t[i], NULL);
    printf("futex semaphore: 6 waiters, 6 posts: taken %d, left %d\n", (int)took, (int)tickets);
    for (int i = 0; i < 4; i++) GO(t[i], rq_waiter, i);
    long wrongval = fx(&fa, FUTEX_CMP_REQUEUE_PRIVATE, 0, (void *)(long)INT_MAX, &fb, 1), moved = 0;
    for (int i = 0; i < 5000 && moved < 4; i++) { long r = fx(&fa, FUTEX_CMP_REQUEUE_PRIVATE, 0, (void *)(long)INT_MAX, &fb, 0); if (r > 0) moved += r; ms(1); }
    atomic_store(&fa, 1);
    long woken = fx(&fb, FUTEX_WAKE_PRIVATE, INT_MAX, NULL, NULL, 0);
    fx(&fa, FUTEX_WAKE_PRIVATE, INT_MAX, NULL, NULL, 0);
    for (int i = 0; i < 4; i++) pthread_join(t[i], NULL);
    printf("futex requeue: wrong value %s; sleepers moved %ld; one wake of the second word woke %s; returned %d\n", R(wrongval), moved, R(woken), (int)rq_done);
    atomic_int *sw = mmap(NULL, 4096, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
    if (sw == MAP_FAILED) return 2;
    pid_t p = fork();
    if (p == 0) {
        for (int i = 0; i < 2000; i++) {
            int v;
            while ((v = atomic_load(sw)) != 2 * i + 1) fx(sw, FUTEX_WAIT, v, NULL, NULL, 0);
            atomic_store(sw, 2 * i + 2); fx(sw, FUTEX_WAKE, 1, NULL, NULL, 0);
        }
        _exit(0);
    }
    for (int i = 0; i < 2000; i++) {
        int v;
        atomic_store(sw, 2 * i + 1); fx(sw, FUTEX_WAKE, 1, NULL, NULL, 0);
        while ((v = atomic_load(sw)) != 2 * i + 2) fx(sw, FUTEX_WAIT, v, NULL, NULL, 0);
    }
    int st;
    printf("futex between processes: 2000 round trips: %s\n", waitpid(p, &st, 0) == p && st == 0 ? "ok" : "failed");

    for (int i = 0; i < 4; i++) { GO(t[i], producer, i); GO(t[4 + i], consumer, i); }
    for (int i = 0; i < 8; i++) pthread_join(t[i], NULL);
    printf("cond: 4 producers, 4 consumers, a queue of 16: %d items, sum right: %s\n", consumed, qsum == 799980000L ? "yes" : "no");
    for (int i = 0; i < 12; i++) GO(t[i], bwaiter, i);
    for (int i = 0; i < 5000; i++) { pthread_mutex_lock(&qm); int all = waiting == 12; if (all) { go_ = 1; pthread_cond_broadcast(&bc); } pthread_mutex_unlock(&qm); if (all) break; ms(1); }
    for (int i = 0; i < 12; i++) pthread_join(t[i], NULL);
    pthread_condattr_t ca;
    pthread_cond_t tc;
    pthread_condattr_init(&ca); pthread_condattr_setclock(&ca, CLOCK_MONOTONIC); pthread_cond_init(&tc, &ca);
    struct timespec ab;
    clock_gettime(CLOCK_MONOTONIC, &ab); ab.tv_nsec += 20000000; if (ab.tv_nsec >= 1000000000) { ab.tv_sec++; ab.tv_nsec -= 1000000000; }
    pthread_mutex_lock(&qm);
    int tw = pthread_cond_timedwait(&tc, &qm, &ab);
    pthread_mutex_unlock(&qm);
    printf("cond: broadcast woke %d of 12 waiters; a monotonic timed wait with no signal %s\n", woke, R(-tw));
    pthread_barrier_init(&bar, NULL, 8);
    for (int i = 0; i < 8; i++) GO(t[i], barrier_thread, i);
    for (int i = 0; i < 8; i++) pthread_join(t[i], NULL);
    printf("barrier: 8 threads x 1000 rounds: serial thread %d times, other answers %d\n", (int)serial, (int)barbad);
    for (int i = 0; i < 4; i++) GO(t[i], rw_writer, i);
    for (int i = 0; i < 8; i++) GO(t[4 + i], rw_reader, i);
    for (int i = 0; i < 12; i++) pthread_join(t[i], NULL);
    printf("rwlock: 4 writers x 10000, 8 readers x 20000: torn pairs %ld, final %ld\n", (long)torn, pa);
    pthread_rwlock_init(&rw2, NULL);
    pthread_rwlock_rdlock(&rw2); other(rw_tries); int r1 = o1, r2 = o2; pthread_rwlock_unlock(&rw2);
    pthread_rwlock_wrlock(&rw2); other(rw_tries); int own = pthread_rwlock_rdlock(&rw2); pthread_rwlock_unlock(&rw2);
    printf("rwlock: read held: trywrlock %s, tryrdlock %s; write held: trywrlock %s, tryrdlock %s, own rdlock %s\n", R(-r1), R(-r2), R(-o1), R(-o2), R(-own));
    pthread_rwlockattr_t ra;
    pthread_rwlockattr_init(&ra);
    pthread_rwlockattr_setkind_np(&ra, PTHREAD_RWLOCK_PREFER_WRITER_NONRECURSIVE_NP);
    pthread_rwlock_init(&rw3, &ra);
    pthread_rwlock_rdlock(&rw3);
    GO(t[0], rw3_writer, 0);
    int tr = 0;
    for (int i = 0; i < 5000; i++) { tr = pthread_rwlock_tryrdlock(&rw3); if (tr) break; pthread_rwlock_unlock(&rw3); ms(1); }
    pthread_rwlock_unlock(&rw3);
    pthread_join(t[0], NULL);
    printf("rwlock writer-preferring: a new reader while a writer waits %s; the writer got it: %s\n", R(-tr), got3 ? "yes" : "no");

    pthread_mutex_t rb, *sm = (pthread_mutex_t *)(sw + 64);
    mkmutex(&rb, PTHREAD_MUTEX_NORMAL, PTHREAD_MUTEX_ROBUST, PTHREAD_PRIO_NONE, 0);
    mx = &rb; other(die_holding);
    int d1 = pthread_mutex_lock(&rb), d2 = pthread_mutex_consistent(&rb);
    pthread_mutex_unlock(&rb);
    int d3 = pthread_mutex_lock(&rb);
    pthread_mutex_unlock(&rb);
    other(die_holding);
    int d4 = pthread_mutex_lock(&rb);
    pthread_mutex_unlock(&rb);
    int d5 = pthread_mutex_lock(&rb);
    printf("robust: owner died %s, consistent %s, next lock %s; left inconsistent, next lock %s\n", R(-d1), R(-d2), R(-d3), R(-d5));
    (void)d4;
    mkmutex(sm, PTHREAD_MUTEX_NORMAL, PTHREAD_MUTEX_ROBUST, PTHREAD_PRIO_NONE, PTHREAD_PROCESS_SHARED);
    if ((p = fork()) == 0) { pthread_mutex_lock(sm); _exit(0); }
    waitpid(p, &st, 0);
    int d6 = pthread_mutex_lock(sm);
    pthread_mutex_consistent(sm); pthread_mutex_unlock(sm);
    printf("robust between processes: a child died holding it: %s\n", R(-d6));
    pthread_mutex_t pi, pe, pr;
    mkmutex(&pi, PTHREAD_MUTEX_NORMAL, PTHREAD_MUTEX_STALLED, PTHREAD_PRIO_INHERIT, 0);
    mx = &pi;
    printf("pi: 8 threads x 20000 increments: %ld\n", crowd(8, inc_mutex));
    pthread_mutex_lock(&pi); other(try_only); pthread_mutex_unlock(&pi);
    mkmutex(&pe, PTHREAD_MUTEX_ERRORCHECK, PTHREAD_MUTEX_STALLED, PTHREAD_PRIO_INHERIT, 0);
    pthread_mutex_lock(&pe); int pre = pthread_mutex_lock(&pe); pthread_mutex_unlock(&pe);
    mkmutex(&pr, PTHREAD_MUTEX_NORMAL, PTHREAD_MUTEX_ROBUST, PTHREAD_PRIO_INHERIT, 0);
    mx = &pr; other(die_holding);
    int prd = pthread_mutex_lock(&pr);
    pthread_mutex_consistent(&pr); pthread_mutex_unlock(&pr);
    printf("pi: trylock held elsewhere %s; errorcheck relock %s; robust owner died %s\n", R(-o2), R(-pre), R(-prd));

    pthread_key_create(&key, dtor);
    for (int i = 0; i < 2000; i += 64) {
        int n = 2000 - i < 64 ? 2000 - i : 64;
        for (int j = 0; j < n; j++) GO(t[j], churn, j);
        for (int j = 0; j < n; j++) pthread_join(t[j], NULL);
    }
    pthread_attr_t da;
    pthread_attr_init(&da);
    pthread_attr_setdetachstate(&da, PTHREAD_CREATE_DETACHED);
    for (int i = 0; i < 500; i++) {
        pthread_t x;
        if (pthread_create(&x, &da, detached, NULL)) { puts("pthread_create failed"); return 2; }
        if (i % 50 == 49) UNTIL(det_n == i + 1);
    }
    for (int i = 0; i < 2000 && count_tasks() != 1; i++) ms(5);
    printf("churn: joined %ld, detached ended %ld, threads left %d, key destructors %ld\n", (long)churn_n, (long)det_n, count_tasks(), (long)dtor_n);

    sigset_t u2;
    sigemptyset(&u2); sigaddset(&u2, SIGUSR2);
    pthread_sigmask(SIG_BLOCK, &u2, NULL);
    signal(SIGUSR1, h_usr1);
    signal(SIGUSR2, h_usr2);
    struct sigaction sa = {0};
    sa.sa_sigaction = h_rt; sa.sa_flags = SA_SIGINFO;
    sigaction(SIGRTMIN, &sa, NULL);
    for (int i = 0; i < 8; i++) GO(t[i], sig_thread, i);
    ms(20);
    for (int i = 0; i < 8; i++) pthread_kill(t[i], SIGUSR1);
    int each = 0;
    for (int w2 = 0; w2 < 5000 && each != 8; w2++) { each = 0; for (int i = 0; i < 8; i++) each += hits[i] == 1; if (each != 8) ms(1); }
    union sigval sv = {.sival_int = 42};
    pthread_sigqueue(t[3], SIGRTMIN, sv);
    UNTIL(rt_ok);
    released = 1;
    for (int i = 0; i < 8; i++) pthread_join(t[i], NULL);
    printf("signal: SIGUSR1 to each of 8 threads, handled once by its target: %d; sigqueue value 42 code SI_QUEUE in its target: %s\n", each, rt_ok ? "yes" : "no");
    released = 0; stage = 0;
    GO(t[0], sig_thread, 20); GO(t[1], sig_thread, 21);
    UNTIL(stage == 1);
    pthread_kill(t[0], SIGUSR2);
    stage = 2;
    pthread_join(t[0], NULL); pthread_join(t[1], NULL);
    printf("signal: blocked in its target: pending there %s, in another thread %s, delivered there on unblock %s\n", t_pend ? "yes" : "no", u_pend ? "yes" : "no", usr2_who == 20 ? "yes" : "no");
    usr2_who = -1;
    for (int i = 0; i < 4; i++) GO(t[i], sig_thread, 10 + i);
    ms(20);
    kill(getpid(), SIGUSR2);
    UNTIL(usr2_who != -1);
    released = 1;
    for (int i = 0; i < 4; i++) pthread_join(t[i], NULL);
    printf("signal: to the process, taken by the one thread that unblocks it: %s; tgkill with a wrong process %s\n", usr2_who == 12 ? "yes" : "no",
           R(syscall(SYS_tgkill, getppid(), gettid(), 0) < 0 ? -errno : 0));

    if (pipe(cp)) return 2;
    const char *cr = cancel_one(c_read);
    printf("cancel: blocked in read %s, cleanup handlers run %d\n", cr, (int)cleaned);
    cr = cancel_one(c_cond);
    int freed = pthread_mutex_trylock(&cm) == 0;
    if (freed) pthread_mutex_unlock(&cm);
    printf("cancel: in a condition wait %s, cleanup unlocked the mutex: %s\n", cr, freed ? "yes" : "no");
    cr = cancel_one(c_sleep);
    printf("cancel: in sleep %s, cleanup handlers run %d\n", cr, (int)cleaned);
    cr = cancel_one(c_async);
    printf("cancel: asynchronous in a busy loop %s\n", cr);
    cr = cancel_one(c_off);
    printf("cancel: disabled, then enabled and tested %s, ran past the request: %s\n", cr, past_cancel == 1 ? "yes" : "no");

    getresuid(&U0[0], &U0[1], &U0[2]); getresgid(&G0[0], &G0[1], &G0[2]);
    if (pipe(sp[0]) || pipe(sp[1]) || pipe(pp) || pipe(ep)) return 2;
    sem_init(&ssem, 0, 0);
    epfd = epoll_create1(0);
    struct epoll_event ee = {.events = EPOLLIN};
    epoll_ctl(epfd, EPOLL_CTL_ADD, ep[0], &ee);
    released = 0;
    for (int i = 0; i < 8; i++) GO(t[i], blocked, i);
    UNTIL(sready == 8);
    ms(50);
    int s1 = setresuid(U0[0], U0[1], U0[2]) ? -errno : 0, s2 = setresgid(G0[0], G0[1], G0[2]) ? -errno : 0;
    int s3 = setgroups(0, NULL) ? -errno : 0;
    pthread_mutex_lock(&cm); released = 1; pthread_cond_broadcast(&cc); pthread_mutex_unlock(&cm);
    if (write(sp[0][1], "x", 1) + write(sp[1][1], "x", 1) + write(pp[1], "x", 1) + write(ep[1], "x", 1) != 4) return 2;
    sem_post(&ssem);
    for (int i = 0; i < 8; i++) pthread_join(t[i], NULL);
    printf("setid: while 8 threads block: setresuid %s, setresgid %s, setgroups as a user %s\n", R(s1), R(s2), R(s3));
    printf("setid: blocked calls that ended with their own answer %d, threads whose ids match the caller's %d\n", (int)sok, (int)ssame);

    fstop = 0; holding = 0;
    GO(t[0], holder, 0);
    for (int i = 1; i < 16; i++) GO(t[i], busy, i);
    UNTIL(holding);
    int forked_ok = 0;
    for (int i = 0; i < 100; i++) {
        if ((p = fork()) == 0) {
            void *m = malloc(1 << 20);
            _exit(count_tasks() == 1 && m && pthread_mutex_trylock(&held) == EBUSY ? 0 : 1);
        }
        if (p > 0 && waitpid(p, &st, 0) == p && st == 0) forked_ok++;
    }
    fstop = 1;
    for (int i = 0; i < 16; i++) pthread_join(t[i], NULL);
    printf("fork: 100 forks beside 16 running threads: one thread, malloc working, a mutex held elsewhere still locked: %d\n", forked_ok);
    for (int i = 0; i < 8; i++) GO(t[i], spawner, i);
    for (int i = 0; i < 8; i++) pthread_join(t[i], NULL);
    char *mv[] = {"x", NULL}, *sv7[] = {"sh", "-c", "exit 7", NULL};
    int sm1 = posix_spawn(&p, "/nonexistent/program", NULL, NULL, mv, environ);
    int sm2 = posix_spawn(&p, "/bin/sh", NULL, NULL, sv7, environ);
    if (!sm2) waitpid(p, &st, 0);
    printf("spawn: 8 threads x 25 posix_spawn of true: exited 0: %d; a missing program %s; sh exiting 7: %d\n", (int)spawned_ok, R(-sm1), sm2 ? -1 : WEXITSTATUS(st));
    if ((p = fork()) == 0) {
        pthread_t x;
        for (int i = 0; i < 3; i++) GO(x, reader_forever, i);
        GO(x, exec_thread, 0);
        pthread_join(x, NULL);
        _exit(8);
    }
    waitpid(p, &st, 0);
    printf("exec from a thread that is not the leader: status %d (0: same pid, the thread's id is the pid, one thread)\n", WIFEXITED(st) ? WEXITSTATUS(st) : 128 + WTERMSIG(st));
    return 0;
}
C
gcc -w -O1 -pthread -o "$d/thr" "$d/thr.c" || exit 1
"$d/thr"
