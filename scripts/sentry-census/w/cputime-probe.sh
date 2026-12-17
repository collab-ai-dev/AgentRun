# census: compare=output
# The CPU time of a process never goes back while its threads come and go. The main thread reads
# the process CPU clock, getrusage, times and /proc/self/stat in a loop for two seconds while a
# starter thread runs groups of two threads that spin for 1 to 5 ms of their own CPU time and
# end; then for two seconds more it reads the process CPU clock alone while groups of four
# threads spin for 50 to 250 us and end. Each of the nine lines names a source and whether one
# read gave less than an earlier read of it. CPUTIME_COUNTS=1 adds counts that move between runs
# (for a developer; the census never sets it).
d=$(mktemp -d /tmp/cputime-probe.XXXXXX) || exit 1
trap 'rm -rf "$d"' EXIT
cat > "$d/p.c" <<'C'
#define _GNU_SOURCE
#include <fcntl.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <sys/times.h>
#include <time.h>
#include <unistd.h>

enum { CPU, RU_U, RU_S, TMS_U, TMS_S, ST_U, ST_S, MONO, ALONE, NSRC };
static const char *names[NSRC] = {
	"CLOCK_PROCESS_CPUTIME_ID", "getrusage ru_utime", "getrusage ru_stime", "times tms_utime",
	"times tms_stime", "/proc/self/stat utime", "/proc/self/stat stime", "CLOCK_MONOTONIC",
	"CLOCK_PROCESS_CPUTIME_ID alone, while threads of 50 to 250 us end",
};

struct source {
	int has;
	long long max, back, worst;
};
static struct source src[NSRC];
static atomic_int phase = 1, stop;

/* One read of a source: it went back where it is less than the largest earlier read. */
static void see(int i, long long v)
{
	struct source *s = &src[i];
	if (s->has && v < s->max) {
		s->back++;
		if (s->max - v > s->worst)
			s->worst = s->max - v;
	}
	if (!s->has || v > s->max) {
		s->max = v;
		s->has = 1;
	}
}

static long long ns(clockid_t c)
{
	struct timespec t;
	clock_gettime(c, &t);
	return t.tv_sec * 1000000000LL + t.tv_nsec;
}

/* Spin until this thread's own CPU time grew by the length, then end. */
static void *spin(void *a)
{
	long long len = (long long)(long)a, start = ns(CLOCK_THREAD_CPUTIME_ID);
	while (ns(CLOCK_THREAD_CPUTIME_ID) - start < len)
		;
	return NULL;
}

static void *starter(void *a)
{
	for (long k = 0; !atomic_load(&stop); k++) {
		int two = atomic_load(&phase) == 2, n = two ? 4 : 2, ok[4];
		pthread_t t[4];
		for (int i = 0; i < n; i++) {
			long us = two ? 50 * (1 + (k + i) % 5) : i == 0 ? 1000 * (1 + k % 3) : 1000 * (1 + (k + 1) % 5);
			ok[i] = pthread_create(&t[i], NULL, spin, (void *)(us * 1000)) == 0;
		}
		for (int i = 0; i < n; i++)
			if (ok[i])
				pthread_join(t[i], NULL);
	}
	return a;
}

/* Fields 14 and 15 of /proc/self/stat, counted after the last ")" of the line. */
static void stat_fields(void)
{
	char b[1024];
	int fd = open("/proc/self/stat", O_RDONLY);
	if (fd < 0)
		return;
	ssize_t n = read(fd, b, sizeof b - 1);
	close(fd);
	if (n <= 0)
		return;
	b[n] = 0;
	char *p = strrchr(b, ')');
	unsigned long long u, s;
	if (p && sscanf(p + 1, " %*c %*d %*d %*d %*d %*d %*u %*u %*u %*u %*u %llu %llu", &u, &s) == 2) {
		see(ST_U, (long long)u);
		see(ST_S, (long long)s);
	}
}

int main(void)
{
	pthread_t st;
	long long passes = 0, reads2 = 0, end;
	if (pthread_create(&st, NULL, starter, NULL)) {
		printf("pthread_create failed\n");
		return 1;
	}
	end = ns(CLOCK_MONOTONIC) + 2000000000LL;
	for (;;) {
		struct rusage ru;
		struct tms tm;
		see(CPU, ns(CLOCK_PROCESS_CPUTIME_ID));
		if (getrusage(RUSAGE_SELF, &ru) == 0) {
			see(RU_U, ru.ru_utime.tv_sec * 1000000LL + ru.ru_utime.tv_usec);
			see(RU_S, ru.ru_stime.tv_sec * 1000000LL + ru.ru_stime.tv_usec);
		}
		if (times(&tm) != (clock_t)-1) {
			see(TMS_U, tm.tms_utime);
			see(TMS_S, tm.tms_stime);
		}
		if (passes % 8 == 0)
			stat_fields();
		long long m = ns(CLOCK_MONOTONIC);
		see(MONO, m);
		passes++;
		if (m >= end)
			break;
	}
	atomic_store(&phase, 2);
	see(ALONE, ns(CLOCK_PROCESS_CPUTIME_ID));
	end = ns(CLOCK_MONOTONIC) + 2000000000LL;
	while (ns(CLOCK_MONOTONIC) < end) {
		for (int i = 0; i < 64; i++)
			see(ALONE, ns(CLOCK_PROCESS_CPUTIME_ID));
		reads2 += 64;
	}
	atomic_store(&stop, 1);
	pthread_join(st, NULL);
	const char *c = getenv("CPUTIME_COUNTS");
	int counts = c && !strcmp(c, "1");
	for (int i = 0; i < NSRC; i++) {
		printf("%s: %s", names[i], src[i].back ? "went back" : "never went back");
		if (counts)
			printf(" (%lld of %lld reads, at most %lld)", src[i].back, i == ALONE ? reads2 : passes, src[i].worst);
		printf("\n");
	}
	return 0;
}
C
if ! gcc -w -O1 -pthread -o "$d/p" "$d/p.c" 2>"$d/gcc.txt"; then
	printf 'gcc: %s\n' "$(head -c 300 "$d/gcc.txt")"
	exit 1
fi
"$d/p"
