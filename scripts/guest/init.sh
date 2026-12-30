#!/agentrun/bin/sh
# /agentrun/init on the tools drive: the kernel mounts the drive read-only as its root and runs
# this as PID 1. It mounts the overlay root (the EROFS lower stack under the guest's ext4 disk),
# binds the tools and moves the storage into it, switches into it, gives it its devices and
# cgroup hierarchy, runs the network init and hands PID 1 to the agent.
#
# Every checked failure exits 111, which panics the guest (the command line carries panic=1).
# The only commands are busybox's ash and the applets the drive links.

PATH=/agentrun/bin
export PATH
set -f

# The failure path: messages go to the console, else the kernel log, else nowhere (production
# runs with console=off). A failed redirection on `exec` ends the shell, so `true` probes first.
# Without a console the kernel starts PID 1 with no standard descriptors: they become /dev/null,
# so no descriptor the agent opens later is taken for its standard error.
[ -c /dev/console ] || mount -t devtmpfs devtmpfs /dev
if true >/dev/console 2>/dev/null; then
    exec 3>/dev/console
else
    if true >/dev/kmsg 2>/dev/null; then
        exec 3>/dev/kmsg
    else
        exec 3>/dev/null
    fi
    if [ -c /dev/null ]; then
        exec 0</dev/null 1>/dev/null 2>/dev/null
    fi
fi

fail() {
    echo "agentrun-init: $*" >&3
    exit 111
}

mount -t proc -o nosuid,nodev,noexec proc /proc || fail "cannot mount /proc"
mount -t sysfs -o nosuid,nodev,noexec sysfs /sys || fail "cannot mount /sys"

# The arguments: split on whitespace, the last occurrence of a repeated one taken. No quoting.
root=
lower=
lower_devices=
lower_dax=
direct=
atime=relatime
dev_shm=
aspace=
userns=
# With it a sync of the root writes nothing; a root that is cut while it runs keeps its syncs.
volatile=,volatile
for arg in $(cat /proc/cmdline); do
    case "$arg" in
        agentrun_root=*) root=${arg#*=} ;;
        agentrun_lower=*) lower=${arg#*=} ;;
        agentrun_lower_devices=*) lower_devices=${arg#*=} ;;
        agentrun_lower_dax=*)
            [ "${arg#*=}" = 1 ] || fail "agentrun_lower_dax is not 1"
            lower_dax=1
            ;;
        agentrun_direct=*) direct=${arg#*=} ;;
        agentrun_root_syncs=*)
            [ "${arg#*=}" = 1 ] || fail "agentrun_root_syncs is not 1"
            volatile=
            ;;
        agentrun_disk_atime=*)
            atime=${arg#*=}
            case "$atime" in
                noatime | relatime) ;;
                *) fail "agentrun_disk_atime is neither noatime nor relatime" ;;
            esac
            ;;
        agentrun_dev_shm=*)
            dev_shm=${arg#*=}
            case "$dev_shm" in
                '' | 0* | *[!0-9]*) fail "agentrun_dev_shm is not a number of MiB above zero" ;;
            esac
            ;;
        aspace=on) aspace=1 ;;
        aspace=*) aspace= ;;
        agentrun_sentry_userns=on) userns=1 ;;
        agentrun_sentry_userns=*) userns= ;;
    esac
done

[ -z "$userns" ] || [ -n "$aspace" ] || fail "agentrun_sentry_userns=on without aspace=on"
[ -n "$root" ] || fail "no agentrun_root"
case "$root" in
    /*) root_device=$root ;;
    *:*) root_device=${root#*:} ;;
    *) root_device=$root ;;
esac
[ -b "$root_device" ] || fail "the root $root_device is not a block device"
[ -n "$lower" ] || fail "no agentrun_lower"
[ -b "$lower" ] || fail "the lower $lower is not a block device"
erofs_options=ro
[ -z "$lower_dax" ] || erofs_options=$erofs_options,dax=always
layers=0
if [ -n "$lower_devices" ]; then
    IFS=,
    for layer in $lower_devices; do
        [ -b "$layer" ] || fail "the layer $layer is not a block device"
        erofs_options=$erofs_options,device=$layer
        layers=$((layers + 1))
    done
    unset IFS
fi
[ "$layers" -le 4 ] || fail "more than 4 layers"
if [ -n "$direct" ]; then
    IFS=:
    for path in $direct; do
        case "$path" in
            /*) ;;
            *) fail "the direct path $path does not start with /" ;;
        esac
    done
    unset IFS
fi

# The new root: the overlay, or, in a sentry guest, a read-only tmpfs whose /run holds the
# tenant's tree.
new_root=/mnt/root
tree=$new_root
if [ -n "$aspace" ]; then
    mount -t tmpfs -o mode=0755,nosuid,nodev,noexec,size=64k tmpfs "$new_root" \
        || fail "cannot mount the sentry guest's root"
    mkdir -p "$new_root/proc" "$new_root/sys" "$new_root/dev" "$new_root/run" \
        || fail "cannot make the sentry guest's root"
    mount -t tmpfs -o mode=0755,nosuid,nodev,size=64m tmpfs "$new_root/run" \
        || fail "cannot mount /run"
    tree=$new_root/run/agentrun-tenant
    mkdir -p "$tree" || fail "cannot make the tenant's tree"
    mount -o remount,ro "$new_root" || fail "cannot make the sentry guest's root read-only"
fi

# The lower stack and the disk.
mount -t erofs -o "$erofs_options" "$lower" /mnt/lower || fail "cannot mount the lower $lower"
mount -t ext4 -o "rw,$atime,noinit_itable" "$root_device" /mnt/disk \
    || fail "cannot mount the disk $root_device"
[ -d /mnt/disk/upper ] || fail "the disk has no upper directory"
[ -d /mnt/disk/work ] || fail "the disk has no work directory"
if [ -e /mnt/disk/work/work/incompat/volatile ]; then
    rm -rf /mnt/disk/work/work/incompat/volatile || fail "cannot remove the volatile marker"
fi

# The overlay and the direct subtrees; under the tenant's user namespace the tenant init mounts
# both.
if [ -z "$userns" ]; then
    mount -t overlay -o "$atime,lowerdir=/mnt/lower,upperdir=/mnt/disk/upper,workdir=/mnt/disk/work,index=on,redirect_dir=on,xino=auto,metacopy=on$volatile" \
        overlay "$tree" || fail "cannot mount the overlay root"
    if [ -n "$direct" ]; then
        IFS=:
        for path in $direct; do
            [ -d "/mnt/disk/direct$path" ] || fail "the direct source $path is not a directory"
            prefix=$tree
            IFS=/
            for component in $path; do
                [ -n "$component" ] || continue
                prefix=$prefix/$component
                [ ! -L "$prefix" ] || fail "the direct path $path passes through a symlink"
            done
            IFS=:
            [ -d "$tree$path" ] || fail "the direct mount point $path is not a directory"
            mount --bind "/mnt/disk/direct$path" "$tree$path" || fail "cannot bind the direct path $path"
        done
        unset IFS
    fi
fi

cd "$new_root" || fail "cannot enter the new root"
if [ -z "$aspace" ]; then
    mkdir -p proc sys dev run tmp || fail "the root lacks proc, sys, dev, run or tmp"
    mount -t tmpfs -o mode=0755,nosuid,nodev,size=64m tmpfs run || fail "cannot mount /run"
    busybox chmod 1777 tmp || fail "cannot make /tmp mode 1777"
fi

# The tools and the storage; /dev moves last, since the drive's own /dev is empty once it has.
mkdir -p run/agentrun-tools run/old-root run/agentrun-storage/root run/agentrun-storage/lower \
    || fail "cannot make the tools and storage directories"
mount --bind /agentrun run/agentrun-tools || fail "cannot bind the tools"
mount --move /mnt/disk run/agentrun-storage/root || fail "cannot move the disk"
mount --move /mnt/lower run/agentrun-storage/lower || fail "cannot move the lower"
mount --move /proc proc || fail "cannot move /proc"
mount --move /sys sys || fail "cannot move /sys"
mount --move /dev dev || fail "cannot move /dev"

# The switch.
pivot_root . run/old-root || fail "cannot switch into the new root"
PATH=/run/agentrun-tools/bin
umount -l /run/old-root 2>/dev/null && rmdir /run/old-root 2>/dev/null

# The devices, the agent's directory and the cgroup hierarchy.
mkdir -p /dev/pts /dev/shm || fail "cannot make /dev/pts and /dev/shm"
mount -t devpts -o nosuid,noexec,ptmxmode=0666,mode=0620,gid=5 devpts /dev/pts \
    || fail "cannot mount /dev/pts"
if [ -n "$dev_shm" ]; then
    shm_size=${dev_shm}m
else
    shm_size=25%
fi
mount -t tmpfs -o "mode=1777,nosuid,nodev,size=$shm_size" tmpfs /dev/shm || fail "cannot mount /dev/shm"
ln -sfn /proc/self/fd /dev/fd || fail "cannot link /dev/fd"
ln -sfn fd/0 /dev/stdin || fail "cannot link /dev/stdin"
ln -sfn fd/1 /dev/stdout || fail "cannot link /dev/stdout"
ln -sfn fd/2 /dev/stderr || fail "cannot link /dev/stderr"
mkdir -p /run/agentrun-agent /sys/fs/cgroup || fail "cannot make /run/agentrun-agent"
mount -t cgroup2 -o favordynmods none /sys/fs/cgroup 2>/dev/null

# The resolver file and the machine ID: best effort, since a read-only root keeps what its
# image shipped.
if [ -z "$aspace" ] && mkdir -p /etc 2>/dev/null; then
    if [ -L /etc/resolv.conf ]; then
        rm -f /etc/resolv.conf 2>/dev/null && true >/etc/resolv.conf 2>/dev/null
    fi
    rm -f /etc/machine-id 2>/dev/null
    ln -s /run/agentrun-agent/machine-id /etc/machine-id 2>/dev/null
fi

# The hand-over.
if [ -n "$aspace" ]; then
    /run/agentrun-tools/bin/agentrun-agent --tenant-init || fail "the tenant init failed"
fi
/run/agentrun-tools/bin/agentrun-agent --net-init || fail "the network init failed"
PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
exec /run/agentrun-tools/bin/agentrun-agent 3>&-
