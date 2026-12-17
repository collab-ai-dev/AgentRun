# census: user=root compare=output
# Timers made and deleted while the timer of the process's CPU time ticks, in eight processes of five
# threads at once: what a profiler does when it starts. Each process arms ITIMER_PROF and a POSIX
# timer on its own CPU clock at 1 ms, so every millisecond of CPU fires SIGPROF; meanwhile each of
# its threads, again and again, makes a timer on its own thread CPU clock (signalling itself, as Go's
# profiler does) and one on the monotonic clock, arms, reads and deletes them, and burns a little CPU.
# A kernel whose tick and whose timer_create take two locks in opposite orders stops here, and every
# later timer call with it; the run then ends at its time limit. Each line is a count the program
# fixes; a last timer call after the churn shows the timers still answer.
d=$(mktemp -d); trap 'rm -rf "$d"' EXIT
cat > "$d/c.c" <<'C'
#define _GNU_SOURCE
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/time.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>
enum { PROCS = 8, THREADS = 5, ROUNDS = 2000 };
static volatile sig_atomic_t ticks;
static void onprof(int s) { ticks++; }
static void *worker(void *arg) {
  long bad = 0; pid_t tid = gettid();
  for (int i = 0; i < ROUNDS; i++) {
    timer_t t, m; struct sigevent ev; memset(&ev, 0, sizeof ev);
    ev.sigev_notify = SIGEV_THREAD_ID; ev._sigev_un._tid = tid; ev.sigev_signo = SIGPROF;
    if (timer_create(i % 2 ? CLOCK_THREAD_CPUTIME_ID : CLOCK_PROCESS_CPUTIME_ID, &ev, &t)) { bad++; continue; }
    ev.sigev_notify = SIGEV_NONE;
    if (timer_create(CLOCK_MONOTONIC, &ev, &m)) { bad++; timer_delete(t); continue; }
    struct itimerspec its = {{0, 1000000}, {0, 1000000}}, cur;
    if (timer_settime(t, 0, &its, 0) || timer_settime(m, 0, &its, 0)) bad++;
    for (volatile int k = 0; k < 50000; k++) ;
    if (timer_gettime(t, &cur) || timer_getoverrun(t) < 0 || timer_gettime(m, &cur)) bad++;
    if (timer_delete(t) || timer_delete(m)) bad++;
  }
  return (void *)bad;
}
static int one(void) {
  struct sigaction sa; memset(&sa, 0, sizeof sa); sa.sa_handler = onprof; sa.sa_flags = SA_RESTART; sigaction(SIGPROF, &sa, 0);
  struct itimerval iv = {{0, 1000}, {0, 1000}}; if (setitimer(ITIMER_PROF, &iv, 0)) return 1;
  timer_t pt; struct sigevent ev; memset(&ev, 0, sizeof ev); ev.sigev_notify = SIGEV_SIGNAL; ev.sigev_signo = SIGPROF;
  struct itimerspec its = {{0, 1000000}, {0, 1000000}};
  if (timer_create(CLOCK_PROCESS_CPUTIME_ID, &ev, &pt) || timer_settime(pt, 0, &its, 0)) return 1;
  pthread_t th[THREADS]; long bad = 0;
  for (int i = 0; i < THREADS; i++) if (pthread_create(&th[i], 0, worker, 0)) return 1;
  for (int i = 0; i < THREADS; i++) { void *v; pthread_join(th[i], &v); bad += (long)v; }
  struct itimerval off = {{0, 0}, {0, 0}}; setitimer(ITIMER_PROF, &off, 0); timer_delete(pt);
  return bad ? 2 : ticks ? 0 : 3;
}
int main(void) {
  sigset_t none; sigemptyset(&none); sigprocmask(SIG_SETMASK, &none, 0);
  pid_t k[PROCS]; int good = 0, failed = 0, quiet = 0, other = 0;
  for (int i = 0; i < PROCS; i++) if ((k[i] = fork()) == 0) _exit(one());
  for (int i = 0; i < PROCS; i++) {
    int st; if (k[i] < 0 || waitpid(k[i], &st, 0) < 0 || !WIFEXITED(st)) { other++; continue; }
    int c = WEXITSTATUS(st); good += c == 0; failed += c == 2; quiet += c == 3; other += c == 1 || c > 3;
  }
  printf("%d processes of %d threads, %d rounds of two timers made, armed, read and deleted in each thread\n", PROCS, THREADS, ROUNDS);
  printf("processes that ended with every call answered and SIGPROF heard: %d\n", good);
  printf("processes with a failed timer call: %d; that heard no SIGPROF: %d; that could not start or ended otherwise: %d\n", failed, quiet, other);
  timer_t t; struct sigevent ev; memset(&ev, 0, sizeof ev); ev.sigev_notify = SIGEV_NONE; struct itimerspec its = {{0, 0}, {1, 0}}, cur;
  int ok = !timer_create(CLOCK_PROCESS_CPUTIME_ID, &ev, &t) && !timer_settime(t, 0, &its, 0) && !timer_gettime(t, &cur) && !timer_delete(t);
  printf("a timer call after the churn: %s\n", ok ? "ok" : "failed");
  return 0;
}
C
gcc -w -O1 -pthread -o "$d/c" "$d/c.c" -lrt || exit 1
for round in 1 2 3; do echo "== churn $round"; "$d/c"; echo "rc=$?"; done
