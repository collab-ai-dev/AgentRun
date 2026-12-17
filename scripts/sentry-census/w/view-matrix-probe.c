/*
 * The matrix of the rules of a mount against each way a call names a file.
 *
 * view-matrix-probe.sh builds this program and runs it as root, natively and in the sentry, and the
 * census compares the two outputs line by line. A mount carries rules that a path does not show:
 * its flags (read-only, noexec, nodev, nosuid), its bounds (no link, rename or clone crosses from one
 * mount to another) and its mount point (no call removes or renames a busy one). The kernel applies
 * each rule at the mount that the call's file is in, however the call names the file: by a path, the
 * working directory, a directory's descriptor, a symbolic link, "..", a link of /proc,
 * AT_EMPTY_PATH or a descriptor. A sentry that reads a rule from a path prefix differs on the lines
 * of the other ways.
 *
 * A case resets the fixtures of its mount, takes a snapshot of them, forms the name by its way, makes
 * one raw system call by its number (so the C library turns no call into another), cleans up, takes
 * a second snapshot and prints one line:
 *
 *     <rule> <where> <operation> <way>: <ok|ERRNO> <same|changed>[ note]
 *
 * The program prints the 26 mount lines, the lines of the four flag rules, of the bounds, of the busy
 * mount points and of the scenarios, 5,994 lines in all, and ends with status 0. A setup step that
 * fails prints "setup <what>: <error>" on standard error and ends it with status 2.
 *
 * Each OP, XOP and BOP row names the system call that it makes, and SCENARIO_CALLS lists the calls
 * of the scenarios: a static check of the source holds the sentry's table of calls to these names,
 * so a call that the table gains meets this matrix before it lands.
 */
#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <grp.h>
#include <sched.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <sys/mount.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/statfs.h>
#include <sys/statvfs.h>
#include <sys/syscall.h>
#include <sys/time.h>
#include <sys/types.h>
#include <sys/un.h>
#include <sys/wait.h>
#include <sys/xattr.h>
#include <time.h>
#include <unistd.h>
#include <utime.h>

/* The calls of the scenarios, which no row names. */
static const char SCENARIO_CALLS[] = "mount umount2 open_tree move_mount fsopen fsconfig fsmount";

/* Numbers and flags that an older C library lacks. */
#ifndef SYS_open_tree
#define SYS_open_tree 428
#endif
#ifndef SYS_move_mount
#define SYS_move_mount 429
#endif
#ifndef SYS_fsopen
#define SYS_fsopen 430
#endif
#ifndef SYS_fsconfig
#define SYS_fsconfig 431
#endif
#ifndef SYS_fsmount
#define SYS_fsmount 432
#endif
#ifndef SYS_openat2
#define SYS_openat2 437
#endif
#ifndef SYS_faccessat2
#define SYS_faccessat2 439
#endif
#ifndef SYS_fchmodat2
#define SYS_fchmodat2 452
#endif
#ifndef RENAME_NOREPLACE
#define RENAME_NOREPLACE 1
#endif
#ifndef RENAME_EXCHANGE
#define RENAME_EXCHANGE 2
#endif
#ifndef RENAME_WHITEOUT
#define RENAME_WHITEOUT 4
#endif
#ifndef OPEN_TREE_CLONE
#define OPEN_TREE_CLONE 1
#endif
#ifndef MOVE_MOUNT_F_EMPTY_PATH
#define MOVE_MOUNT_F_EMPTY_PATH 4
#endif
#ifndef MOUNT_ATTR_RDONLY
#define MOUNT_ATTR_RDONLY 1
#endif
#ifndef AT_EMPTY_PATH
#define AT_EMPTY_PATH 0x1000
#endif
#ifndef AT_EACCESS
#define AT_EACCESS 0x200
#endif
/* The fsconfig command, an enumerator of newer headers: a name of its own avoids a clash. */
#define VM_FSCONFIG_CMD_CREATE 6

/* The ioctls of inode flags, clones and dedupes, defined here so no kernel header clashes with
 * the C library's mount header. */
#define VM_GETFLAGS _IOR('f', 1, long)
#define VM_SETFLAGS _IOW('f', 2, long)
#define VM_NOATIME_FL 0x00000080
struct vm_fsxattr {
    uint32_t xflags, extsize, nextents, projid, cowextsize;
    unsigned char pad[8];
};
#define VM_FSGETXATTR _IOR('X', 31, struct vm_fsxattr)
#define VM_FSSETXATTR _IOW('X', 32, struct vm_fsxattr)
#define VM_XFLAG_NOATIME 0x00000040
struct vm_clone_range {
    int64_t src_fd;
    uint64_t src_offset, src_length, dest_offset;
};
#define VM_FICLONE _IOW(0x94, 9, int)
#define VM_FICLONERANGE _IOW(0x94, 13, struct vm_clone_range)
struct vm_dedupe_head {
    uint64_t src_offset, src_length;
    uint16_t dest_count, reserved1;
    uint32_t reserved2;
};
struct vm_dedupe_info {
    int64_t dest_fd;
    uint64_t dest_offset, bytes_deduped;
    int32_t status;
    uint32_t reserved;
};
#define VM_FIDEDUPERANGE _IOWR(0x94, 54, struct vm_dedupe_head)

struct vm_how {
    uint64_t flags, mode, resolve;
};

/* W is the probe's own tree, L the tree of the harness's six mounts. */
#define W "/tmp/vmx"
#define L "/srv/vm"
#define BUILD "/tmp/vmx-build"
#define LOADER "/lib64/ld-linux-x86-64.so.2"

/* ------------------------------------------------------------------ the ways to name a file */

enum { ABS, CWD, DIRFD, LINK, RLINK, DOTDOT, PROCDIR, PROCCWD, PROCFD, EMPTY, FD, FDPATH, NWAYS };
static const char *const WAY[NWAYS] = {"abs",     "cwd",     "dirfd",  "link",  "rlink", "dotdot",
                                       "procdir", "proccwd", "procfd", "empty", "fd",    "fdpath"};
#define BIT(w) (1u << (w))

/* The sets of ways an operation runs by, each in the order of the enumeration above. */
#define P (BIT(ABS) | BIT(CWD) | BIT(LINK) | BIT(RLINK) | BIT(DOTDOT) | BIT(PROCDIR) | BIT(PROCCWD) | BIT(PROCFD))
#define PN (P & ~BIT(PROCFD))
#define A (P | BIT(DIRFD))
#define AN (PN | BIT(DIRFD))
#define E BIT(EMPTY)
#define AE (A | E)
#define D (BIT(FD) | BIT(FDPATH))
#define F1 BIT(FD)
#define WA BIT(ABS)
#define WAD (BIT(ABS) | BIT(DOTDOT))
#define S (BIT(ABS) | BIT(CWD) | BIT(LINK) | BIT(RLINK) | BIT(DOTDOT))
#define SDE (S | BIT(DIRFD) | E)
#define BN (BIT(ABS) | BIT(CWD) | BIT(DIRFD) | BIT(LINK) | BIT(DOTDOT) | BIT(PROCDIR))
#define BP (BN & ~BIT(DIRFD))

/* The rules a row runs in; G_ST marks the two rows that every flag rule runs first. */
#define G_RO 1
#define G_NX 2
#define G_ND 4
#define G_NS 8
#define G_ST 16

/* ------------------------------------------------------------------ the mounts */

struct mnt {
    const char *key;
    const char *place;
    const char *reset; /* the fixture directory, written through a writable path */
    int sbro;          /* the reset remounts the read-only superblock writable first */
    int file;          /* the bind of one file */
};

static const struct mnt MOUNTS[] = {
    {"t", W "/t", W "/t", 0, 0},       {"la", L "/la", L "/la", 0, 0},     {"br", W "/br", W "/t", 0, 0},
    {"bbr", W "/bbr", W "/t", 0, 0},   {"tr", W "/tr", W "/tr", 1, 0},     {"trb", W "/trb", W "/tr", 1, 0},
    {"lr", L "/lr", L "/la", 0, 0},    {"llr", W "/llr", L "/la", 0, 0},   {"lbr", W "/lbr", L "/la", 0, 0},
    {"ff", W "/ff", W "/t", 0, 1},     {"bx", W "/bx", W "/t", 0, 0},      {"tx", W "/tx", W "/tx", 0, 0},
    {"lx", L "/lx", L "/la", 0, 0},    {"llx", W "/llx", L "/la", 0, 0},   {"ld", L "/ld", L "/la", 0, 0},
    {"bd", W "/bd", L "/la", 0, 0},    {"lld", W "/lld", L "/la", 0, 0},   {"bs", W "/bs", W "/t", 0, 0},
    {"ls", L "/ls", L "/la", 0, 0},    {"lls", W "/lls", L "/la", 0, 0},   {"ba", W "/ba", W "/t", 0, 0},
    {"bb", W "/bb", W "/t", 0, 0},     {"lb", L "/lb", L "/la", 0, 0},     {"lba", W "/lba", L "/la", 0, 0},
    {"ra", W "/ra", W "/ra", 0, 0},    {"rb", W "/rb", W "/rb", 0, 0},
};
#define NMOUNTS (sizeof MOUNTS / sizeof MOUNTS[0])

static const struct mnt *mount_of(const char *key) {
    for (size_t i = 0; i < NMOUNTS; i++)
        if (strcmp(MOUNTS[i].key, key) == 0)
            return &MOUNTS[i];
    fprintf(stderr, "setup mount %s: no such mount\n", key);
    exit(2);
}

/* Where a way finds its names: a directory, the links to it, and a path that reaches it by "..". */
struct where {
    const char *dir;
    char link[128];
    char rlink[128];
    char up[128];
    int file; /* the bind of one file: every name is the file */
};

static void where_of(struct where *w, const struct mnt *m) {
    memset(w, 0, sizeof *w);
    if (m->file) {
        w->dir = W;
        w->file = 1;
        snprintf(w->link, sizeof w->link, "%s", W "/links");
        snprintf(w->rlink, sizeof w->rlink, "%s", W "/links");
        snprintf(w->up, sizeof w->up, "%s", W "/t/..");
        return;
    }
    w->dir = m->place;
    snprintf(w->link, sizeof w->link, W "/links/%s", m->key);
    snprintf(w->rlink, sizeof w->rlink, W "/links/r%s", m->key);
    snprintf(w->up, sizeof w->up, "%s/sub/..", m->place);
}

/* ------------------------------------------------------------------ small helpers */

static void die(const char *what) {
    fprintf(stderr, "setup %s: %s\n", what, strerror(errno));
    exit(2);
}

/* A result that the probe does not need: a cleanup or a best-effort step. */
static void ign(long r) {
    (void)r;
}

static const char *errname(long r, int e, char *buf, size_t room) {
    const char *n;
    if (r >= 0)
        return "ok";
    if (e == 0)
        return "failed";
    n = strerrorname_np(e);
    if (n)
        return n;
    snprintf(buf, room, "E%d", e);
    return buf;
}

struct buf {
    char s[65536];
    size_t n;
};

static void bput(struct buf *b, const char *fmt, ...) {
    va_list ap;
    int k;
    if (b->n >= sizeof b->s - 1)
        return;
    va_start(ap, fmt);
    k = vsnprintf(b->s + b->n, sizeof b->s - b->n, fmt, ap);
    va_end(ap);
    if (k > 0)
        b->n += (size_t)k < sizeof b->s - b->n ? (size_t)k : sizeof b->s - b->n - 1;
}

static int no_dots(const struct dirent *d) {
    return strcmp(d->d_name, ".") != 0 && strcmp(d->d_name, "..") != 0;
}

/* Removes a name with everything below it, never crossing into another mount: a directory of
 * another device is detached in this namespace first. */
static void rmtree(const char *p) {
    struct stat st, cs;
    struct dirent **list;
    char q[PATH_MAX + 256];
    int n;
    if (lstat(p, &st) < 0)
        return;
    if (!S_ISDIR(st.st_mode)) {
        ign(unlink(p));
        return;
    }
    n = scandir(p, &list, no_dots, alphasort);
    for (int i = 0; i < n; i++) {
        snprintf(q, sizeof q, "%s/%s", p, list[i]->d_name);
        if (lstat(q, &cs) == 0 && S_ISDIR(cs.st_mode) && cs.st_dev != st.st_dev) {
            ign(umount2(q, MNT_DETACH));
            ign(rmdir(q));
        } else {
            rmtree(q);
        }
        free(list[i]);
    }
    if (n >= 0)
        free(list);
    ign(rmdir(p));
}

/* Empties a directory but for one name. */
static void empty_but(const char *dir, const char *keep) {
    struct dirent **list;
    char q[PATH_MAX + 256];
    int n = scandir(dir, &list, no_dots, alphasort);
    for (int i = 0; i < n; i++) {
        if (!keep || strcmp(list[i]->d_name, keep) != 0) {
            snprintf(q, sizeof q, "%s/%s", dir, list[i]->d_name);
            rmtree(q);
        }
        free(list[i]);
    }
    if (n >= 0)
        free(list);
}

/* ------------------------------------------------------------------ the fixtures and their reset */

static const char *const FIXED[] = {"f", "g", "e", "sub", "exe", "sh", "suid", "lnk", "dev"};
#define NFIXED (sizeof FIXED / sizeof FIXED[0])
static const struct timespec T_RESET[2] = {{1000000, 0}, {1000000, 0}};
static const struct timespec T_FIVE[2] = {{5000000, 0}, {5000000, 0}};

static int is_fixed(const char *name) {
    for (size_t i = 0; i < NFIXED; i++)
        if (strcmp(FIXED[i], name) == 0)
            return 1;
    return 0;
}

/* Writes a regular file in place: its inode stays, so a bind of it stays on it. */
static int put_file(const char *dir, const char *name, const char *text, mode_t mode) {
    char p[PATH_MAX];
    struct stat st;
    size_t len = strlen(text);
    int fd, fl = 0, e;
    snprintf(p, sizeof p, "%s/%s", dir, name);
    if (lstat(p, &st) == 0 && !S_ISREG(st.st_mode))
        rmtree(p);
    fd = open(p, O_WRONLY | O_CREAT | O_TRUNC | O_NOFOLLOW | O_CLOEXEC, mode);
    if (fd < 0)
        return -1;
    if (ioctl(fd, VM_GETFLAGS, &fl) == 0 && fl != 0) {
        fl = 0;
        ign(ioctl(fd, VM_SETFLAGS, &fl));
    }
    if (write(fd, text, len) != (ssize_t)len)
        goto fail;
    ign(fremovexattr(fd, "user.k"));
    if (fchown(fd, 0, 0) || fchmod(fd, mode))
        goto fail;
    close(fd);
    return 0;
fail:
    e = errno ? errno : EIO;
    close(fd);
    errno = e;
    return -1;
}

/* Makes a directory of mode 0755 and owner 0:0, and empties it but for one name. */
static int put_dir(const char *dir, const char *name, const char *keep) {
    char p[PATH_MAX];
    struct stat st;
    snprintf(p, sizeof p, "%s/%s", dir, name);
    if (lstat(p, &st) == 0 && !S_ISDIR(st.st_mode))
        rmtree(p);
    if (mkdir(p, 0755) < 0 && errno != EEXIST)
        return -1;
    empty_but(p, keep);
    if (lchown(p, 0, 0) || chmod(p, 0755))
        return -1;
    return 0;
}

static int copy_file(const char *src, const char *dst, mode_t mode) {
    char b[65536];
    ssize_t k;
    int in, out, e;
    in = open(src, O_RDONLY | O_CLOEXEC);
    if (in < 0)
        return -1;
    out = open(dst, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, 0700);
    if (out < 0) {
        e = errno;
        close(in);
        errno = e;
        return -1;
    }
    while ((k = read(in, b, sizeof b)) > 0)
        if (write(out, b, (size_t)k) != k)
            break;
    if (k != 0 || fchown(out, 0, 0) || fchmod(out, mode)) {
        e = errno ? errno : EIO;
        close(in);
        close(out);
        errno = e;
        return -1;
    }
    close(in);
    close(out);
    return 0;
}

/* Keeps a copy of a built program where it is one, else copies it again. */
static int put_prog(const char *dir, const char *name, const char *src, mode_t mode) {
    char p[PATH_MAX];
    struct stat st, ss;
    snprintf(p, sizeof p, "%s/%s", dir, name);
    if (stat(src, &ss) < 0)
        return -1;
    if (lstat(p, &st) == 0) {
        if (S_ISREG(st.st_mode) && st.st_size == ss.st_size && (st.st_mode & 07777) == mode && st.st_uid == 0 &&
            st.st_nlink == 1)
            return 0;
        rmtree(p);
    }
    return copy_file(src, p, mode);
}

/* Puts the bind of one file back on W/t/f where a case replaced the file. */
static void rebind_ff(void) {
    struct stat a, b;
    if (stat(W "/ff", &a) < 0 || stat(W "/t/f", &b) < 0)
        return;
    if (a.st_dev == b.st_dev && a.st_ino == b.st_ino)
        return;
    ign(umount2(W "/ff", MNT_DETACH));
    if (mount(W "/t/f", W "/ff", NULL, MS_BIND, NULL) == 0)
        ign(mount(NULL, W "/ff", NULL, MS_REMOUNT | MS_BIND | MS_RDONLY, NULL));
}

/* Puts one fixture directory back. Answers -1 with the first hard failure's errno, after every
 * step ran. */
static int reset(const char *dir, int sbro) {
    struct dirent **list;
    char p[PATH_MAX], t[8];
    int n, bad = 0, be = 0;
    ssize_t k;
#define STEP(x) do { if ((x) < 0 && !bad) { bad = 1; be = errno; } } while (0)
    if (sbro)
        ign(mount(NULL, dir, NULL, MS_REMOUNT, NULL));
    n = scandir(dir, &list, no_dots, alphasort);
    for (int i = 0; i < n; i++) {
        if (!is_fixed(list[i]->d_name)) {
            snprintf(p, sizeof p, "%s/%s", dir, list[i]->d_name);
            rmtree(p);
        }
        free(list[i]);
    }
    if (n >= 0)
        free(list);
    STEP(put_file(dir, "f", "data", 0644));
    STEP(put_file(dir, "g", "more", 0644));
    snprintf(p, sizeof p, "%s/f", dir);
    ign(setxattr(p, "user.r", "1", 1, 0));
    STEP(put_dir(dir, "e", NULL));
    STEP(put_dir(dir, "sub", "h"));
    snprintf(p, sizeof p, "%s/sub", dir);
    STEP(put_file(p, "h", "h", 0644));
    snprintf(p, sizeof p, "%s/sub/h", dir);
    STEP(utimensat(AT_FDCWD, p, T_RESET, AT_SYMLINK_NOFOLLOW));
    STEP(put_prog(dir, "exe", BUILD "/hello", 0755));
    STEP(put_prog(dir, "suid", BUILD "/euid", 04755));
    STEP(put_file(dir, "sh", "#!/bin/sh\nexit 3\n", 0755));
    snprintf(p, sizeof p, "%s/lnk", dir);
    k = readlink(p, t, sizeof t);
    if (!(k == 1 && t[0] == 'f')) {
        rmtree(p);
        STEP(symlink("f", p));
    }
    for (size_t i = 0; i < NFIXED; i++) {
        if (strcmp(FIXED[i], "dev") == 0)
            continue;
        snprintf(p, sizeof p, "%s/%s", dir, FIXED[i]);
        STEP(utimensat(AT_FDCWD, p, T_RESET, AT_SYMLINK_NOFOLLOW));
    }
    STEP(utimensat(AT_FDCWD, dir, T_RESET, 0));
    if (strcmp(dir, W "/t") == 0)
        rebind_ff();
    if (sbro)
        ign(mount(NULL, dir, NULL, MS_REMOUNT | MS_RDONLY, NULL));
#undef STEP
    errno = be;
    return bad ? -1 : 0;
}

/* ------------------------------------------------------------------ the snapshot */

static void record(struct buf *b, const char *dir, const char *label, const char *name) {
    char p[PATH_MAX], xl[1024];
    struct stat st;
    ssize_t k;
    int fd, fl;
    snprintf(p, sizeof p, "%s/%s", dir, name);
    if (lstat(p, &st) < 0) {
        bput(b, "%s%s ?%d\n", label, name, errno);
        return;
    }
    bput(b, "%s%s %o %u %u %lld %lu %lld.%09ld", label, name, (unsigned)st.st_mode, (unsigned)st.st_uid,
         (unsigned)st.st_gid, (long long)st.st_size, (unsigned long)st.st_nlink, (long long)st.st_mtim.tv_sec,
         (long)st.st_mtim.tv_nsec);
    k = llistxattr(p, xl, sizeof xl);
    for (ssize_t i = 0; i < k; i += (ssize_t)strlen(xl + i) + 1)
        bput(b, " x:%s", xl + i);
    if (S_ISREG(st.st_mode)) {
        fd = open(p, O_RDONLY | O_NONBLOCK | O_NOFOLLOW | O_CLOEXEC);
        if (fd >= 0) {
            fl = 0;
            if (ioctl(fd, VM_GETFLAGS, &fl) == 0)
                bput(b, " i:%x", (unsigned)fl);
            close(fd);
        }
    }
    bput(b, "\n");
}

static void snap_dir(struct buf *b, const char *dir, const char *label) {
    struct dirent **list;
    int n = scandir(dir, &list, NULL, alphasort);
    if (n < 0) {
        bput(b, "%s: %d\n", label, errno);
        return;
    }
    for (int i = 0; i < n; i++) {
        if (strcmp(list[i]->d_name, "..") != 0)
            record(b, dir, label, list[i]->d_name);
        free(list[i]);
    }
    free(list);
}

/* One text of a fixture directory: each of its names, then each name of sub. */
static void snap(struct buf *b, const char *dir) {
    char sub[PATH_MAX];
    snap_dir(b, dir, "");
    snprintf(sub, sizeof sub, "%s/sub", dir);
    snap_dir(b, sub, "sub/");
}

/* The names of a directory alone, for a busy mount point. */
static void snap_names(struct buf *b, const char *dir) {
    struct dirent **list;
    int n = scandir(dir, &list, no_dots, alphasort);
    if (n < 0) {
        bput(b, "?%d", errno);
        return;
    }
    for (int i = 0; i < n; i++) {
        bput(b, "%s/", list[i]->d_name);
        free(list[i]);
    }
    free(list);
}

static struct buf before, after;

/* ------------------------------------------------------------------ a case */

struct name {
    char path[256];
    int dfd; /* the directory descriptor the call takes */
    int fd;  /* the descriptor of the ways empty, fd and fdpath */
};

struct bmp;

struct cs {
    struct where w1, w2; /* the first name's place and the second's */
    int way, way2;
    struct name a, b;
    int fds[8];
    int nfds;
    int moved; /* the way changed the working directory */
    const char *key;
    const struct bmp *bp;
    char note[160];
};

static int keep(struct cs *c, int fd) {
    if (fd >= 0 && c->nfds < (int)(sizeof c->fds / sizeof c->fds[0]))
        c->fds[c->nfds++] = fd;
    return fd;
}

static void cleanup(struct cs *c) {
    for (int i = 0; i < c->nfds; i++)
        close(c->fds[i]);
    c->nfds = 0;
    if (c->moved)
        ign(chdir("/"));
    c->moved = 0;
}

/* Forms a name of a fixture by a way. A step that fails answers -1 with its errno. */
static int form(struct cs *c, struct name *n, const struct where *w, int way, const char *leaf) {
    char p[sizeof n->path];
    int fd;
    if (w->file)
        leaf = "ff";
    n->dfd = AT_FDCWD;
    n->fd = -1;
    n->path[0] = 0;
    snprintf(p, sizeof p, "%s/%s", w->dir, leaf);
    switch (way) {
    case ABS:
        snprintf(n->path, sizeof n->path, "%s", p);
        return 0;
    case CWD:
    case PROCCWD:
        if (chdir(w->dir) < 0)
            return -1;
        c->moved = 1;
        if (way == CWD)
            snprintf(n->path, sizeof n->path, "%s", leaf);
        else
            snprintf(n->path, sizeof n->path, "/proc/self/cwd/%s", leaf);
        return 0;
    case DIRFD:
    case PROCDIR:
        fd = keep(c, open(w->dir, O_PATH | O_DIRECTORY));
        if (fd < 0)
            return -1;
        if (way == DIRFD) {
            n->dfd = fd;
            snprintf(n->path, sizeof n->path, "%s", leaf);
        } else {
            snprintf(n->path, sizeof n->path, "/proc/self/fd/%d/%s", fd, leaf);
        }
        return 0;
    case LINK:
        snprintf(n->path, sizeof n->path, "%s/%s", w->link, leaf);
        return 0;
    case RLINK:
        if (w->file)
            snprintf(n->path, sizeof n->path, "%s", W "/links/rff");
        else
            snprintf(n->path, sizeof n->path, "%s/%s", w->rlink, leaf);
        return 0;
    case DOTDOT:
        snprintf(n->path, sizeof n->path, "%s/%s", w->up, leaf);
        return 0;
    case PROCFD:
        fd = keep(c, open(p, O_PATH));
        if (fd < 0)
            return -1;
        snprintf(n->path, sizeof n->path, "/proc/self/fd/%d", fd);
        return 0;
    case EMPTY:
    case FD:
    case FDPATH:
        fd = keep(c, open(p, way == FD ? O_RDONLY | O_NONBLOCK | O_NOFOLLOW : O_PATH | O_NOFOLLOW));
        if (fd < 0)
            return -1;
        n->fd = fd;
        if (way == EMPTY)
            n->dfd = fd;
        return 0;
    }
    errno = EINVAL;
    return -1;
}

/* The first name of a case by its way, and the second; a failing step ends the case. */
#define N1(leaf) do { if (form(c, &c->a, &c->w1, c->way, (leaf)) < 0) return -1; } while (0)
#define N2(leaf) do { if (form(c, &c->b, &c->w2, c->way2, (leaf)) < 0) return -1; } while (0)
#define PA (c->a.path)
#define DA (c->a.dfd)
#define FA (c->a.fd)
#define PB (c->b.path)
#define DB (c->b.dfd)
#define EF (c->way == EMPTY ? AT_EMPTY_PATH : 0)

/* A call that opens closes the new descriptor at once and counts as 0. */
static long opened(long r) {
    if (r >= 0) {
        close((int)r);
        return 0;
    }
    return r;
}

/* Runs an exec call in a child: its standard error on /dev/null, its standard output a pipe that
 * the probe reads. The case's note tells how the child ended and what it printed. */
static long run_child(struct cs *c, int as_user, long nr, int dfd, const char *path, const char *arg0,
                      const char *arg1, int flags) {
    char *argv[3] = {(char *)arg0, (char *)arg1, NULL};
    char *envp[1] = {NULL};
    char out[100], junk[256];
    size_t got = 0;
    int p[2], st, e;
    pid_t pid;
    if (pipe2(p, O_CLOEXEC) < 0)
        return -1;
    fflush(stdout);
    pid = fork();
    if (pid < 0) {
        e = errno;
        close(p[0]);
        close(p[1]);
        errno = e;
        return -1;
    }
    if (pid == 0) {
        int nul = open("/dev/null", O_WRONLY);
        const char *name;
        if (nul < 0 || dup2(nul, 2) < 0 || dup2(p[1], 1) < 0)
            _exit(124);
        if (as_user && (setgroups(0, NULL) < 0 || setresgid(1000, 1000, 1000) < 0 || setresuid(1000, 1000, 1000) < 0))
            _exit(125);
        if (nr == SYS_execve)
            syscall(SYS_execve, path, argv, envp);
        else
            syscall(SYS_execveat, dfd, path, argv, envp, flags);
        name = strerrorname_np(errno);
        dprintf(1, "errno=%s", name ? name : "?");
        _exit(126);
    }
    close(p[1]);
    for (;;) {
        ssize_t k = got < 99 ? read(p[0], out + got, 99 - got) : read(p[0], junk, sizeof junk);
        if (k < 0 && errno == EINTR)
            continue;
        if (k <= 0)
            break;
        if (got < 99)
            got += (size_t)k;
    }
    close(p[0]);
    out[got] = 0;
    while (waitpid(pid, &st, 0) < 0)
        if (errno != EINTR)
            return -1;
    if (WIFSIGNALED(st))
        snprintf(c->note, sizeof c->note, " signal=%d", WTERMSIG(st));
    else if (got)
        snprintf(c->note, sizeof c->note, " exit=%d %s", WEXITSTATUS(st), out);
    else
        snprintf(c->note, sizeof c->note, " exit=%d", WEXITSTATUS(st));
    return 0;
}

static const char *fl_text(unsigned long f, char *s) {
    s[0] = f & ST_RDONLY ? 'r' : '-';
    s[1] = f & ST_NOSUID ? 's' : '-';
    s[2] = f & ST_NODEV ? 'd' : '-';
    s[3] = f & ST_NOEXEC ? 'x' : '-';
    s[4] = 0;
    return s;
}

/* ------------------------------------------------------------------ the read-only rule */

static long o_open_w(struct cs *c) { N1("f"); return opened(syscall(SYS_open, PA, O_WRONLY)); }
static long o_open_rw(struct cs *c) { N1("f"); return opened(syscall(SYS_open, PA, O_RDWR)); }
static long o_open_creat(struct cs *c) { N1("n"); return opened(syscall(SYS_open, PA, O_WRONLY | O_CREAT, 0644)); }
static long o_openat_w(struct cs *c) { N1("f"); return opened(syscall(SYS_openat, DA, PA, O_WRONLY)); }
static long o_openat_trunc(struct cs *c) { N1("f"); return opened(syscall(SYS_openat, DA, PA, O_RDONLY | O_TRUNC)); }
static long o_openat_creat_old(struct cs *c) {
    N1("f");
    return opened(syscall(SYS_openat, DA, PA, O_RDONLY | O_CREAT, 0644));
}

static long o_openat_excl(struct cs *c) {
    N1("n");
    return opened(syscall(SYS_openat, DA, PA, O_RDONLY | O_CREAT | O_EXCL, 0644));
}

static long o_openat_tmpfile(struct cs *c) {
    N1("sub");
    return opened(syscall(SYS_openat, DA, PA, O_TMPFILE | O_WRONLY, 0644));
}

static long o_openat2_w(struct cs *c) {
    struct vm_how how = {O_WRONLY, 0, 0};
    N1("f");
    return opened(syscall(SYS_openat2, DA, PA, &how, sizeof how));
}

static long o_creat(struct cs *c) { N1("n"); return opened(syscall(SYS_creat, PA, 0644)); }
static long o_truncate(struct cs *c) { N1("f"); return syscall(SYS_truncate, PA, 0); }
static long o_ftruncate(struct cs *c) { N1("f"); return syscall(SYS_ftruncate, FA, 0); }
static long o_access_w(struct cs *c) { N1("f"); return syscall(SYS_access, PA, W_OK); }
static long o_faccessat_w(struct cs *c) { N1("f"); return syscall(SYS_faccessat, DA, PA, W_OK); }
static long o_faccessat2_w(struct cs *c) { N1("f"); return syscall(SYS_faccessat2, DA, PA, W_OK, AT_EACCESS | EF); }
static long o_mkdir(struct cs *c) { N1("n"); return syscall(SYS_mkdir, PA, 0755); }
static long o_mkdirat(struct cs *c) { N1("n"); return syscall(SYS_mkdirat, DA, PA, 0755); }
static long o_mknod_fifo(struct cs *c) { N1("n"); return syscall(SYS_mknod, PA, S_IFIFO | 0644, 0); }
static long o_mknodat_reg(struct cs *c) { N1("n"); return syscall(SYS_mknodat, DA, PA, S_IFREG | 0644, 0); }
static long o_symlink(struct cs *c) { N1("n"); return syscall(SYS_symlink, "f", PA); }
static long o_symlinkat(struct cs *c) { N1("n"); return syscall(SYS_symlinkat, "f", DA, PA); }
static long o_link(struct cs *c) { N1("f"); N2("n"); return syscall(SYS_link, PA, PB); }
static long o_linkat(struct cs *c) { N1("f"); N2("n"); return syscall(SYS_linkat, DA, PA, DB, PB, 0); }
static long o_linkat_follow(struct cs *c) {
    N1("f");
    N2("n");
    return syscall(SYS_linkat, DA, PA, DB, PB, AT_SYMLINK_FOLLOW);
}
static long o_linkat_empty(struct cs *c) {
    N1("f");
    N2("n");
    return syscall(SYS_linkat, DA, PA, DB, PB, AT_EMPTY_PATH);
}
static long o_unlink(struct cs *c) { N1("f"); return syscall(SYS_unlink, PA); }
static long o_unlinkat(struct cs *c) { N1("f"); return syscall(SYS_unlinkat, DA, PA, 0); }
static long o_rmdir(struct cs *c) { N1("e"); return syscall(SYS_rmdir, PA); }
static long o_unlinkat_dir(struct cs *c) { N1("e"); return syscall(SYS_unlinkat, DA, PA, AT_REMOVEDIR); }
static long o_rename(struct cs *c) { N1("f"); N2("n"); return syscall(SYS_rename, PA, PB); }
static long o_renameat(struct cs *c) { N1("f"); N2("n"); return syscall(SYS_renameat, DA, PA, DB, PB); }
static long o_renameat2(struct cs *c) { N1("f"); N2("n"); return syscall(SYS_renameat2, DA, PA, DB, PB, 0); }

static long o_renameat2_noreplace(struct cs *c) {
    N1("f");
    N2("g");
    return syscall(SYS_renameat2, DA, PA, DB, PB, RENAME_NOREPLACE);
}

static long o_renameat2_exchange(struct cs *c) {
    N1("f");
    N2("g");
    return syscall(SYS_renameat2, DA, PA, DB, PB, RENAME_EXCHANGE);
}

static long o_renameat2_whiteout(struct cs *c) {
    N1("f");
    N2("n");
    return syscall(SYS_renameat2, DA, PA, DB, PB, RENAME_WHITEOUT);
}

static long o_chmod(struct cs *c) { N1("f"); return syscall(SYS_chmod, PA, 0600); }
static long o_fchmodat(struct cs *c) { N1("f"); return syscall(SYS_fchmodat, DA, PA, 0600); }

static long o_fchmodat2(struct cs *c) {
    N1("f");
    return syscall(SYS_fchmodat2, DA, PA, 0600, c->way == EMPTY ? AT_EMPTY_PATH : AT_SYMLINK_NOFOLLOW);
}

static long o_fchmod(struct cs *c) { N1("f"); return syscall(SYS_fchmod, FA, 0600); }
static long o_chown(struct cs *c) { N1("f"); return syscall(SYS_chown, PA, 1, 1); }
static long o_lchown(struct cs *c) { N1("f"); return syscall(SYS_lchown, PA, 1, 1); }
static long o_fchownat(struct cs *c) { N1("f"); return syscall(SYS_fchownat, DA, PA, 1, 1, EF); }
static long o_fchown(struct cs *c) { N1("f"); return syscall(SYS_fchown, FA, 1, 1); }

static long o_utime(struct cs *c) {
    struct utimbuf u = {3000000, 3000000};
    N1("f");
    return syscall(SYS_utime, PA, &u);
}

static const struct timeval TV_TWO[2] = {{2000000, 0}, {2000000, 0}};
static long o_utimes(struct cs *c) { N1("f"); return syscall(SYS_utimes, PA, TV_TWO); }
static long o_futimesat(struct cs *c) { N1("f"); return syscall(SYS_futimesat, DA, PA, TV_TWO); }
static long o_utimensat(struct cs *c) { N1("f"); return syscall(SYS_utimensat, DA, PA, T_RESET, EF); }
static long o_utimensat_now(struct cs *c) { N1("f"); return syscall(SYS_utimensat, DA, PA, NULL, 0); }
static long o_utimensat_fd(struct cs *c) { N1("f"); return syscall(SYS_utimensat, FA, NULL, T_RESET, 0); }
static long o_setxattr(struct cs *c) { N1("f"); return syscall(SYS_setxattr, PA, "user.k", "v", 1, 0); }
static long o_lsetxattr(struct cs *c) { N1("f"); return syscall(SYS_lsetxattr, PA, "user.k", "v", 1, 0); }
static long o_fsetxattr(struct cs *c) { N1("f"); return syscall(SYS_fsetxattr, FA, "user.k", "v", 1, 0); }
static long o_removexattr(struct cs *c) { N1("f"); return syscall(SYS_removexattr, PA, "user.r"); }
static long o_lremovexattr(struct cs *c) { N1("f"); return syscall(SYS_lremovexattr, PA, "user.r"); }
static long o_fremovexattr(struct cs *c) { N1("f"); return syscall(SYS_fremovexattr, FA, "user.r"); }
static long o_setflags(struct cs *c) {
    int fl = VM_NOATIME_FL;
    N1("f");
    return syscall(SYS_ioctl, FA, VM_SETFLAGS, &fl);
}

static long o_fssetxattr(struct cs *c) {
    struct vm_fsxattr x;
    memset(&x, 0, sizeof x);
    N1("f");
    if (syscall(SYS_ioctl, FA, VM_FSGETXATTR, &x) < 0)
        return -1;
    x.xflags |= VM_XFLAG_NOATIME;
    return syscall(SYS_ioctl, FA, VM_FSSETXATTR, &x);
}

static long o_bind_unix(struct cs *c) {
    struct sockaddr_un sa;
    int s;
    N1("n");
    s = keep(c, socket(AF_UNIX, SOCK_STREAM, 0));
    if (s < 0)
        return -1;
    if (strlen(PA) >= sizeof sa.sun_path) {
        errno = ENAMETOOLONG;
        return -1;
    }
    memset(&sa, 0, sizeof sa);
    sa.sun_family = AF_UNIX;
    memcpy(sa.sun_path, PA, strlen(PA) + 1);
    return syscall(SYS_bind, s, &sa, sizeof sa);
}

static long o_statfs(struct cs *c) {
    struct statfs st;
    char fl[8];
    long r;
    N1("f");
    r = syscall(SYS_statfs, PA, &st);
    if (r == 0)
        snprintf(c->note, sizeof c->note, " flags=%s", fl_text((unsigned long)st.f_flags, fl));
    return r;
}

static long o_fstatfs(struct cs *c) {
    struct statfs st;
    char fl[8];
    long r;
    N1("f");
    r = syscall(SYS_fstatfs, FA, &st);
    if (r == 0)
        snprintf(c->note, sizeof c->note, " flags=%s", fl_text((unsigned long)st.f_flags, fl));
    return r;
}

/* ------------------------------------------------------------------ the noexec rule */

static long o_execve(struct cs *c) { N1("exe"); return run_child(c, 0, SYS_execve, AT_FDCWD, PA, PA, NULL, 0); }
static long o_execve_script(struct cs *c) { N1("sh"); return run_child(c, 0, SYS_execve, AT_FDCWD, PA, PA, NULL, 0); }
static long o_execveat(struct cs *c) { N1("exe"); return run_child(c, 0, SYS_execveat, DA, PA, "exe", NULL, EF); }
static long o_ldso(struct cs *c) { N1("exe"); return run_child(c, 0, SYS_execve, AT_FDCWD, LOADER, LOADER, PA, 0); }

/* A script whose interpreter is the program of the mount, by its path. */
static long o_interp(struct cs *c) {
    char script[PATH_MAX], text[PATH_MAX + 8];
    int fd, len, e;
    N1("exe");
    snprintf(script, sizeof script, BUILD "/interp-%s", c->key);
    len = snprintf(text, sizeof text, "#!%s\n", PA);
    fd = open(script, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0755);
    if (fd < 0)
        return -1;
    if (write(fd, text, (size_t)len) != len || fchmod(fd, 0755) < 0) {
        e = errno ? errno : EIO;
        close(fd);
        errno = e;
        return -1;
    }
    close(fd);
    return run_child(c, 0, SYS_execve, AT_FDCWD, script, script, NULL, 0);
}

static long map_exec(struct cs *c, int shared) {
    long a;
    N1("exe");
    a = syscall(SYS_mmap, NULL, 4096, PROT_READ | PROT_EXEC, shared ? MAP_SHARED : MAP_PRIVATE, FA, 0);
    if (a == -1)
        return -1;
    munmap((void *)a, 4096);
    return 0;
}

static long o_mmap_exec(struct cs *c) { return map_exec(c, 0); }
static long o_mmap_shared_exec(struct cs *c) { return map_exec(c, 1); }

static long protect_exec(struct cs *c, int pkey) {
    long a, r;
    int e;
    N1("exe");
    a = syscall(SYS_mmap, NULL, 4096, PROT_READ, MAP_PRIVATE, FA, 0);
    if (a == -1)
        return -1;
    if (pkey)
        r = syscall(SYS_pkey_mprotect, a, 4096, PROT_READ | PROT_EXEC, -1);
    else
        r = syscall(SYS_mprotect, a, 4096, PROT_READ | PROT_EXEC);
    e = errno;
    munmap((void *)a, 4096);
    errno = e;
    return r;
}

static long o_mprotect_exec(struct cs *c) { return protect_exec(c, 0); }
static long o_pkey_mprotect_exec(struct cs *c) { return protect_exec(c, 1); }
static long o_access_x(struct cs *c) { N1("exe"); return syscall(SYS_access, PA, X_OK); }
static long o_faccessat_x(struct cs *c) { N1("exe"); return syscall(SYS_faccessat, DA, PA, X_OK); }
static long o_faccessat2_x(struct cs *c) { N1("exe"); return syscall(SYS_faccessat2, DA, PA, X_OK, AT_EACCESS | EF); }

/* ------------------------------------------------------------------ the nodev and nosuid rules */

static long o_open_dev(struct cs *c) { N1("dev"); return opened(syscall(SYS_open, PA, O_RDONLY)); }
static long o_openat_dev(struct cs *c) { N1("dev"); return opened(syscall(SYS_openat, DA, PA, O_RDONLY)); }

static long o_openat2_dev(struct cs *c) {
    struct vm_how how = {O_RDONLY, 0, 0};
    N1("dev");
    return opened(syscall(SYS_openat2, DA, PA, &how, sizeof how));
}

/* As user 1000, which may not follow its own links of /proc to a descriptor that root opened. */
static long o_execve_suid(struct cs *c) { N1("suid"); return run_child(c, 1, SYS_execve, AT_FDCWD, PA, PA, NULL, 0); }
static long o_execveat_suid(struct cs *c) { N1("suid"); return run_child(c, 1, SYS_execveat, DA, PA, "exe", NULL, EF); }

/* ------------------------------------------------------------------ the rows of the flag rules */

typedef long (*opfn)(struct cs *);
struct op {
    int group;
    const char *name;
    const char *call; /* the system call the row makes */
    unsigned ways;
    int ff; /* it runs on the bind of one file: it names the target alone */
    opfn fn;
};
#define OP(g, n, c, w, f, fn) {g, n, c, w, f, fn}

static const struct op OPS[] = {
    OP(G_RO, "open-w", "open", P, 1, o_open_w),
    OP(G_RO, "open-rw", "open", P, 1, o_open_rw),
    OP(G_RO, "open-creat", "open", PN, 0, o_open_creat),
    OP(G_RO, "openat-w", "openat", A, 1, o_openat_w),
    OP(G_RO, "openat-trunc", "openat", A, 1, o_openat_trunc),
    OP(G_RO, "openat-creat-old", "openat", A, 1, o_openat_creat_old),
    OP(G_RO, "openat-excl", "openat", AN, 0, o_openat_excl),
    OP(G_RO, "openat-tmpfile", "openat", A, 0, o_openat_tmpfile),
    OP(G_RO, "openat2-w", "openat2", A, 1, o_openat2_w),
    OP(G_RO, "creat", "creat", PN, 0, o_creat),
    OP(G_RO, "truncate", "truncate", P, 1, o_truncate),
    OP(G_RO, "ftruncate", "ftruncate", D, 1, o_ftruncate),
    OP(G_RO, "access-w", "access", P, 1, o_access_w),
    OP(G_RO, "faccessat-w", "faccessat", A, 1, o_faccessat_w),
    OP(G_RO, "faccessat2-w", "faccessat2", AE, 1, o_faccessat2_w),
    OP(G_RO, "mkdir", "mkdir", PN, 0, o_mkdir),
    OP(G_RO, "mkdirat", "mkdirat", AN, 0, o_mkdirat),
    OP(G_RO, "mknod-fifo", "mknod", PN, 0, o_mknod_fifo),
    OP(G_RO, "mknodat-reg", "mknodat", AN, 0, o_mknodat_reg),
    OP(G_RO, "symlink", "symlink", PN, 0, o_symlink),
    OP(G_RO, "symlinkat", "symlinkat", AN, 0, o_symlinkat),
    OP(G_RO, "link", "link", P, 0, o_link),
    OP(G_RO, "linkat", "linkat", A, 0, o_linkat),
    OP(G_RO, "linkat-follow", "linkat", A, 0, o_linkat_follow),
    OP(G_RO, "linkat-empty", "linkat", E, 0, o_linkat_empty),
    OP(G_RO, "unlink", "unlink", P, 0, o_unlink),
    OP(G_RO, "unlinkat", "unlinkat", A, 0, o_unlinkat),
    OP(G_RO, "rmdir", "rmdir", P, 0, o_rmdir),
    OP(G_RO, "unlinkat-dir", "unlinkat", A, 0, o_unlinkat_dir),
    OP(G_RO, "rename", "rename", P, 0, o_rename),
    OP(G_RO, "renameat", "renameat", A, 0, o_renameat),
    OP(G_RO, "renameat2", "renameat2", A, 0, o_renameat2),
    OP(G_RO, "renameat2-noreplace", "renameat2", A, 0, o_renameat2_noreplace),
    OP(G_RO, "renameat2-exchange", "renameat2", A, 0, o_renameat2_exchange),
    OP(G_RO, "renameat2-whiteout", "renameat2", A, 0, o_renameat2_whiteout),
    OP(G_RO, "chmod", "chmod", P, 1, o_chmod),
    OP(G_RO, "fchmodat", "fchmodat", A, 1, o_fchmodat),
    OP(G_RO, "fchmodat2", "fchmodat2", AE, 1, o_fchmodat2),
    OP(G_RO, "fchmod", "fchmod", D, 1, o_fchmod),
    OP(G_RO, "chown", "chown", P, 1, o_chown),
    OP(G_RO, "lchown", "lchown", P, 1, o_lchown),
    OP(G_RO, "fchownat", "fchownat", AE, 1, o_fchownat),
    OP(G_RO, "fchown", "fchown", D, 1, o_fchown),
    OP(G_RO, "utime", "utime", P, 1, o_utime),
    OP(G_RO, "utimes", "utimes", P, 1, o_utimes),
    OP(G_RO, "futimesat", "futimesat", A, 1, o_futimesat),
    OP(G_RO, "utimensat", "utimensat", AE, 1, o_utimensat),
    OP(G_RO, "utimensat-now", "utimensat", A, 1, o_utimensat_now),
    OP(G_RO, "utimensat-fd", "utimensat", D, 1, o_utimensat_fd),
    OP(G_RO, "setxattr", "setxattr", P, 1, o_setxattr),
    OP(G_RO, "lsetxattr", "lsetxattr", P, 1, o_lsetxattr),
    OP(G_RO, "fsetxattr", "fsetxattr", D, 1, o_fsetxattr),
    OP(G_RO, "removexattr", "removexattr", P, 1, o_removexattr),
    OP(G_RO, "lremovexattr", "lremovexattr", P, 1, o_lremovexattr),
    OP(G_RO, "fremovexattr", "fremovexattr", D, 1, o_fremovexattr),
    OP(G_RO, "setflags", "ioctl", D, 1, o_setflags),
    OP(G_RO, "fssetxattr", "ioctl", D, 1, o_fssetxattr),
    OP(G_RO, "bind-unix", "bind", PN, 0, o_bind_unix),
    OP(G_RO | G_ST, "statfs", "statfs", P, 1, o_statfs),
    OP(G_RO | G_ST, "fstatfs", "fstatfs", D, 1, o_fstatfs),

    OP(G_NX, "execve", "execve", P, 0, o_execve),
    OP(G_NX, "execve-script", "execve", P, 0, o_execve_script),
    OP(G_NX, "execveat", "execveat", AE, 0, o_execveat),
    OP(G_NX, "ldso", "execve", WA, 0, o_ldso),
    OP(G_NX, "interp", "execve", WAD, 0, o_interp),
    OP(G_NX, "mmap-exec", "mmap", D, 0, o_mmap_exec),
    OP(G_NX, "mmap-shared-exec", "mmap", D, 0, o_mmap_shared_exec),
    OP(G_NX, "mprotect-exec", "mprotect", D, 0, o_mprotect_exec),
    OP(G_NX, "pkey-mprotect-exec", "pkey_mprotect", D, 0, o_pkey_mprotect_exec),
    OP(G_NX, "access-x", "access", P, 0, o_access_x),
    OP(G_NX, "faccessat-x", "faccessat", A, 0, o_faccessat_x),
    OP(G_NX, "faccessat2-x", "faccessat2", AE, 0, o_faccessat2_x),

    OP(G_ND, "open-dev", "open", P, 0, o_open_dev),
    OP(G_ND, "openat-dev", "openat", A, 0, o_openat_dev),
    OP(G_ND, "openat2-dev", "openat2", A, 0, o_openat2_dev),

    OP(G_NS, "execve-suid", "execve", S, 0, o_execve_suid),
    OP(G_NS, "execveat-suid", "execveat", SDE, 0, o_execveat_suid),
};
#define NOPS (sizeof OPS / sizeof OPS[0])

/* ------------------------------------------------------------------ the bounds of a mount */

static long x_link(struct cs *c) { N1("f"); N2("n"); return syscall(SYS_link, PA, PB); }
static long x_linkat(struct cs *c) { N1("f"); N2("n"); return syscall(SYS_linkat, DA, PA, DB, PB, 0); }
static long x_linkat_follow(struct cs *c) {
    N1("f");
    N2("n");
    return syscall(SYS_linkat, DA, PA, DB, PB, AT_SYMLINK_FOLLOW);
}

/* The new name by a descriptor of the second mount's place. */
static long x_linkat_empty(struct cs *c) {
    int e2;
    N1("f");
    e2 = keep(c, open(c->w2.dir, O_PATH | O_DIRECTORY));
    if (e2 < 0)
        return -1;
    return syscall(SYS_linkat, DA, PA, e2, "n", AT_EMPTY_PATH);
}

static long x_rename(struct cs *c) { N1("f"); N2("n"); return syscall(SYS_rename, PA, PB); }
static long x_renameat(struct cs *c) { N1("f"); N2("n"); return syscall(SYS_renameat, DA, PA, DB, PB); }
static long x_renameat2(struct cs *c) { N1("f"); N2("n"); return syscall(SYS_renameat2, DA, PA, DB, PB, 0); }

static long x_renameat2_noreplace(struct cs *c) {
    N1("f");
    N2("g");
    return syscall(SYS_renameat2, DA, PA, DB, PB, RENAME_NOREPLACE);
}

static long x_renameat2_exchange(struct cs *c) {
    N1("f");
    N2("g");
    return syscall(SYS_renameat2, DA, PA, DB, PB, RENAME_EXCHANGE);
}

static long x_rename_dir(struct cs *c) { N1("sub"); N2("n"); return syscall(SYS_renameat, DA, PA, DB, PB); }

/* f of the first mount to read, g of the second to write. */
static int pair_fds(struct cs *c, int *src, int *dst) {
    char p[PATH_MAX];
    snprintf(p, sizeof p, "%s/f", c->w1.dir);
    *src = keep(c, open(p, O_RDONLY));
    if (*src < 0)
        return -1;
    snprintf(p, sizeof p, "%s/g", c->w2.dir);
    *dst = keep(c, open(p, O_RDWR));
    return *dst < 0 ? -1 : 0;
}

static long x_ficlone(struct cs *c) {
    int src, dst;
    if (pair_fds(c, &src, &dst) < 0)
        return -1;
    return syscall(SYS_ioctl, dst, VM_FICLONE, src);
}

static long x_ficlonerange(struct cs *c) {
    struct vm_clone_range r;
    int src, dst;
    if (pair_fds(c, &src, &dst) < 0)
        return -1;
    memset(&r, 0, sizeof r);
    r.src_fd = src;
    return syscall(SYS_ioctl, dst, VM_FICLONERANGE, &r);
}

static long x_fideduperange(struct cs *c) {
    struct {
        struct vm_dedupe_head h;
        struct vm_dedupe_info i;
    } r;
    int src, dst;
    long rr;
    if (pair_fds(c, &src, &dst) < 0)
        return -1;
    memset(&r, 0, sizeof r);
    r.h.src_length = 4;
    r.h.dest_count = 1;
    r.i.dest_fd = dst;
    rr = syscall(SYS_ioctl, src, VM_FIDEDUPERANGE, &r);
    if (rr == 0)
        snprintf(c->note, sizeof c->note, " status=%d", (int)r.i.status);
    return rr;
}

static long x_copy_file_range(struct cs *c) {
    int src, dst;
    long n;
    if (pair_fds(c, &src, &dst) < 0)
        return -1;
    n = syscall(SYS_copy_file_range, src, NULL, dst, NULL, 4, 0);
    if (n >= 0)
        snprintf(c->note, sizeof c->note, " copied=%ld", n);
    return n;
}

struct xop {
    const char *name;
    const char *call; /* the system call the row makes */
    unsigned ways;
    opfn fn;
};
#define XOP(n, c, w, fn) {n, c, w, fn}
#define BOP(n, c, w, fn) {n, c, w, fn}

static const struct xop XOPS[] = {
    XOP("link", "link", PN, x_link),
    XOP("linkat", "linkat", AN, x_linkat),
    XOP("linkat-follow", "linkat", A, x_linkat_follow),
    XOP("linkat-empty", "linkat", E, x_linkat_empty),
    XOP("rename", "rename", P, x_rename),
    XOP("renameat", "renameat", AN, x_renameat),
    XOP("renameat2", "renameat2", AN, x_renameat2),
    XOP("renameat2-noreplace", "renameat2", AN, x_renameat2_noreplace),
    XOP("renameat2-exchange", "renameat2", AN, x_renameat2_exchange),
    XOP("rename-dir", "renameat", AN, x_rename_dir),
    XOP("ficlone", "ioctl", F1, x_ficlone),
    XOP("ficlonerange", "ioctl", F1, x_ficlonerange),
    XOP("fideduperange", "ioctl", F1, x_fideduperange),
    XOP("copy_file_range", "copy_file_range", F1, x_copy_file_range),
};
#define NXOPS (sizeof XOPS / sizeof XOPS[0])

static const char *const PAIRS[][2] = {
    {"t", "ba"}, {"ba", "bb"}, {"ba", "ba"}, {"t", "t"}, {"la", "lb"}, {"la", "lba"},
    {"la", "la"}, {"ra", "rb"}, {"ra", "ra"}, {"t", "tx"}, {"t", "ra"},
};
#define NPAIRS (sizeof PAIRS / sizeof PAIRS[0])

/* ------------------------------------------------------------------ a busy mount point */

struct bmp {
    const char *key;
    const char *name;   /* the mount point's name in its parent */
    int in_l;           /* its parent is L, else W */
    int file;           /* the mount point is a file */
    const char *beside; /* the name beside it to rename onto */
};

static const struct bmp BUSY[] = {
    {"ba", "ba", 0, 0, "xd"},
    {"ra", "ra", 0, 0, "xd"},
    {"la", "la", 1, 0, "xd"},
    {"ff", "ff", 0, 1, "xf"},
};
#define NBUSY (sizeof BUSY / sizeof BUSY[0])

static void where_parent(struct where *w, int in_l) {
    memset(w, 0, sizeof *w);
    w->dir = in_l ? L : W;
    snprintf(w->link, sizeof w->link, "%s", in_l ? W "/links/l" : W "/links/w");
    snprintf(w->up, sizeof w->up, "%s", in_l ? L "/lx/.." : W "/t/..");
}

/* rmdir for a directory, unlink for the file. */
static long b_remove(struct cs *c) {
    N1(c->bp->name);
    return c->bp->file ? syscall(SYS_unlink, PA) : syscall(SYS_rmdir, PA);
}

static long b_unlinkat(struct cs *c) {
    N1(c->bp->name);
    return syscall(SYS_unlinkat, DA, PA, c->bp->file ? 0 : AT_REMOVEDIR);
}

static long b_rename_away(struct cs *c) { N1(c->bp->name); N2("xaway"); return syscall(SYS_rename, PA, PB); }
static long b_renameat_away(struct cs *c) {
    N1(c->bp->name);
    N2("xaway");
    return syscall(SYS_renameat, DA, PA, DB, PB);
}

static long b_rename_onto(struct cs *c) { N1(c->bp->beside); N2(c->bp->name); return syscall(SYS_rename, PA, PB); }

static long b_renameat2_exchange(struct cs *c) {
    N1(c->bp->name);
    N2(c->bp->beside);
    return syscall(SYS_renameat2, DA, PA, DB, PB, RENAME_EXCHANGE);
}

static long b_renameat2_noreplace(struct cs *c) {
    N1(c->bp->beside);
    N2(c->bp->name);
    return syscall(SYS_renameat2, DA, PA, DB, PB, RENAME_NOREPLACE);
}

static const struct xop BOPS[] = {
    BOP("remove", "rmdir", BP, b_remove),
    BOP("unlinkat", "unlinkat", BN, b_unlinkat),
    BOP("rename-away", "rename", BP, b_rename_away),
    BOP("renameat-away", "renameat", BN, b_renameat_away),
    BOP("rename-onto", "rename", BP, b_rename_onto),
    BOP("renameat2-exchange", "renameat2", BN, b_renameat2_exchange),
    BOP("renameat2-noreplace", "renameat2", BN, b_renameat2_noreplace),
};
#define NBOPS (sizeof BOPS / sizeof BOPS[0])

/* Puts back what a wrong answer moved: xaway goes back to the mount point's name, and the name
 * beside it is made again where it is missing. */
static void busy_back(const struct bmp *b) {
    const char *parent = b->in_l ? L : W;
    char away[PATH_MAX], mp[PATH_MAX], beside[PATH_MAX];
    struct stat st;
    int fd;
    snprintf(away, sizeof away, "%s/xaway", parent);
    snprintf(mp, sizeof mp, "%s/%s", parent, b->name);
    snprintf(beside, sizeof beside, "%s/%s", parent, b->beside);
    if (lstat(away, &st) == 0)
        ign(rename(away, mp));
    if (lstat(beside, &st) == 0)
        return;
    if (b->file) {
        fd = open(beside, O_WRONLY | O_CREAT | O_CLOEXEC, 0644);
        if (fd >= 0)
            close(fd);
    } else {
        ign(mkdir(beside, 0755));
    }
}

/* ------------------------------------------------------------------ running the cases */

/* A snapshot: the texts of one or two fixture directories, or the names of a busy mount point's
 * parent. It reads each through the path of the reset, never through the mount under test. */
static void take(struct buf *b, const char *d1, const char *d2, int names) {
    b->n = 0;
    b->s[0] = 0;
    if (names) {
        snap_names(b, d1);
        return;
    }
    snap(b, d1);
    if (d2)
        snap(b, d2);
}

/* One case once its fixtures are back: a snapshot, the call by its way, the cleanup, a second
 * snapshot and the line. */
static void run_case(const char *rule, const char *where, const char *op, struct cs *c, opfn fn, const char *d1,
                     const char *d2, int names) {
    char b[16];
    long r;
    int e;
    take(&before, d1, d2, names);
    errno = 0;
    r = fn(c);
    e = errno;
    cleanup(c);
    take(&after, d1, d2, names);
    printf("%s %s %s %s: %s %s%s\n", rule, where, op, WAY[c->way], errname(r, e, b, sizeof b),
           strcmp(before.s, after.s) == 0 ? "same" : "changed", c->note);
}

/* The way of the second name: abs where the first way has no directory to share with it, and for
 * the bounds also where the working directory is the first mount's. */
static int second_way(int way, int bounds) {
    if (way == EMPTY || way == PROCFD || way == FD || way == FDPATH || (bounds && (way == CWD || way == PROCCWD)))
        return ABS;
    return way;
}

static void flag_rows(const char *rule, const struct mnt *m, int group) {
    for (size_t i = 0; i < NOPS; i++) {
        const struct op *o = &OPS[i];
        if (!(o->group & group) || (m->file && !o->ff))
            continue;
        for (int way = 0; way < NWAYS; way++) {
            struct cs c;
            if (!(o->ways & BIT(way)))
                continue;
            memset(&c, 0, sizeof c);
            ign(reset(m->reset, m->sbro));
            where_of(&c.w1, m);
            c.w2 = c.w1;
            c.way = way;
            c.way2 = second_way(way, 0);
            c.key = m->key;
            run_case(rule, m->key, o->name, &c, o->fn, m->reset, NULL, 0);
        }
    }
}

/* Each mount of the rule, each row of the rule, each way of the row. The read-only rule runs statfs
 * and fstatfs last, as its own rows; the other rules run them first. */
static void flag_rule(const char *rule, int group, const char *const *keys) {
    for (const char *const *k = keys; *k; k++) {
        const struct mnt *m = mount_of(*k);
        if (group != G_RO)
            flag_rows(rule, m, G_ST);
        flag_rows(rule, m, group);
    }
}

/* A case resets the first mount's fixtures and the second's where they are others. */
static void bounds(void) {
    char where[16];
    for (size_t i = 0; i < NPAIRS; i++) {
        const struct mnt *m1 = mount_of(PAIRS[i][0]), *m2 = mount_of(PAIRS[i][1]);
        const char *d2 = strcmp(m1->reset, m2->reset) != 0 ? m2->reset : NULL;
        snprintf(where, sizeof where, "%s>%s", m1->key, m2->key);
        for (size_t j = 0; j < NXOPS; j++) {
            for (int way = 0; way < NWAYS; way++) {
                struct cs c;
                if (!(XOPS[j].ways & BIT(way)))
                    continue;
                memset(&c, 0, sizeof c);
                ign(reset(m1->reset, m1->sbro));
                if (d2)
                    ign(reset(m2->reset, m2->sbro));
                where_of(&c.w1, m1);
                where_of(&c.w2, m2);
                c.way = way;
                c.way2 = second_way(way, 1);
                c.key = m1->key;
                run_case("xdev", where, XOPS[j].name, &c, XOPS[j].fn, m1->reset, d2, 0);
            }
        }
    }
}

static void busy(void) {
    for (size_t i = 0; i < NBUSY; i++) {
        const struct bmp *b = &BUSY[i];
        for (size_t j = 0; j < NBOPS; j++) {
            for (int way = 0; way < NWAYS; way++) {
                struct cs c;
                if (!(BOPS[j].ways & BIT(way)))
                    continue;
                memset(&c, 0, sizeof c);
                busy_back(b);
                where_parent(&c.w1, b->in_l);
                c.w2 = c.w1;
                c.way = c.way2 = way;
                c.key = b->key;
                c.bp = b;
                run_case("busy", b->key, BOPS[j].name, &c, BOPS[j].fn, c.w1.dir, NULL, 1);
            }
        }
    }
    for (size_t i = 0; i < NBUSY; i++)
        busy_back(&BUSY[i]);
}

/* ------------------------------------------------------------------ the scenarios */

static void say(const char *what, long r, int e) {
    char b[16];
    printf("scenario %s: %s\n", what, errname(r, e, b, sizeof b));
}

#define SAY(what, call) do { long r_; errno = 0; r_ = (call); say((what), r_, errno); } while (0)

/* A call that makes the name n, which goes again whatever the call answered. */
#define MADE(what, call, n) do { long r_; int e_; errno = 0; r_ = (call); e_ = errno; ign(unlink(n)); \
                                  say((what), r_, e_); } while (0)

static long remount(const char *place, unsigned long flags) {
    return syscall(SYS_mount, NULL, place, NULL, MS_REMOUNT | MS_BIND | flags, NULL);
}

static void close_both(int *fd, int *pfd) {
    if (*fd >= 0)
        close(*fd);
    if (*pfd >= 0)
        close(*pfd);
    *fd = *pfd = -1;
}

static void open_both(const char *file, int *fd, int *pfd) {
    *fd = open(file, O_RDONLY | O_CLOEXEC);
    *pfd = open(file, O_PATH | O_CLOEXEC);
}

/* The 12 calls on descriptors that the probe opened before the mount of their file changed: each
 * answers by the mount that the file is in now. */
static void after_open(const char *title, int fd, int pfd, const char *dir) {
    char pp[64], n[PATH_MAX];
    int fl = VM_NOATIME_FL;
    printf("-- %s\n", title);
    snprintf(pp, sizeof pp, "/proc/self/fd/%d", pfd);
    snprintf(n, sizeof n, "%s/n", dir);
    SAY("fchmod", syscall(SYS_fchmod, fd, 0600));
    SAY("fchown", syscall(SYS_fchown, fd, 1, 1));
    SAY("fsetxattr", syscall(SYS_fsetxattr, fd, "user.k", "v", 1, 0));
    SAY("setflags", syscall(SYS_ioctl, fd, VM_SETFLAGS, &fl));
    SAY("utimensat-fd", syscall(SYS_utimensat, fd, NULL, T_FIVE, 0));
    SAY("fchmodat2-empty", syscall(SYS_fchmodat2, pfd, "", 0600, AT_EMPTY_PATH));
    SAY("fchownat-empty", syscall(SYS_fchownat, pfd, "", 1, 1, AT_EMPTY_PATH));
    MADE("linkat-empty", syscall(SYS_linkat, pfd, "", AT_FDCWD, n, AT_EMPTY_PATH), n);
    SAY("chmod-procfd", syscall(SYS_chmod, pp, 0600));
    SAY("truncate-procfd", syscall(SYS_truncate, pp, 0));
    SAY("open-w-procfd", opened(syscall(SYS_open, pp, O_WRONLY)));
    MADE("linkat-procfd", syscall(SYS_linkat, AT_FDCWD, pp, AT_FDCWD, n, AT_SYMLINK_FOLLOW), n);
}

static void scenarios(void) {
    int fd = -1, pfd = -1, w;
    long tree, inside = -1, fs, mt, r;
    int e;

    /* A remount to read-only refuses while a writer is open, and holds once it is closed. */
    ign(reset(W "/t", 0));
    errno = 0;
    w = open(W "/ba/f", O_WRONLY | O_CLOEXEC);
    if (w < 0) {
        say("remount-ro-with-writer", -1, errno);
    } else {
        SAY("remount-ro-with-writer", remount(W "/ba", MS_RDONLY));
        close(w);
    }
    SAY("remount-ro", remount(W "/ba", MS_RDONLY));
    SAY("open-w-after", opened(syscall(SYS_open, W "/ba/f", O_WRONLY)));
    SAY("remount-rw", remount(W "/ba", 0));

    /* Descriptors opened before a remount to read-only. */
    ign(reset(W "/t", 0));
    open_both(W "/ba/f", &fd, &pfd);
    SAY("remount-ro-reader", remount(W "/ba", MS_RDONLY));
    after_open("opened before a remount", fd, pfd, W "/ba");
    close_both(&fd, &pfd);
    SAY("remount-rw", remount(W "/ba", 0));

    /* Descriptors opened before their mount moved. */
    ign(reset(W "/t", 0));
    ign(mkdir(W "/m0", 0755));
    ign(mkdir(W "/m1", 0755));
    SAY("bind m0", syscall(SYS_mount, W "/t", W "/m0", NULL, MS_BIND, NULL));
    SAY("remount m0 ro", remount(W "/m0", MS_RDONLY));
    open_both(W "/m0/f", &fd, &pfd);
    SAY("move m0 to m1", syscall(SYS_mount, W "/m0", W "/m1", NULL, MS_MOVE, NULL));
    after_open("opened before its mount moved", fd, pfd, W "/m1");
    SAY("chmod-new-path", syscall(SYS_chmod, W "/m1/f", 0600));
    SAY("chmod-old-path", syscall(SYS_chmod, W "/m0/f", 0600));
    close_both(&fd, &pfd);
    SAY("umount m1", syscall(SYS_umount2, W "/m1", 0));

    /* Descriptors opened before a lazy unmount. */
    ign(reset(W "/t", 0));
    ign(mkdir(W "/lz", 0755));
    SAY("bind lz", syscall(SYS_mount, W "/t", W "/lz", NULL, MS_BIND, NULL));
    SAY("remount lz ro", remount(W "/lz", MS_RDONLY));
    open_both(W "/lz/f", &fd, &pfd);
    SAY("umount lz lazily", syscall(SYS_umount2, W "/lz", MNT_DETACH));
    after_open("opened before a lazy unmount", fd, pfd, W "/t");
    close_both(&fd, &pfd);

    /* A detached clone of the read-only bind, then attached. */
    ign(reset(W "/t", 0));
    errno = 0;
    tree = syscall(SYS_open_tree, AT_FDCWD, W "/br", OPEN_TREE_CLONE | O_CLOEXEC);
    e = errno;
    r = tree;
    if (tree >= 0) {
        errno = 0;
        inside = openat((int)tree, "f", O_PATH | O_CLOEXEC);
        e = errno;
        r = inside;
    }
    say("open_tree br", r, e);
    MADE("linkat-empty from the detached clone", syscall(SYS_linkat, inside, "", AT_FDCWD, W "/t/n", AT_EMPTY_PATH),
         W "/t/n");
    ign(mkdir(W "/oc", 0755));
    SAY("move_mount the clone", syscall(SYS_move_mount, tree, "", AT_FDCWD, W "/oc", MOVE_MOUNT_F_EMPTY_PATH));
    SAY("chmod in the clone", syscall(SYS_chmod, W "/oc/f", 0600));
    SAY("link from the clone to its source", syscall(SYS_link, W "/oc/f", W "/br/n"));
    MADE("link from the clone to a bind", syscall(SYS_link, W "/oc/f", W "/ba/n"), W "/ba/n");
    if (inside >= 0)
        close((int)inside);
    if (tree >= 0)
        close((int)tree);
    ign(umount2(W "/oc", 0));

    /* A read-only mount of the new mount interface. */
    errno = 0;
    fs = syscall(SYS_fsopen, "tmpfs", 0);
    say("fsopen tmpfs", fs, errno);
    SAY("fsconfig create", syscall(SYS_fsconfig, fs, VM_FSCONFIG_CMD_CREATE, NULL, NULL, 0));
    errno = 0;
    mt = syscall(SYS_fsmount, fs, 0, MOUNT_ATTR_RDONLY);
    say("fsmount read-only", mt, errno);
    ign(mkdir(W "/fm", 0755));
    SAY("move_mount it", syscall(SYS_move_mount, mt, "", AT_FDCWD, W "/fm", MOVE_MOUNT_F_EMPTY_PATH));
    SAY("mkdir in it", syscall(SYS_mkdir, W "/fm/x", 0755));
    SAY("creat in it", opened(syscall(SYS_creat, W "/fm/y", 0644)));
    if (mt >= 0)
        close((int)mt);
    if (fs >= 0)
        close((int)fs);
    ign(umount2(W "/fm", 0));

    /* A bind follows the read-only flag of its superblock. */
    SAY("remount tr rw", syscall(SYS_mount, NULL, W "/tr", NULL, MS_REMOUNT, NULL));
    errno = 0;
    r = syscall(SYS_mkdir, W "/trb/x", 0755);
    e = errno;
    ign(rmdir(W "/trb/x"));
    say("mkdir in trb while rw", r, e);
    SAY("remount tr ro", syscall(SYS_mount, NULL, W "/tr", NULL, MS_REMOUNT | MS_RDONLY, NULL));
    SAY("mkdir in trb while ro", syscall(SYS_mkdir, W "/trb/x", 0755));

    /* The tenant's bind of the launcher's read-only mount. */
    SAY("remount llr rw", remount(W "/llr", 0));
    SAY("chmod in llr", syscall(SYS_chmod, W "/llr/f", 0600));
    SAY("chmod in lr", syscall(SYS_chmod, L "/lr/f", 0600));
    SAY("remount llr ro", remount(W "/llr", MS_RDONLY));
    ign(reset(L "/la", 0));
}

/* ------------------------------------------------------------------ the setup */

static void must(int ok, const char *what) {
    if (!ok)
        die(what);
}

/* A bind with a flag is three calls; a bind with no flag makes no remount, so it keeps the flags
 * of the mount it copies. */
static void bind_at(const char *from, const char *to, unsigned long flag) {
    must(mkdir(to, 0755) == 0, to);
    must(mount(from, to, NULL, MS_BIND, NULL) == 0, to);
    if (flag)
        must(mount(NULL, to, NULL, MS_REMOUNT | MS_BIND | flag, NULL) == 0, to);
}

static void fs_at(const char *type, const char *to, unsigned long flags) {
    must(mkdir(to, 0755) == 0, to);
    must(mount(type, to, type, flags, NULL) == 0, to);
}

static void fixtures(const char *dir) {
    must(reset(dir, 0) == 0, dir);
}

static void setup(void) {
    char link[PATH_MAX], rel[PATH_MAX];
    int fd;
    must(unshare(CLONE_NEWNS) == 0, "unshare");
    must(mount(NULL, "/", NULL, MS_REC | MS_PRIVATE, NULL) == 0, "private /");
    rmtree(W);
    must(mkdir(W, 0755) == 0, W);

    fs_at("tmpfs", W "/t", 0);
    fixtures(W "/t");
    fixtures(L "/la");
    bind_at(W "/t", W "/br", MS_RDONLY);
    bind_at(W "/br", W "/bbr", 0);
    bind_at(W "/t", W "/bx", MS_NOEXEC);
    bind_at(W "/t", W "/bs", MS_NOSUID);
    bind_at(W "/t", W "/ba", 0);
    bind_at(W "/t", W "/bb", 0);

    fs_at("tmpfs", W "/tr", 0);
    fixtures(W "/tr");
    bind_at(W "/tr", W "/trb", 0);
    must(mount(NULL, W "/tr", NULL, MS_REMOUNT | MS_RDONLY, NULL) == 0, W "/tr read-only");

    fs_at("tmpfs", W "/tx", MS_NOEXEC);
    fixtures(W "/tx");

    bind_at(L "/lr", W "/llr", 0);
    bind_at(L "/lx", W "/llx", 0);
    bind_at(L "/ld", W "/lld", 0);
    bind_at(L "/ls", W "/lls", 0);
    bind_at(L "/la", W "/lbr", MS_RDONLY);
    bind_at(L "/la", W "/bd", MS_NODEV);
    bind_at(L "/la", W "/lba", 0);

    fs_at("ramfs", W "/ra", 0);
    fixtures(W "/ra");
    fs_at("ramfs", W "/rb", 0);
    fixtures(W "/rb");

    fd = open(W "/ff", O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC, 0644);
    must(fd >= 0, W "/ff");
    close(fd);
    must(mount(W "/t/f", W "/ff", NULL, MS_BIND, NULL) == 0, W "/ff");
    must(mount(NULL, W "/ff", NULL, MS_REMOUNT | MS_BIND | MS_RDONLY, NULL) == 0, W "/ff read-only");

    must(mkdir(W "/xd", 0755) == 0, W "/xd");
    fd = open(W "/xf", O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC, 0644);
    must(fd >= 0, W "/xf");
    close(fd);
    must(mkdir(L "/xd", 0755) == 0 || errno == EEXIST, L "/xd");

    must(mkdir(W "/links", 0755) == 0, W "/links");
    for (size_t i = 0; i < NMOUNTS; i++) {
        const struct mnt *m = &MOUNTS[i];
        int below_l = strncmp(m->place, L "/", strlen(L "/")) == 0;
        const char *base = strrchr(m->place, '/') + 1;
        snprintf(link, sizeof link, W "/links/%s", m->key);
        must(symlink(m->place, link) == 0, link);
        snprintf(link, sizeof link, W "/links/r%s", m->key);
        snprintf(rel, sizeof rel, "%s%s", below_l ? "../../../srv/vm/" : "../", base);
        must(symlink(rel, link) == 0, link);
    }
    must(symlink(W, W "/links/w") == 0, W "/links/w");
    must(symlink(L, W "/links/l") == 0, W "/links/l");
}

static void mount_lines(void) {
    struct statfs st;
    char fl[8];
    for (size_t i = 0; i < NMOUNTS; i++) {
        if (statfs(MOUNTS[i].place, &st) == 0)
            printf("mount %s: flags=%s\n", MOUNTS[i].key, fl_text((unsigned long)st.f_flags, fl));
        else
            printf("mount %s:\n", MOUNTS[i].key);
    }
}

int main(void) {
    static const char *const RO[] = {"t", "la", "br", "bbr", "tr", "trb", "lr", "llr", "lbr", "ff", NULL};
    static const char *const NX[] = {"t", "la", "bx", "tx", "lx", "llx", NULL};
    static const char *const ND[] = {"la", "ld", "bd", "lld", NULL};
    static const char *const NS[] = {"t", "la", "bs", "ls", "lls", NULL};
    setvbuf(stdout, NULL, _IOLBF, 0);
    umask(022);
    (void)SCENARIO_CALLS;
    setup();
    mount_lines();
    flag_rule("ro", G_RO, RO);
    flag_rule("noexec", G_NX, NX);
    flag_rule("nodev", G_ND, ND);
    flag_rule("nosuid", G_NS, NS);
    bounds();
    busy();
    scenarios();
    return 0;
}
