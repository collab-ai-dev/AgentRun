/*
 * The /init of the VMM binary tests' proof guest, which scripts/guest/build-proof-image.sh builds
 * static into its root images. It reports on the console, each line prefixed `agentrun-guest: `:
 *
 *   <disk> size=<sectors> logical_block=<bytes> discard_max=<bytes> write_zeroes_max=<bytes>
 *          read_only=<0|1> nr_queues=<n>      for each writable drive there, vdb then vdc
 *   <disk> readback ok                         its first 4 MiB written, synced and read back
 *   <disk> zeroout ok                          its second MiB zeroed out (BLKZEROOUT): zeros
 *   <disk> discard ok reads=<zero|kept|other>  its third MiB discarded (BLKDISCARD), and what reads
 *   <disk> untouched MiB ok                    its fourth MiB still what was written
 *   tick <n> prev=<8 digits>                   each second from 1: <n> written as 8 digits into
 *                                              block 1024+n of vdb (4 KiB blocks), synced, then
 *                                              block 1024+n-1 read back
 *
 * A step that fails says `<disk> <step> failed: <why>`, and the drive's later steps are skipped;
 * the other drive and the ticks go on. In `prev=` a byte never written (zero) reads `0` and any
 * other byte but a digit `?`, so tick 1 reads `00000000`. Every read and write is O_DIRECT: what
 * reads back came from the device, not the guest's page cache. As PID 1 it never exits.
 */
#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mount.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

/* The block device ioctls, as the kernel defines them: no kernel headers are needed. */
#ifndef BLKDISCARD
#define BLKDISCARD _IO(0x12, 119)
#endif
#ifndef BLKZEROOUT
#define BLKZEROOUT _IO(0x12, 127)
#endif

#define MIB (1024L * 1024L)
#define BLOCK 4096L
/* The first block of the ticks, past the 4 MiB the drive steps use. */
#define TICK_BASE 1024L

static void say(const char *format, ...) {
    char line[512];
    int used = snprintf(line, sizeof line, "agentrun-guest: ");
    va_list args;
    va_start(args, format);
    int more = vsnprintf(line + used, sizeof line - used - 1, format, args);
    va_end(args);
    if (more < 0) return;
    used += more;
    if (used > (int)sizeof line - 2) used = sizeof line - 2;
    line[used++] = '\n';
    ssize_t ignored = write(1, line, used);
    (void)ignored;
}

/* A number of /sys/block/<disk>/<leaf>, or -1. */
static long long sysfs_number(const char *disk, const char *leaf) {
    char path[128], text[32] = {0};
    snprintf(path, sizeof path, "/sys/block/%s/%s", disk, leaf);
    int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return -1;
    ssize_t read_bytes = read(fd, text, sizeof text - 1);
    close(fd);
    return read_bytes > 0 ? strtoll(text, NULL, 10) : -1;
}

/* The hardware queues of a blk-mq disk: the entries of /sys/block/<disk>/mq. */
static int queues(const char *disk) {
    char path[128];
    snprintf(path, sizeof path, "/sys/block/%s/mq", disk);
    DIR *dir = opendir(path);
    if (!dir) return 0;
    int count = 0;
    for (struct dirent *entry; (entry = readdir(dir));)
        if (entry->d_name[0] != '.') count++;
    closedir(dir);
    return count;
}

static int write_all(int fd, const unsigned char *buffer, long length, long at) {
    for (long done = 0; done < length;) {
        ssize_t n = pwrite(fd, buffer + done, length - done, at + done);
        if (n <= 0) return -1;
        done += n;
    }
    return 0;
}

static int read_all(int fd, unsigned char *buffer, long length, long at) {
    for (long done = 0; done < length;) {
        ssize_t n = pread(fd, buffer + done, length - done, at + done);
        if (n <= 0) {
            if (n == 0) errno = EIO;
            return -1;
        }
        done += n;
    }
    return 0;
}

/* MiB `mib` of what a drive's steps write: no 4 KiB block of it is all zeros, and each MiB and
 * each drive differ. */
static void pattern(unsigned char *buffer, int mib, int seed) {
    for (long i = 0; i < MIB; i++)
        buffer[i] = (unsigned char)(((i >> 12) * 7 + i * 131 + mib * 29 + seed * 53) | 1);
}

static int all_zero(const unsigned char *buffer, long length) {
    for (long i = 0; i < length; i++)
        if (buffer[i]) return 0;
    return 1;
}

/* Reports and exercises the drive `disk`, where it is there. */
static void exercise(const char *disk, unsigned char *want, unsigned char *got) {
    char path[64];
    snprintf(path, sizeof path, "/sys/block/%s", disk);
    if (access(path, F_OK) != 0) return;
    say("%s size=%lld logical_block=%lld discard_max=%lld write_zeroes_max=%lld read_only=%lld "
        "nr_queues=%d",
        disk, sysfs_number(disk, "size"), sysfs_number(disk, "queue/logical_block_size"),
        sysfs_number(disk, "queue/discard_max_bytes"),
        sysfs_number(disk, "queue/write_zeroes_max_bytes"), sysfs_number(disk, "ro"),
        queues(disk));
    snprintf(path, sizeof path, "/dev/%s", disk);
    int fd = open(path, O_RDWR | O_DIRECT | O_CLOEXEC);
    if (fd < 0) {
        say("%s open failed: %s", disk, strerror(errno));
        return;
    }
    int seed = disk[2];
    for (int mib = 0; mib < 4; mib++) {
        pattern(want, mib, seed);
        if (write_all(fd, want, MIB, mib * MIB) != 0) {
            say("%s readback failed: write: %s", disk, strerror(errno));
            goto out;
        }
    }
    if (fdatasync(fd) != 0) {
        say("%s readback failed: sync: %s", disk, strerror(errno));
        goto out;
    }
    for (int mib = 0; mib < 4; mib++) {
        pattern(want, mib, seed);
        if (read_all(fd, got, MIB, mib * MIB) != 0) {
            say("%s readback failed: read: %s", disk, strerror(errno));
            goto out;
        }
        if (memcmp(want, got, MIB) != 0) {
            say("%s readback failed: MiB %d reads other bytes", disk, mib);
            goto out;
        }
    }
    say("%s readback ok", disk);

    uint64_t range[2] = {1 * MIB, MIB};
    if (ioctl(fd, BLKZEROOUT, range) != 0) {
        say("%s zeroout failed: %s", disk, strerror(errno));
        goto out;
    }
    if (read_all(fd, got, MIB, 1 * MIB) != 0) {
        say("%s zeroout failed: read: %s", disk, strerror(errno));
        goto out;
    }
    if (!all_zero(got, MIB)) {
        say("%s zeroout failed: the MiB does not read as zeros", disk);
        goto out;
    }
    say("%s zeroout ok", disk);

    range[0] = 2 * MIB;
    range[1] = MIB;
    if (ioctl(fd, BLKDISCARD, range) != 0) {
        say("%s discard failed: %s", disk, strerror(errno));
        goto out;
    }
    if (read_all(fd, got, MIB, 2 * MIB) != 0) {
        say("%s discard failed: read: %s", disk, strerror(errno));
        goto out;
    }
    pattern(want, 2, seed);
    say("%s discard ok reads=%s", disk,
        all_zero(got, MIB) ? "zero" : memcmp(want, got, MIB) == 0 ? "kept" : "other");

    pattern(want, 3, seed);
    if (read_all(fd, got, MIB, 3 * MIB) != 0) {
        say("%s untouched MiB failed: read: %s", disk, strerror(errno));
        goto out;
    }
    if (memcmp(want, got, MIB) != 0) {
        say("%s untouched MiB failed: it reads other bytes", disk);
        goto out;
    }
    say("%s untouched MiB ok", disk);
out:
    close(fd);
}

static void *aligned(long size) {
    void *buffer = NULL;
    return posix_memalign(&buffer, BLOCK, size) == 0 ? buffer : NULL;
}

static void forever(void) {
    for (;;) pause();
}

int main(void) {
    /* The kernel may have mounted devtmpfs already (EBUSY); the root is read-only. */
    mount("devtmpfs", "/dev", "devtmpfs", 0, NULL);
    mount("proc", "/proc", "proc", 0, NULL);
    mount("sysfs", "/sys", "sysfs", 0, NULL);
    if (fcntl(1, F_GETFD) < 0) {
        int console = open("/dev/console", O_RDWR | O_NOCTTY);
        if (console >= 0) {
            dup2(console, 0);
            dup2(console, 1);
            dup2(console, 2);
            if (console > 2) close(console);
        }
    }

    unsigned char *want = aligned(MIB), *got = aligned(MIB), *block = aligned(BLOCK);
    if (!want || !got || !block) {
        say("no memory for the buffers");
        forever();
    }
    exercise("vdb", want, got);
    exercise("vdc", want, got);

    int fd = open("/dev/vdb", O_RDWR | O_DIRECT | O_CLOEXEC);
    if (fd < 0) {
        say("vdb open failed: %s", strerror(errno));
        forever();
    }
    for (unsigned long n = 1;; n++) {
        memset(block, 0, BLOCK);
        snprintf((char *)block, BLOCK, "%08lu", n);
        if (write_all(fd, block, BLOCK, (long)(TICK_BASE + n) * BLOCK) != 0 || fdatasync(fd) != 0)
            say("tick %lu write failed: %s", n, strerror(errno));
        char prev[9] = "????????";
        if (read_all(fd, block, BLOCK, (long)(TICK_BASE + n - 1) * BLOCK) == 0) {
            for (int i = 0; i < 8; i++) {
                unsigned char byte = block[i];
                prev[i] = byte == 0 ? '0' : (byte >= '0' && byte <= '9') ? (char)byte : '?';
            }
        }
        say("tick %lu prev=%s", n, prev);
        struct timespec second = {1, 0};
        while (nanosleep(&second, &second) != 0 && errno == EINTR) {
        }
    }
}
