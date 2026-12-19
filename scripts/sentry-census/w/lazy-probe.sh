# census: compare=output
# A lazy unmount of a tmpfs that a shell's working directory (a directory below its root) and two of
# its descriptors (a file and that directory) hold, in a user and mount namespace of the caller's own:
# what /bin/pwd says, what a walk below and above the detached root reaches, what the descriptors
# read, that the tree still takes a new file, what util-linux's bind of and unmount of a descriptor's
# link answer, and what mountinfo and the old mount point hold afterwards. Names joined by spaces.
s=$(cat <<'SH'
d=$(mktemp -d)
mount -t tmpfs none "$d"
mkdir "$d/sub"
echo hi > "$d/file"
cd "$d/sub"
exec 9<"$d/file" 8<"$d/sub"
umount -l "$d"
echo "umount rc=$?"
echo "pwd: $(/bin/pwd 2>&1)"
echo "cat ../file: $(cat ../file)"
echo "ls ..: $(ls .. | tr '\n' ' ')"
echo "ls ../..: $(ls ../.. | tr '\n' ' ')"
echo "read 9: $(cat <&9)"
echo "readlink 8: $(readlink /proc/self/fd/8)"
echo "ls fd 8: $(ls /proc/self/fd/8/ | tr '\n' ' ')"
echo "ls fd 8 ..: $(ls /proc/self/fd/8/.. | tr '\n' ' ')"
touch new
echo "touch rc=$?"
echo "ls .: $(ls . | tr '\n' ' ')"
mount --bind /proc/self/fd/8 /mnt 2>&1 | sed 's/^/bind: /'
echo "bind rc=${PIPESTATUS[0]}"
umount /proc/self/fd/8 2>&1 | sed 's/^/umount fd: /'
echo "umount fd rc=${PIPESTATUS[0]}"
echo "in mountinfo: $(grep -c " $d " /proc/self/mountinfo)"
echo "the path now: $(ls -A "$d" | tr '\n' ' ')"
cd /
exec 8<&- 9<&-
rmdir "$d" 2>/dev/null
echo done
SH
)
unshare -rm --propagation private bash -c "$s"
