# census: compare=output
# Memory as runtimes, JITs and databases use it: a reservation split by mprotect and munmap, sharing
# and copy-on-write across fork, madvise, mremap (also of a range the application made of several
# mappings, against what the kernel holds as one), fixed placements, memfd seals, POSIX and System V
# shared memory, System V semaphores and message queues, POSIX message queues, code written then run,
# the program break, a large stack touched from its low end, locked memory, and another process's
# memory. Each line is a verdict or a count that does not depend on timing or on where the kernel put
# a mapping; the program's status is the workload's (set -e).
set -e
d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT
cat > "$d/mem.c" <<'C'
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <mqueue.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/msg.h>
#include <sys/resource.h>
#include <sys/sem.h>
#include <sys/shm.h>
#include <sys/stat.h>
#include <sys/uio.h>
#include <sys/wait.h>
#include <unistd.h>

#ifndef MREMAP_DONTUNMAP
#define MREMAP_DONTUNMAP 4
#endif
#ifndef F_SEAL_FUTURE_WRITE
#define F_SEAL_FUTURE_WRITE 0x0010
#endif
#define MiB (1L << 20)
#define GiB (1L << 30)
#define RW (PROT_READ | PROT_WRITE)
#define ANON (MAP_PRIVATE | MAP_ANONYMOUS)
#define YN(c) ((c) ? "yes" : "no")
#define FAILED(p) ((void *)(p) == MAP_FAILED)

static char rbuf[32][64];
static int rnext;
static const char *en(int e) { const char *n = strerrorname_np(e); return n ? n : "E?"; }
/* R: ok for 0, the decimal of a positive result, else the errno's name; RP: ok or the errno's name. */
static const char *rv(long r, int e) {
    char *b = rbuf[rnext++ & 31];
    if (r == 0) return "ok";
    if (r < 0) return en(e);
    snprintf(b, 64, "%ld", r);
    return b;
}
#define R(x) ({ long r_ = (long)(x); rv(r_ < 0 ? -1 : r_, errno); })
#define RP(p) ({ void *p_ = (void *)(p); FAILED(p_) ? en(errno) : "ok"; })

static long P;
static int pk[2];
/* A byte of our own memory, or -1 where nothing readable is mapped: the kernel copies it out. */
static int peek(const void *a) {
    unsigned char c;
    if (write(pk[1], a, 1) != 1) return -1;
    return read(pk[0], &c, 1) == 1 ? c : -1;
}
/* The lines of /proc/self/maps over [lo, hi); the last one's permissions into perm. */
static int maps_over(const void *lo, const void *hi, char *perm) {
    FILE *f = fopen("/proc/self/maps", "r");
    char line[4096], pr[8];
    unsigned long s, e;
    int n = 0;
    while (f && fgets(line, sizeof line, f))
        if (sscanf(line, "%lx-%lx %7s", &s, &e, pr) == 3 && s < (unsigned long)hi && e > (unsigned long)lo) {
            n++;
            if (perm) strcpy(perm, pr);
        }
    if (f) fclose(f);
    return n;
}
static pid_t xfork(void) { fflush(stdout); return fork(); }
static int reap(pid_t p) { int s = 0; while (waitpid(p, &s, 0) < 0 && errno == EINTR) {} return s; }
static char *map(void *at, size_t len, int prot, int flags) { return mmap(at, len, prot, flags, -1, 0); }
static void put_code(unsigned char *p, int v) {
    unsigned char c[6] = {0xb8, v & 0xff, (v >> 8) & 0xff, (v >> 16) & 0xff, (v >> 24) & 0xff, 0xc3}; /* mov eax, v; ret */
    memcpy(p, c, 6);
    __builtin___clear_cache((char *)p, (char *)p + 6);
}
static int run_code(void *p) { return ((int (*)(void))p)(); }

/* Twelve pages reserved; the source at page 1 and the destination at page 6, each 4 pages: the
   source then holds 11, 12, 13 at pages 0, 1, 3, its page 1 read-only and its page 2 unmapped. */
static char *fixed_setup(char **src, char **dst) {
    char *res = map(NULL, 12 * P, PROT_NONE, ANON);
    *src = map(res + P, 4 * P, RW, ANON | MAP_FIXED);
    *dst = map(res + 6 * P, 4 * P, RW, ANON | MAP_FIXED);
    (*src)[0] = 11, (*src)[P] = 12, (*src)[3 * P] = 13, (*dst)[2 * P] = 14;
    mprotect(*src + P, P, PROT_READ);
    munmap(*src + 2 * P, P);
    return res;
}

static char *f;

static void mappings(void) {
    char *res = map(NULL, GiB, PROT_NONE, ANON | MAP_NORESERVE), *mid = res + 64 * MiB;
    const char *r0 = RP(res), *r1 = FAILED(res) ? "-" : R(mprotect(mid, 64 * MiB, RW));
    int open64 = !FAILED(res) && !strcmp(r1, "ok");
    if (open64) memset(mid, 7, 64 * MiB);
    printf("reserve 1 GiB: %s\nmprotect 64 MiB of it: %s\nmappings over the reservation: %d\n", r0, r1, maps_over(res, res + GiB, NULL));
    const char *r2 = R(munmap(res + 96 * MiB, MiB));
    int n = maps_over(res, res + GiB, NULL);
    long sum = 0, pages = 32 * MiB / P;
    for (long i = 0; open64 && i < pages; i++) sum += mid[i * P];
    printf("munmap 1 MiB in the middle: %s, mappings %d\nthe pages before the hole kept their data: %s\nmprotect over the hole: %s\n",
           r2, n, YN(open64 && sum == 7 * pages), R(mprotect(res + 95 * MiB, 2 * MiB, PROT_READ)));
    munmap(res, GiB);

    int *sh = (int *)map(NULL, P, RW, MAP_SHARED | MAP_ANONYMOUS), *pv = (int *)map(NULL, P, RW, ANON);
    *sh = 1, *pv = 1;
    pid_t c = xfork();
    if (c == 0) *sh = 2, *pv = 2, _exit(*sh == 2 && *pv == 2 ? 0 : 1);
    int s = reap(c);
    printf("after a child's writes: shared %d, private %d, the child saw its own %s\n", *sh, *pv, YN(WIFEXITED(s) && !WEXITSTATUS(s)));
    char *df = map(NULL, P, RW, ANON), *wf = map(NULL, P, RW, ANON);
    madvise(df, P, MADV_DONTFORK);
    if ((c = xfork()) == 0) *(volatile char *)df = 2, _exit(0);
    s = reap(c);
    wf[0] = 5;
    madvise(wf, P, MADV_WIPEONFORK);
    if ((c = xfork()) == 0) _exit(wf[0]);
    int w = reap(c);
    printf("MADV_DONTFORK, then a child touches it: %s\nMADV_WIPEONFORK: the child reads %d, the parent %d\n",
           WIFSIGNALED(s) && WTERMSIG(s) == SIGSEGV ? "SIGSEGV" : "no fault", WIFEXITED(w) ? WEXITSTATUS(w) : -1, wf[0]);

    char *a = map(NULL, 16 * P, RW, ANON);
    memset(a, 9, 16 * P);
    const char *m1 = R(madvise(a, 16 * P, MADV_DONTNEED));
    int after = a[P];
    memset(a, 9, 16 * P);
    const char *m2 = R(madvise(a, 16 * P, MADV_FREE)), *m3 = R(madvise(a, 16 * P, MADV_WILLNEED));
    const char *m4 = R(madvise(a, 16 * P, MADV_HUGEPAGE)), *m5 = R(madvise(a, 16 * P, MADV_COLD));
    const char *m6 = R(madvise(a, 16 * P, MADV_PAGEOUT));
    printf("MADV_DONTNEED: %s, then reads %d\nMADV_FREE: %s; MADV_WILLNEED: %s; MADV_HUGEPAGE: %s; MADV_COLD: %s; MADV_PAGEOUT: %s\n",
           m1, after, m2, m3, m4, m5, m6);
    printf("madvise of an unknown advice: %s\n", R(madvise(a, P, 999)));
    memset(a, 3, 16 * P);
    char *g = mremap(a, 16 * P, 4096 * P, MREMAP_MAYMOVE);
    const char *m8 = RP(g);
    int gk = !FAILED(g) && g[15 * P] == 3;
    f = map(NULL, 2 * P, RW, ANON);
    char *mv = FAILED(g) ? MAP_FAILED : mremap(g, P, P, MREMAP_MAYMOVE | MREMAP_FIXED, f);
    const char *m9 = RP(mv);
    printf("mremap to 16 MiB: %s, data kept %s\nmremap to a fixed place: %s, data %d\n", m8, YN(gk), m9, peek(f));
    char *dr = FAILED(g) ? MAP_FAILED : mremap(g + P, P, P, MREMAP_MAYMOVE | MREMAP_DONTUNMAP, NULL);
    const char *d1 = RP(dr);
    int old = FAILED(dr) ? -2 : peek(g + P);
    printf("MREMAP_DONTUNMAP: %s, the old range reads %s\n", d1, old == -2 ? "-" : old == 0 ? "zero" : "kept data");
    if (!FAILED(dr)) munmap(dr, P);
    munmap(FAILED(g) ? a : g, FAILED(g) ? 16 * P : 4096 * P);

    /* A range the application made of parts, against the mapping the kernel holds. */
    char *x = map(NULL, 4 * P, RW, ANON);
    map(x + 2 * P, 2 * P, RW, ANON | MAP_FIXED);
    char *xr = mremap(x, 4 * P, 8 * P, MREMAP_MAYMOVE);
    printf("mremap across two mappings side by side: %s\n", RP(xr));
    if (!FAILED(xr)) xr[0] = 1, xr[7 * P] = 1, munmap(xr, 8 * P);
    else munmap(x, 4 * P);
    x = map(NULL, 4 * P, RW, ANON);
    mprotect(x + P, P, PROT_READ), mprotect(x + P, P, RW);
    x[0] = 7, x[3 * P] = 8;
    xr = mremap(x, 4 * P, 8 * P, MREMAP_MAYMOVE);
    const char *x1 = RP(xr);
    printf("mremap of a mapping that a protection change split and made whole: %s, data kept %s\n", x1, YN(!FAILED(xr) && xr[0] == 7 && xr[3 * P] == 8));
    munmap(FAILED(xr) ? x : xr, FAILED(xr) ? 4 * P : 8 * P);
    x = map(NULL, 4 * P, RW, ANON);
    mprotect(x + P, P, PROT_READ);
    int parts = maps_over(x, x + 4 * P, NULL);
    mprotect(x + P, P, RW);
    printf("the lines of maps for a mapping of three parts: %d, and made whole again: %d\n", parts, maps_over(x, x + 4 * P, NULL));
    munmap(x, 4 * P);
    char *src, *dst, *rs = fixed_setup(&src, &dst);
    printf("mremap of three mappings to a fixed place with a new length: %s\n", RP(mremap(src, 4 * P, 5 * P, MREMAP_MAYMOVE | MREMAP_FIXED, dst)));
    munmap(rs, 12 * P);
    rs = fixed_setup(&src, &dst);
    char *mr = mremap(src, 4 * P, 4 * P, MREMAP_MAYMOVE | MREMAP_FIXED, dst);
    printf("mremap of three mappings and a gap to a fixed place: %s", RP(mr));
    if (mr == dst) {
        int kept3 = peek(dst) == 11 && peek(dst + P) == 12 && peek(dst + 3 * P) == 13;
        int there = mprotect(dst + P, P, PROT_READ) == 0 && maps_over(dst + P, dst + 2 * P, NULL) == 1;
        int under = peek(dst + 2 * P) == 14, gone = msync(src, P, MS_ASYNC) < 0 && errno == ENOMEM;
        printf(", data kept %s, the part to read %s, the place under the gap %s, the old range %s", YN(kept3), there ? "is there" : "is gone",
               under ? "as it was" : "changed", gone ? "unmapped" : "still mapped");
    }
    printf("\n");
    munmap(rs, 12 * P);
    char *f1 = map(NULL, 4 * P, RW, ANON), *f2 = map(NULL, 4 * P, RW, ANON);
    munmap(f1, P);
    printf("mremap to a fixed place of a range that a gap starts: %s\n", RP(mremap(f1, 4 * P, 4 * P, MREMAP_MAYMOVE | MREMAP_FIXED, f2)));
    munmap(f1, 4 * P), munmap(f2, 4 * P);

    const char *n1 = RP(map(f, P, RW, ANON | MAP_FIXED_NOREPLACE));
    char *pop = map(NULL, 256 * P, RW, ANON | MAP_POPULATE);
    printf("MAP_FIXED_NOREPLACE over a mapping: %s\nMAP_POPULATE: %s\n", n1, RP(pop));
    const char *n3 = RP(map((void *)4096, P, PROT_READ, ANON | MAP_FIXED));
    void *hint = (void *)(1UL << 46);
    char *h = map(hint, P, RW, ANON);
    const char *n4 = RP(h);
    printf("a fixed mapping below mmap_min_addr: %s\na hint inside the user range: %s, honored %s\n", n3, n4, YN(h == hint));
    if (!FAILED(h)) munmap(h, P);
    const char *n5 = RP(map(NULL, 0, RW, ANON)), *n6 = FAILED(pop) ? "-" : R(munmap(pop + 1, P));
    printf("a length of 0: %s; an unaligned munmap: %s\n", n5, n6);
}

static void sharing(void) {
    int mfd = memfd_create("probe", MFD_CLOEXEC | MFD_ALLOW_SEALING);
    char link[64], target[256] = "";
    snprintf(link, sizeof link, "/proc/self/fd/%d", mfd);
    ssize_t tl = readlink(link, target, sizeof target - 1);
    if (tl > 0) target[tl] = 0;
    (void)!write(mfd, "sealed data", 11);
    char *mm = mmap(NULL, P, PROT_READ, MAP_SHARED, mfd, 0);
    printf("memfd: the link reads %s\nmemfd: a mapping reads %.11s\n", target, FAILED(mm) ? en(errno) : mm);
    const char *s1 = R(fcntl(mfd, F_ADD_SEALS, F_SEAL_WRITE));
    if (!FAILED(mm)) munmap(mm, P);
    const char *s2 = R(fcntl(mfd, F_ADD_SEALS, F_SEAL_WRITE | F_SEAL_SHRINK | F_SEAL_GROW));
    printf("F_SEAL_WRITE while a shared mapping may write: %s\nF_ADD_SEALS write, shrink, grow: %s; F_GET_SEALS %d\n", s1, s2, fcntl(mfd, F_GET_SEALS));
    const char *s3 = R(write(mfd, "x", 1)), *s4 = R(ftruncate(mfd, 0)), *s5 = RP(mmap(NULL, P, RW, MAP_SHARED, mfd, 0));
    fcntl(mfd, F_ADD_SEALS, F_SEAL_SEAL);
    printf("then a write: %s; ftruncate: %s; a writable shared mapping: %s; F_SEAL_SEAL then a new seal: %s\n", s3, s4, s5,
           R(fcntl(mfd, F_ADD_SEALS, F_SEAL_FUTURE_WRITE)));
    int plain = memfd_create("noseal", 0);
    printf("a memfd without MFD_ALLOW_SEALING: F_ADD_SEALS %s\n", R(fcntl(plain, F_ADD_SEALS, F_SEAL_WRITE)));
    close(mfd), close(plain);

    char name[64];
    snprintf(name, sizeof name, "/mem-probe-%d", (int)getpid());
    int so = shm_open(name, O_CREAT | O_EXCL | O_RDWR, 0600);
    (void)!ftruncate(so, P);
    int *sp = mmap(NULL, P, RW, MAP_SHARED, so, 0);
    pid_t c = xfork();
    if (c == 0) {
        int fd = shm_open(name, O_RDWR, 0);
        int *p = mmap(NULL, P, RW, MAP_SHARED, fd, 0);
        if (!FAILED(p)) *p = 4242;
        _exit(0);
    }
    reap(c);
    printf("shm_open between processes: %d; O_EXCL again %s\n", FAILED(sp) ? -1 : *sp, R(shm_open(name, O_CREAT | O_EXCL | O_RDWR, 0600)));
    shm_unlink(name);

    int id = shmget(IPC_PRIVATE, MiB, IPC_CREAT | 0600);
    char *at = shmat(id, NULL, 0);
    if ((c = xfork()) == 0) {
        char *p = shmat(id, NULL, 0);
        if (!FAILED(p)) ((int *)p)[1000] = 77, shmdt(p);
        _exit(0);
    }
    reap(c);
    struct shmid_ds ds = {0};
    shmctl(id, IPC_STAT, &ds);
    printf("System V shm: the child's write %d, size %zu, attaches %lu\n", FAILED(at) ? -1 : ((int *)at)[1000], (size_t)ds.shm_segsz,
           (unsigned long)ds.shm_nattch);
    if (!FAILED(at)) shmdt(at);
    shmctl(id, IPC_RMID, NULL);
    char *again = shmat(id, NULL, 0);
    printf("shmat after IPC_RMID: %s\n", RP(again));
    if (!FAILED(again)) shmdt(again);

    int sem = semget(IPC_PRIVATE, 1, IPC_CREAT | 0600);
    int *count = (int *)map(NULL, P, RW, MAP_SHARED | MAP_ANONYMOUS);
    struct sembuf down = {0, -1, SEM_UNDO}, up = {0, 1, SEM_UNDO}, two = {0, -2, IPC_NOWAIT}, undo = {0, -1, SEM_UNDO};
    semctl(sem, 0, SETVAL, 1);
    for (int k = 0; k < 4; k++)
        if (xfork() == 0) {
            for (int i = 0; i < 2000; i++) {
                semop(sem, &down, 1);
                int v = *(volatile int *)count;
                *(volatile int *)count = v + 1;
                semop(sem, &up, 1);
            }
            _exit(0);
        }
    for (int k = 0; k < 4; k++) wait(NULL);
    printf("System V semaphore as a lock of 4 processes: %d of 8000; value %d\n", *count, semctl(sem, 0, GETVAL));
    printf("semop that would wait, IPC_NOWAIT: %s\n", R(semop(sem, &two, 1)));
    if ((c = xfork()) == 0) semop(sem, &undo, 1), _exit(0);
    reap(c);
    printf("SEM_UNDO at a child's end gives the value back: %d\n", semctl(sem, 0, GETVAL));
    semctl(sem, 0, IPC_RMID);

    int mq = msgget(IPC_PRIVATE, IPC_CREAT | 0600);
    struct { long type; char text[32]; } q2 = {2, "second"}, q1 = {1, "first"}, r1 = {0}, r2 = {0}, r3;
    msgsnd(mq, &q2, sizeof q2.text, 0), msgsnd(mq, &q1, sizeof q1.text, 0);
    msgrcv(mq, &r1, sizeof r1.text, 1, 0), msgrcv(mq, &r2, sizeof r2.text, 0, 0);
    printf("System V messages by type: %s, then %s; an empty queue IPC_NOWAIT: %s\n", r1.text, r2.text, R(msgrcv(mq, &r3, sizeof r3.text, 0, IPC_NOWAIT)));
    msgctl(mq, IPC_RMID, NULL);

    const char *qname = "/census-mem-probe";
    struct mq_attr attr = {.mq_maxmsg = 8, .mq_msgsize = 64};
    char b1[64] = "", b2[64] = "", b3[64];
    unsigned p1 = 0, p2 = 0;
    mq_unlink(qname);
    mqd_t q = mq_open(qname, O_CREAT | O_EXCL | O_RDWR | O_NONBLOCK, 0600, &attr);
    mq_send(q, "low", 4, 1), mq_send(q, "high", 5, 9);
    mq_receive(q, b1, 64, &p1), mq_receive(q, b2, 64, &p2);
    printf("POSIX mq by priority: %s %u, then %s %u; empty: %s\n", b1, p1, b2, p2, R(mq_receive(q, b3, 64, NULL)));
    mq_close(q), mq_unlink(qname);
}

/* A 6 MiB frame touched from its low end upward: the first touch lands far below the stack pointer. */
static __attribute__((noinline)) int deep_frame(void) {
    volatile char big[6 << 20];
    for (long i = 0; i < (long)sizeof big; i++) big[i] = 5;
    return big[123];
}

static char cbuf[64], cbuf2[64];
static void code_and_more(void) {
    char *c = map(NULL, P, RW, ANON), perm[8] = "";
    put_code((unsigned char *)c, 42);
    const char *w1 = R(mprotect(c, P, PROT_READ | PROT_EXEC));
    int v1 = run_code(c);
    maps_over(c, c + P, perm);
    mprotect(c, P, RW), put_code((unsigned char *)c, 43), mprotect(c, P, PROT_READ | PROT_EXEC);
    printf("W^X: mprotect to read and execute %s, the code returns %d, maps shows %s\nrewritten code returns %d\n", w1, v1, perm, run_code(c));
    char *rwx = map(NULL, P, RW | PROT_EXEC, ANON);
    printf("a mapping written and executed at once: %s", RP(rwx));
    if (!FAILED(rwx)) put_code((unsigned char *)rwx, 44), printf(", returns %d", run_code(rwx));
    int mf = memfd_create("dual", 0);
    (void)!ftruncate(mf, P);
    char *wv = mmap(NULL, P, RW, MAP_SHARED, mf, 0), *xv = mmap(NULL, P, PROT_READ | PROT_EXEC, MAP_SHARED, mf, 0);
    int v4 = -1;
    if (!FAILED(wv) && !FAILED(xv)) put_code((unsigned char *)wv, 45), v4 = run_code(xv);
    printf("\ntwo views of one memfd, one writable, one executable: returns %d\n", v4);

    void *start = sbrk(0), *got = sbrk(64 * MiB);
    printf("sbrk 64 MiB: %s", got == (void *)-1 ? en(errno) : "ok");
    if (got != (void *)-1) {
        for (long i = 0; i < 64 * MiB; i += P) ((char *)got)[i] = 1;
        printf(", back to the start %s", R(brk(start)));
    }
    pid_t k = xfork();
    if (k == 0) _exit(deep_frame());
    int s = reap(k);
    printf("\na 6 MiB stack frame under an 8 MiB limit: %s\n", WIFEXITED(s) && WEXITSTATUS(s) == 5 ? "ran" : "faulted");

    struct rlimit rl = {65536, 65536};
    setrlimit(RLIMIT_MEMLOCK, &rl);
    char *l = map(NULL, MiB, RW, ANON);
    const char *l1 = R(mlock(l, 32768)), *l2 = R(mlock(l, MiB)), *l3 = R(munlock(l, 32768)), *l4 = R(mlockall(MCL_CURRENT | MCL_FUTURE));
    munlockall();
    printf("mlock 32 KiB under 64 KiB: %s; mlock 1 MiB: %s; munlock: %s; mlockall: %s\n", l1, l2, l3, l4);

    /* The child writes its buffer after the fork, so only a read of the child's memory sees it. */
    int ready[2], go[2];
    char ch, got_[16] = "";
    if (pipe(ready) || pipe(go)) exit(2);
    if ((k = xfork()) == 0) {
        close(go[1]);
        strcpy(cbuf, "child-data");
        (void)!write(ready[1], "r", 1);
        (void)!read(go[0], &ch, 1);
        _exit(strcmp(cbuf2, "from-parent") ? 1 : 0);
    }
    (void)!read(ready[0], &ch, 1);
    struct iovec lv = {got_, 10}, rv_ = {cbuf, 10}, wl = {"from-parent", 12}, wr = {cbuf2, 12};
    const char *v1r = R(process_vm_readv(k, &lv, 1, &rv_, 1, 0)), *v2 = R(process_vm_writev(k, &wl, 1, &wr, 1, 0));
    close(go[1]);
    reap(k);
    const char *v3 = R(process_vm_readv(k, &lv, 1, &rv_, 1, 0));
    printf("process_vm_readv of a child: %s, %s\nprocess_vm_writev to a child: %s\nprocess_vm_readv of an ended child: %s\n", v1r, got_, v2, v3);

    char buf[8192] = "";
    int fd = open("/proc/self/smaps_rollup", O_RDONLY);
    ssize_t n = fd >= 0 ? read(fd, buf, sizeof buf - 1) : -1;
    if (n > 0) buf[n] = 0;
    if (fd >= 0) close(fd);
    long sz = 0, res = 0;
    int fields = 0;
    FILE *sm = fopen("/proc/self/statm", "r");
    if (sm) {
        fields = fscanf(sm, "%ld %ld", &sz, &res);
        fclose(sm);
    }
    printf("smaps_rollup has Rss %s and Pss %s; statm %d fields, resident under size %s\n", YN(strstr(buf, "\nRss:")), YN(strstr(buf, "\nPss:")),
           fields, YN(fields == 2 && res <= sz));
}

int main(void) {
    setvbuf(stdout, NULL, _IOLBF, 0);
    P = sysconf(_SC_PAGESIZE);
    if (pipe(pk)) return 2;
    mappings();
    sharing();
    code_and_more();
    fflush(stdout);
    return 0;
}
C
gcc -w -O1 -o "$d/mem" "$d/mem.c"
"$d/mem"
