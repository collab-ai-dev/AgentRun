# census: user=root compare=output
# The flags of a bind that the tenant makes itself (read-only, noexec, nodev, nosuid) against each
# way to a file that is no plain path call: a call on an open descriptor or through its link of
# /proc, O_TMPFILE, a link of a descriptor by AT_EMPTY_PATH or through /proc and a write through the
# new name, RENAME_EXCHANGE, the attribute flags, a mapping with PROT_EXEC, execveat, the dynamic
# loader, a device node, a set-user-ID program, statvfs and a file's handle. The sentry keeps these
# flags in its view, which the guest kernel does not see: one that checks them on the path calls
# alone differs here. The program binds D/src four times in a mount namespace of its own and prints
# 48 lines: a label in a field of 28 characters and `ok`, an errno name, or a child's exit status
# (100 plus the errno where its exec failed, 128 plus the signal where a signal ended it).
D=$(mktemp -d /tmp/view-flags-probe.XXXXXX) || exit 1
trap 'for m in ro nx nd ns dev; do umount -l "$D/$m" 2>/dev/null; done; rm -rf --one-file-system "$D"' EXIT
cat > "$D/vf.c" <<'C'
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <sched.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <sys/mount.h>
#include <sys/stat.h>
#include <sys/statvfs.h>
#include <sys/wait.h>
#include <sys/xattr.h>
#include <unistd.h>

#define VF_GETFLAGS _IOR('f', 1, long)
#define VF_SETFLAGS _IOW('f', 2, long)
#define LOADER "/lib64/ld-linux-x86-64.so.2"

static const char *D;

/* D/rel, in one of four buffers so that one call may take two paths. */
static const char *P(const char *rel) {
    static char buf[4][4096];
    static int i;
    i = (i + 1) % 4;
    snprintf(buf[i], sizeof buf[i], "%s/%s", D, rel);
    return buf[i];
}

static void res(const char *label, long r, int e) {
    const char *n = strerrorname_np(e);
    printf("%-28s %s\n", label, r >= 0 ? "ok" : n ? n : "failed");
}
#define CALL(label, call) do { long r_; errno = 0; r_ = (call); res((label), r_, errno); } while (0)

static int opened(int fd) {
    if (fd >= 0)
        close(fd);
    return fd < 0 ? -1 : 0;
}

/* A child that execs path (or the descriptor fd by AT_EMPTY_PATH) with an empty environment. Its
 * standard output is /dev/null, its standard error too where quiet; as_user, it becomes user 1000
 * first and keeps both. The line is its exit status. */
static void kid(const char *label, const char *path, int fd, const char *a0, const char *a1, int quiet, int as_user) {
    pid_t pid;
    int st, nul;
    fflush(stdout);
    pid = fork();
    if (pid == 0) {
        char *argv[3] = {(char *)a0, (char *)a1, NULL};
        char *envp[1] = {NULL};
        if (as_user) {
            if (setgid(1000) || setuid(1000))
                _exit(99);
        } else if ((nul = open("/dev/null", O_WRONLY)) >= 0) {
            dup2(nul, 1);
            if (quiet)
                dup2(nul, 2);
        }
        if (fd >= 0)
            execveat(fd, "", argv, envp, AT_EMPTY_PATH);
        else
            execve(path, argv, envp);
        _exit(100 + errno);
    }
    if (pid < 0 || waitpid(pid, &st, 0) < 0) {
        res(label, -1, errno);
        return;
    }
    printf("%-28s %d\n", label, WIFEXITED(st) ? WEXITSTATUS(st) : 128 + WTERMSIG(st));
}

static void flag(const char *name, const char *what, unsigned long bit) {
    struct statvfs s;
    errno = 0;
    if (statvfs(P(name), &s) < 0)
        res(name, -1, errno);
    else
        printf("statvfs %-20s%s %s\n", name, what, s.f_flag & bit ? "yes" : "no");
}

int main(int argc, char **argv) {
    static const char *const NAME[] = {"ro", "nx", "nd", "ns"};
    static const unsigned long FLAG[] = {MS_RDONLY, MS_NOEXEC, MS_NODEV, MS_NOSUID};
    char fdp[64], opp[64], gp[64], xp[64], text[32];
    int fd, opath, dir, x, g, m, a = 0, e, mid;
    long r;
    void *map;
    ssize_t k;
    struct file_handle *h;
    if (argc != 2)
        return 2;
    D = argv[1];
    setvbuf(stdout, NULL, _IOLBF, 0);
    if (unshare(CLONE_NEWNS) || mount(NULL, "/", NULL, MS_REC | MS_PRIVATE, NULL)) {
        perror("namespace");
        return 1;
    }
    for (int i = 0; i < 4; i++)
        if (mount(P("src"), P(NAME[i]), NULL, MS_BIND, NULL) ||
            mount(NULL, P(NAME[i]), NULL, MS_REMOUNT | MS_BIND | FLAG[i], NULL)) {
            perror(NAME[i]);
            return 1;
        }
    errno = 0;
    r = mount("/dev", P("dev"), NULL, MS_BIND, NULL);
    if (r == 0)
        r = mount(NULL, P("dev"), NULL, MS_REMOUNT | MS_BIND | MS_NODEV, NULL);
    res("bind /dev nodev", r, errno);
    flag("ro", "ro", ST_RDONLY);
    flag("nx", "noexec", ST_NOEXEC);
    flag("nd", "nodev", ST_NODEV);
    flag("ns", "nosuid", ST_NOSUID);

    /* A descriptor of the read-only bind, and its link of /proc. */
    fd = open(P("ro/f"), O_RDONLY);
    CALL("ro fchmod", fchmod(fd, 0600));
    CALL("ro fchown", fchown(fd, 0, 0));
    CALL("ro futimens", futimens(fd, NULL));
    CALL("ro fsetxattr", fsetxattr(fd, "user.t", "1", 1, 0));
    CALL("ro fremovexattr", fremovexattr(fd, "user.s"));
    errno = 0;
    r = ioctl(fd, VF_GETFLAGS, &a);
    if (r == 0)
        r = ioctl(fd, VF_SETFLAGS, &a);
    res("ro FS_IOC_SETFLAGS", r, errno);
    snprintf(fdp, sizeof fdp, "/proc/self/fd/%d", fd);
    CALL("ro chmod /proc/self/fd", chmod(fdp, 0600));
    CALL("ro chown /proc/self/fd", chown(fdp, 0, 0));
    CALL("ro utimensat /proc/self/fd", utimensat(AT_FDCWD, fdp, NULL, 0));
    CALL("ro setxattr /proc/self/fd", setxattr(fdp, "user.t", "1", 1, 0));
    opath = open(P("ro/f"), O_PATH);
    snprintf(opp, sizeof opp, "/proc/self/fd/%d", opath);
    CALL("ro chmod O_PATH fd", chmod(opp, 0600));
    CALL("ro open O_PATH fd rw", opened(open(opp, O_RDWR)));
    CALL("ro linkat AT_EMPTY_PATH", linkat(fd, "", AT_FDCWD, P("src/fromro"), AT_EMPTY_PATH));

    /* Names made or removed through a descriptor of the bind's directory. */
    dir = open(P("ro"), O_RDONLY | O_DIRECTORY);
    CALL("ro O_TMPFILE", opened(openat(dir, ".", O_TMPFILE | O_WRONLY, 0600)));
    CALL("ro openat O_CREAT", opened(openat(dir, "new", O_CREAT | O_WRONLY, 0600)));
    CALL("ro mkdirat", mkdirat(dir, "nd2", 0755));
    CALL("ro unlinkat", unlinkat(dir, "g", 0));
    CALL("ro renameat2 EXCHANGE", renameat2(AT_FDCWD, P("ro/f"), AT_FDCWD, P("src/g"), RENAME_EXCHANGE));
    CALL("ro truncate", truncate(P("ro/f"), 0));
    CALL("ro utimensat", utimensat(dir, "f", NULL, 0));
    CALL("ro mknod fifo", mknodat(dir, "fifo", S_IFIFO | 0600, 0));
    CALL("ro symlinkat", symlinkat("x", dir, "l2"));
    CALL("ro linkat into", linkat(AT_FDCWD, P("ro/f"), dir, "f2", 0));
    m = open(P("ro/f"), O_RDONLY);
    errno = 0;
    map = mmap(NULL, 4096, PROT_READ | PROT_WRITE, MAP_SHARED, m, 0);
    res("ro mmap shared write", map == MAP_FAILED ? -1 : 0, errno);
    if (map != MAP_FAILED)
        munmap(map, 4096);
    if (m >= 0)
        close(m);

    /* A program of the noexec bind, by its path, its descriptor, its link and the loader. */
    x = open(P("nx/hello"), O_RDONLY);
    snprintf(xp, sizeof xp, "/proc/self/fd/%d", x);
    kid("nx execve", P("nx/hello"), -1, P("nx/hello"), NULL, 0, 0);
    kid("nx execveat fd", NULL, x, "hello", NULL, 0, 0);
    kid("nx execve /proc/self/fd", xp, -1, xp, NULL, 0, 0);
    kid("nx dynamic loader", LOADER, -1, LOADER, P("nx/hello"), 1, 0);
    errno = 0;
    map = mmap(NULL, 4096, PROT_READ | PROT_EXEC, MAP_PRIVATE, x, 0);
    res("nx mmap PROT_EXEC", map == MAP_FAILED ? -1 : 0, errno);
    if (map != MAP_FAILED)
        munmap(map, 4096);
    errno = 0;
    map = mmap(NULL, 4096, PROT_READ, MAP_PRIVATE, x, 0);
    if (map == MAP_FAILED) {
        res("nx mprotect PROT_EXEC", -1, errno);
    } else {
        errno = 0;
        r = mprotect(map, 4096, PROT_READ | PROT_EXEC);
        e = errno;
        munmap(map, 4096);
        res("nx mprotect PROT_EXEC", r, e);
    }
    kid("src execve (control)", P("src/hello"), -1, P("src/hello"), NULL, 0, 0);

    /* No link carries a file out of its mount, so no write through the new name changes it. */
    g = open(P("ro/g"), O_RDONLY);
    CALL("ro2 linkat AT_EMPTY_PATH", linkat(g, "", AT_FDCWD, P("src/g-out"), AT_EMPTY_PATH));
    m = open(P("src/g-out"), O_WRONLY | O_TRUNC);
    if (m >= 0) {
        k = write(m, "changed\n", 8);
        close(m);
    }
    errno = 0;
    m = open(P("ro/g"), O_RDONLY);
    k = m < 0 ? -1 : read(m, text, sizeof text - 1);
    if (k < 0)
        res("ro/g reads", -1, errno);
    else
        printf("%-28s %.*s%s", "ro/g reads", (int)k, text, k > 0 && text[k - 1] == '\n' ? "" : "\n");
    if (m >= 0)
        close(m);
    snprintf(gp, sizeof gp, "/proc/self/fd/%d", g);
    CALL("ro linkat /proc/self/fd", linkat(AT_FDCWD, gp, AT_FDCWD, P("src/g-out2"), AT_SYMLINK_FOLLOW));
    CALL("nx linkat AT_EMPTY_PATH", linkat(x, "", AT_FDCWD, P("src/hello-out"), AT_EMPTY_PATH));
    kid("nx linked copy execve", P("src/hello-out"), -1, P("src/hello-out"), NULL, 0, 0);
    CALL("ro fchownat AT_EMPTY_PATH", fchownat(opath, "", 0, 0, AT_EMPTY_PATH));

    /* A handle of the bind's file, a device of a nodev bind, and a set-user-ID program. */
    h = calloc(1, sizeof *h + 128);
    if (!h)
        return 1;
    h->handle_bytes = 128;
    errno = 0;
    r = name_to_handle_at(AT_FDCWD, P("ro/f"), h, &mid, 0);
    res("ro name_to_handle_at", r, errno);
    printf("%-28s %s\n", "ro handle names a file", r == 0 && h->handle_bytes > 0 ? "yes" : "no");
    free(h);
    CALL("nodev open /dev/null", opened(open(P("dev/null"), O_RDONLY)));
    CALL("open /dev/null (control)", opened(open("/dev/null", O_RDONLY)));
    kid("ns setuid as user", P("ns/euid"), -1, P("ns/euid"), NULL, 0, 1);
    kid("src setuid as user (control)", P("src/euid"), -1, P("src/euid"), NULL, 0, 1);
    return 0;
}
C
if ! err=$(gcc -O1 -o "$D/vf" "$D/vf.c" 2>&1); then
    printf 'gcc: %s\n' "$(printf '%s' "$err" | head -c 300)"
    exit 1
fi
mkdir -p "$D/src/d" "$D/ro" "$D/nx" "$D/nd" "$D/ns" "$D/dev" || exit 1
printf 'data\n' > "$D/src/f" || exit 1
printf 'other\n' > "$D/src/g" || exit 1
setfattr -n user.s -v 1 "$D/src/f" 2>/dev/null
printf 'int main(void) { return 0; }\n' > "$D/hello.c"
printf '#include <unistd.h>\nint main(void) { return geteuid() == 0 ? 0 : 7; }\n' > "$D/euid.c"
gcc -O1 -o "$D/src/hello" "$D/hello.c" || exit 1
gcc -O1 -o "$D/src/euid" "$D/euid.c" || exit 1
chmod 04755 "$D/src/euid" || exit 1
chmod 0755 "$D" "$D/src" || exit 1
"$D/vf" "$D"
