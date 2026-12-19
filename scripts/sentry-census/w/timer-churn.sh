# census: user=root compare=output
# Timers made and deleted while the timer of the process's CPU time ticks, in eight processes of five
# threads at once: what a profiler does when it starts. Each process ignores SIGPROF and SIGUSR1,
# arms ITIMER_PROF at 1 ms and keeps one thread busy, so the CPU-time tick runs all along, while four
# threads each make 20,000 timers on the realtime and the monotonic clock in turn, arm each at 1 ms
# and delete it at once. A kernel whose tick and whose timer_create take two locks in opposite orders
# stops here, and every later timer call with it; the run then ends at its time limit. Each process
# prints the count of timers it made: "timers 80000".
set -e
d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT
cat > "$d/c.c" <<'C'
#define _GNU_SOURCE
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/time.h>
#include <time.h>

enum { MAKERS = 4, ROUNDS = 20000 };
static volatile int done;
static long made[MAKERS];

static void *spinner(void *arg) {
  (void)arg;
  while (!done) {
  }
  return NULL;
}

static void *maker(void *arg) {
  long k = (long)arg, n = 0;
  for (int i = 0; i < ROUNDS; i++) {
    timer_t t;
    struct sigevent ev;
    memset(&ev, 0, sizeof ev);
    ev.sigev_notify = SIGEV_SIGNAL;
    ev.sigev_signo = SIGUSR1;
    if (timer_create(i % 2 ? CLOCK_MONOTONIC : CLOCK_REALTIME, &ev, &t) != 0) continue;
    n++;
    struct itimerspec its = {{0, 1000000}, {0, 1000000}};
    timer_settime(t, 0, &its, NULL);
    timer_delete(t);
  }
  made[k] = n;
  return NULL;
}

int main(void) {
  signal(SIGPROF, SIG_IGN);
  signal(SIGUSR1, SIG_IGN);
  struct itimerval iv = {{0, 1000}, {0, 1000}};
  setitimer(ITIMER_PROF, &iv, NULL);
  pthread_t spin, th[MAKERS];
  if (pthread_create(&spin, NULL, spinner, NULL) != 0) return 1;
  for (long k = 0; k < MAKERS; k++)
    if (pthread_create(&th[k], NULL, maker, (void *)k) != 0) return 1;
  long total = 0;
  for (int k = 0; k < MAKERS; k++) {
    pthread_join(th[k], NULL);
    total += made[k];
  }
  done = 1;
  pthread_join(spin, NULL);
  printf("timers %ld\n", total);
  return total == (long)MAKERS * ROUNDS ? 0 : 1;
}
C
gcc -O1 -pthread -o "$d/c" "$d/c.c"
for _ in 1 2 3 4 5 6 7 8; do "$d/c" & done
wait
echo "timer-churn done"
