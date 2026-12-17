# census: compare=output
# A guard page that comes and goes at 40,000 places of one mapping: each mprotect of a page and its
# change back leaves one mapping in the kernel, which joins the parts that agree again, so no call
# answers ENOMEM at vm.max_map_count, and an mmap and one more split after it work. The lines of
# /proc/self/maps are not read: a sentry may show each part that a change made.
d=$(mktemp -d) || exit 1
trap 'rm -rf "$d"' EXIT
cat > "$d/split.c" <<'C'
#define _GNU_SOURCE
#include <errno.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <unistd.h>

static const char *ename(int e) {
    const char *n = strerrorname_np(e);
    return n ? n : "EUNKNOWN";
}

int main(void) {
    long pg = sysconf(_SC_PAGESIZE);
    char *a = mmap(NULL, 80000 * pg, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE, -1, 0);
    if (a == MAP_FAILED) {
        printf("mmap: %s\n", ename(errno));
        return 1;
    }
    int failed = 0, first = 0;
    for (long i = 0; i < 40000; i++) {
        char *page = a + (2 * i + 1) * pg;
        if (mprotect(page, pg, PROT_READ) != 0 || mprotect(page, pg, PROT_READ | PROT_WRITE) != 0) {
            if (failed++ == 0) first = errno;
        }
    }
    printf("a guard page at 40000 places, each set and cleared: %d calls failed", failed);
    if (failed) printf(", the first with %s", ename(first));
    printf("\n");
    void *b = mmap(NULL, pg, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    printf("an mmap after it: %s\n", b == MAP_FAILED ? ename(errno) : "ok");
    int r = mprotect(a + 4 * pg, pg, PROT_READ);
    printf("a page of the mapping that may only be read after it: %s\n", r == 0 ? "ok" : ename(errno));
    return 0;
}
C
if ! gcc -w -O1 -o "$d/split" "$d/split.c" 2>"$d/gcc.txt"; then
    printf 'gcc: %s\n' "$(head -c 300 "$d/gcc.txt")"
    exit 1
fi
"$d/split"
