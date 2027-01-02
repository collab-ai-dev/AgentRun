"""Counts in memory and on the disk, past the page cache, and says where they differ.

The count is written with O_DIRECT and read back before the next one: a guest whose memory and
disk are of two moments reads another count than it remembers. The status is one line of
/run/counter: the count, how many looks differed, the first difference, and the longest time
between two looks in milliseconds by the guest's clock.
"""
import mmap
import os
import time

PATH = "/root/counter"
STATUS = "/run/counter"
block = mmap.mmap(-1, 4096)
fd = os.open(PATH, os.O_RDWR | os.O_CREAT | os.O_TRUNC | os.O_DIRECT, 0o600)
count, wrong, first, longest = 0, 0, "-", 0.0


def put(value):
    block[:] = str(value).encode().ljust(4096, b"\n")
    os.pwritev(fd, [block], 0)


put(count)
looked = time.monotonic()
while True:
    os.preadv(fd, [block], 0)
    now = time.monotonic()
    longest, looked = max(longest, now - looked), now
    on_disk = int(block[:32].split(b"\n")[0])
    if on_disk != count:
        wrong += 1
        if first == "-":
            first = f"memory:{count},disk:{on_disk}"
    count += 1
    put(count)
    with open(STATUS + ".new", "w", encoding="ascii") as out:
        out.write(f"{count} {wrong} {first} {longest * 1000:.1f}\n")
    os.replace(STATUS + ".new", STATUS)
    time.sleep(0.002)
