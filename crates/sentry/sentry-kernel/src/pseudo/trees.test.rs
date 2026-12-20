use super::*;
use crate::io::file::{O_RDONLY, O_RDWR, O_WRONLY};
use crate::io::rw::SEEK_END;
use crate::sys::nr;
use crate::testhost::io::{call, io_world, make_pipe, open_tree, peek, poke};

const BUF: u64 = 0x60_0000;

/// Reads a whole tree file through `open` and `read`.
fn cat(ctx: &mut ThreadContext, tree: Tree, inner: &[u8]) -> String {
    let fd = open_tree(ctx, tree, inner, O_RDONLY).unwrap();
    let n = call(ctx, nr::READ, &[fd as u64, BUF, 65_536]).unwrap();
    String::from_utf8(peek(ctx, BUF, n as usize)).unwrap()
}

fn field<'a>(text: &'a str, name: &str) -> &'a str {
    text.lines()
        .find_map(|l| l.strip_prefix(name).and_then(|r| r.strip_prefix(":\t")))
        .unwrap_or_else(|| panic!("no {name} in {text}"))
}

/// The text of a link, or of a magic link (a namespace's).
fn link(ctx: &ThreadContext, tree: Tree, inner: &[u8]) -> Vec<u8> {
    match PseudoTrees.lookup(ctx, tree, inner).unwrap() {
        ViewNode::Link(t) | ViewNode::Magic(Some(t)) | ViewNode::Object { text: t, .. } => t,
        other => panic!("not a link: {other:?}"),
    }
}

#[test]
fn proc_self_names_the_reader() {
    let (_world, mut ctx) = io_world();
    let pid = ctx.process.id();
    assert_eq!(link(&ctx, Tree::Proc, b"/self"), pid.to_string().as_bytes());
    assert_eq!(
        link(&ctx, Tree::Proc, b"/thread-self"),
        format!("{pid}/task/{}", ctx.thread.id()).as_bytes()
    );
    let status = cat(&mut ctx, Tree::Proc, b"/self/status");
    assert_eq!(field(&status, "Name"), "true");
    assert_eq!(field(&status, "Pid"), pid.to_string());
    assert_eq!(field(&status, "Tgid"), pid.to_string());
    // The sentry's process 1 shows as no parent, as `getppid` answers.
    assert_eq!(field(&status, "PPid"), "0");
    assert_eq!(field(&status, "Uid"), "0\t0\t0\t0");
    assert_eq!(field(&status, "Threads"), "1");
    assert_eq!(field(&status, "FDSize"), "64");
    assert_eq!(field(&status, "Umask"), "0022");
    assert_eq!(field(&status, "Kthread"), "0");
    assert!(field(&status, "State").starts_with('R'));
    assert_eq!(field(&status, "CapEff").len(), 16);
    // The lines come in the kernel's order.
    let names: Vec<&str> = status
        .lines()
        .map(|l| l.split(':').next().unwrap())
        .collect();
    let at = |n: &str| names.iter().position(|x| *x == n).unwrap();
    assert!(at("Name") < at("Umask") && at("Umask") < at("State") && at("State") < at("Tgid"));
    assert!(
        at("VmRSS") < at("Threads") && at("SigQ") < at("SigPnd") && at("CapAmb") < at("NoNewPrivs")
    );
}

#[test]
fn proc_self_stat_has_the_kernels_52_fields() {
    let (world, mut ctx) = io_world();
    world.host.set_cpu(4242, 30_000_000, 20_000_000);
    let stat = cat(&mut ctx, Tree::Proc, b"/self/stat");
    let (head, rest) = stat.split_once(") ").unwrap();
    assert_eq!(head, format!("{} (true", ctx.process.id()));
    let f: Vec<&str> = rest.split_whitespace().collect();
    assert_eq!(f.len() + 2, 52);
    assert_eq!(f[0], "R");
    assert_eq!(f[1], "0", "ppid");
    // exit_signal is field 38; rsslim field 25.
    assert_eq!(f[38 - 3], "17");
    assert_eq!(f[25 - 3], u64::MAX.to_string());
    assert_eq!(f[18 - 3..20 - 3], ["20", "0"]);
    // utime and stime in ticks of 10 ms.
    assert_eq!(f[14 - 3..16 - 3], ["3", "2"]);
}

#[test]
fn proc_self_fd_shows_the_table() {
    let (_world, mut ctx) = io_world();
    let (r, w) = make_pipe(&mut ctx, crate::io::file::O_CLOEXEC);
    let dir = open_tree(&mut ctx, Tree::Proc, b"/self/fd", O_RDONLY).unwrap();
    let file = crate::io::file::lookup(&mut ctx, dir).unwrap();
    let entries = crate::io::file::sentry_of(&file)
        .unwrap()
        .list(&ctx)
        .unwrap()
        .unwrap();
    let names: Vec<Vec<u8>> = entries.into_iter().map(|(n, _)| n).collect();
    for fd in [r, w, dir] {
        assert!(names.contains(&fd.to_string().into_bytes()));
    }
    let target = link(&ctx, Tree::Proc, format!("/self/fd/{r}").as_bytes());
    assert!(target.starts_with(b"pipe:["));
    let devnull = open_tree(&mut ctx, Tree::Dev, b"/null", O_RDWR).unwrap();
    assert_eq!(
        link(&ctx, Tree::Proc, format!("/self/fd/{devnull}").as_bytes()),
        b"/dev/null"
    );
    let info = cat(&mut ctx, Tree::Proc, format!("/self/fdinfo/{w}").as_bytes());
    assert_eq!(field(&info, "flags"), "02000001");
    assert_eq!(field(&info, "pos"), "0");
    assert_eq!(
        PseudoTrees
            .lookup(&ctx, Tree::Proc, b"/self/fd/999")
            .map(|_| ()),
        Err(Errno::ENOENT)
    );
}

#[test]
fn a_file_renders_again_at_offset_0_and_holds_its_process() {
    let (_world, mut ctx) = io_world();
    let fd = open_tree(&mut ctx, Tree::Proc, b"/self/comm", O_RDONLY).unwrap();
    assert_eq!(call(&mut ctx, nr::READ, &[fd as u64, BUF, 100]), Ok(5));
    assert_eq!(peek(&ctx, BUF, 5), b"true\n");
    ctx.process.state.lock().set_comm(b"renamed");
    // Not at offset 0: the old content.
    assert_eq!(call(&mut ctx, nr::READ, &[fd as u64, BUF, 100]), Ok(0));
    assert_eq!(
        call(&mut ctx, nr::PREAD64, &[fd as u64, BUF, 100, 0]),
        Ok(8)
    );
    assert_eq!(peek(&ctx, BUF, 8), b"renamed\n");
    // Once the process is reaped a read from 0 answers `ESRCH`.
    ctx.process.state.lock().reaped = true;
    assert_eq!(
        call(&mut ctx, nr::PREAD64, &[fd as u64, BUF, 100, 0]),
        Err(Errno::ESRCH)
    );
}

#[test]
fn seek_end_answers_by_tree() {
    let (_world, mut ctx) = io_world();
    let status = open_tree(&mut ctx, Tree::Proc, b"/self/status", O_RDONLY).unwrap();
    assert_eq!(
        call(
            &mut ctx,
            nr::LSEEK,
            &[status as u64, 0, u64::from(SEEK_END)]
        ),
        Err(Errno::EINVAL)
    );
    assert_eq!(call(&mut ctx, nr::LSEEK, &[status as u64, 5, 0]), Ok(5));
    assert_eq!(
        call(&mut ctx, nr::LSEEK, &[status as u64, (-10i64) as u64, 1]),
        Err(Errno::EINVAL)
    );
    let osrelease = open_tree(&mut ctx, Tree::Proc, b"/sys/kernel/osrelease", O_RDONLY).unwrap();
    assert_eq!(
        call(
            &mut ctx,
            nr::LSEEK,
            &[osrelease as u64, 0, u64::from(SEEK_END)]
        ),
        Ok(0)
    );
    let thp = open_tree(
        &mut ctx,
        Tree::Sys,
        b"/kernel/mm/transparent_hugepage/enabled",
        O_RDONLY,
    )
    .unwrap();
    assert_eq!(
        call(&mut ctx, nr::LSEEK, &[thp as u64, 0, u64::from(SEEK_END)]),
        Ok(4096)
    );
    let null = open_tree(&mut ctx, Tree::Dev, b"/null", O_RDONLY).unwrap();
    assert_eq!(call(&mut ctx, nr::LSEEK, &[null as u64, 100, 0]), Ok(0));
}

#[test]
fn the_root_files_of_proc() {
    let (_world, mut ctx) = io_world();
    assert_eq!(cat(&mut ctx, Tree::Proc, b"/version"), proc::VERSION);
    assert_eq!(cat(&mut ctx, Tree::Proc, b"/cmdline"), proc::CMDLINE);
    assert_eq!(
        cat(&mut ctx, Tree::Proc, b"/filesystems"),
        "nodev\tproc\nnodev\ttmpfs\n\text4\n\terofs\n\toverlay\n"
    );
    assert!(cat(&mut ctx, Tree::Proc, b"/devices").starts_with("Character devices:\n  1 mem\n"));
    assert_eq!(cat(&mut ctx, Tree::Proc, b"/modules"), "");
    let load = cat(&mut ctx, Tree::Proc, b"/loadavg");
    assert!(load.starts_with("0.25 0.50 0.75 1/1 "), "{load}");
    assert_eq!(
        cat(&mut ctx, Tree::Proc, b"/meminfo"),
        "MemTotal:        1024000 kB\n"
    );
    let dir = open_tree(&mut ctx, Tree::Proc, b"/", O_RDONLY).unwrap();
    let file = crate::io::file::lookup(&mut ctx, dir).unwrap();
    let names: Vec<String> = crate::io::file::sentry_of(&file)
        .unwrap()
        .list(&ctx)
        .unwrap()
        .unwrap()
        .into_iter()
        .map(|(n, _)| String::from_utf8(n).unwrap())
        .collect();
    let pid = ctx.process.id().to_string();
    assert_eq!(names[0], pid);
    assert_eq!(names[1..3], ["self", "thread-self"]);
    assert_eq!(names[names.len() - 4..], ["mounts", "net", "sys", "fs"]);
}

#[test]
fn the_limits_and_io_tables() {
    let (_world, mut ctx) = io_world();
    let limits = cat(&mut ctx, Tree::Proc, b"/self/limits");
    let lines: Vec<&str> = limits.lines().collect();
    assert_eq!(lines.len(), 17);
    assert_eq!(
        lines[0],
        "Limit                     Soft Limit           Hard Limit           Units     "
    );
    assert_eq!(
        lines[1],
        "Max cpu time              unlimited            unlimited            seconds   "
    );
    assert_eq!(
        lines[14],
        "Max nice priority         0                    0                    "
    );
    let io = cat(&mut ctx, Tree::Proc, b"/self/io");
    assert!(io.starts_with("rchar: "));
    assert_eq!(io.lines().count(), 7);
    assert!(io.ends_with("cancelled_write_bytes: 0\n"));
}

#[test]
fn writes_of_proc() {
    let (_world, mut ctx) = io_world();
    let comm = open_tree(&mut ctx, Tree::Proc, b"/self/comm", O_WRONLY).unwrap();
    poke(&ctx, BUF, b"a-very-long-name-indeed\n");
    assert_eq!(call(&mut ctx, nr::WRITE, &[comm as u64, BUF, 24]), Ok(24));
    assert_eq!(ctx.process.state.lock().comm(), b"a-very-long-nam");
    let adj = open_tree(&mut ctx, Tree::Proc, b"/self/oom_score_adj", O_WRONLY).unwrap();
    poke(&ctx, BUF, b" 500\n");
    assert_eq!(call(&mut ctx, nr::WRITE, &[adj as u64, BUF, 5]), Ok(5));
    assert_eq!(ctx.process.state.lock().oom_score_adj, 500);
    poke(&ctx, BUF, b"1001");
    assert_eq!(
        call(&mut ctx, nr::WRITE, &[adj as u64, BUF, 4]),
        Err(Errno::EINVAL)
    );
    // A file with no write mode opens for root's `CAP_DAC_OVERRIDE` alone, and writes `EIO`.
    let status = open_tree(&mut ctx, Tree::Proc, b"/self/status", O_WRONLY).unwrap();
    assert_eq!(
        call(&mut ctx, nr::WRITE, &[status as u64, BUF, 1]),
        Err(Errno::EIO)
    );
    // The host name sysctl, for root.
    let host = open_tree(&mut ctx, Tree::Proc, b"/sys/kernel/hostname", O_RDWR).unwrap();
    poke(&ctx, BUF, b"box\nignored");
    assert_eq!(call(&mut ctx, nr::WRITE, &[host as u64, BUF, 11]), Ok(11));
    assert_eq!(cat(&mut ctx, Tree::Proc, b"/sys/kernel/hostname"), "box\n");
    let nr_open = open_tree(&mut ctx, Tree::Proc, b"/sys/fs/nr_open", O_RDWR).unwrap();
    poke(&ctx, BUF, b"63");
    assert_eq!(
        call(&mut ctx, nr::WRITE, &[nr_open as u64, BUF, 2]),
        Err(Errno::EINVAL)
    );
}

#[test]
fn sys_and_dev_nodes() {
    let (_world, mut ctx) = io_world();
    assert_eq!(
        cat(
            &mut ctx,
            Tree::Sys,
            b"/kernel/mm/transparent_hugepage/enabled"
        ),
        "always [madvise] never\n"
    );
    assert_eq!(
        cat(
            &mut ctx,
            Tree::Sys,
            b"/kernel/mm/transparent_hugepage/hpage_pmd_size"
        ),
        "2097152\n"
    );
    assert_eq!(
        PseudoTrees
            .lookup(&ctx, Tree::Sys, b"/class/net")
            .map(|_| ()),
        Err(Errno::ENOENT)
    );
    assert_eq!(
        PseudoTrees
            .lookup(&ctx, Tree::Sys, b"/hypervisor/uuid")
            .map(|_| ()),
        Err(Errno::ENOENT)
    );
    let ViewNode::Plain(null) = PseudoTrees.lookup(&ctx, Tree::Dev, b"/null").unwrap() else {
        panic!("a device");
    };
    assert_eq!(null.mode, S_IFCHR | 0o666);
    assert_eq!(null.rdev, make_dev(1, 3));
    assert_eq!(link(&ctx, Tree::Dev, b"/stdin"), b"/proc/self/fd/0");
    let ViewNode::Plain(root) = PseudoTrees.lookup(&ctx, Tree::Proc, b"/").unwrap() else {
        panic!("a directory");
    };
    assert_eq!((root.mode, root.ino), (S_IFDIR | 0o555, 1));
    let ViewNode::Plain(version) = PseudoTrees.lookup(&ctx, Tree::Proc, b"/version").unwrap()
    else {
        panic!("a file");
    };
    assert_eq!(version.ino, crate::pseudo::inode(b"/proc/version"));
    assert_eq!(version.dev, make_dev(0, PROC_MINOR));
    // A device opened with `O_DIRECTORY` answers `ENOTDIR` before it opens.
    assert_eq!(
        open_tree(
            &mut ctx,
            Tree::Dev,
            b"/ptmx",
            O_RDWR | crate::io::file::O_DIRECTORY
        )
        .map(|_| ()),
        Err(Errno::ENOTDIR)
    );
    // `/dev/tty` with no controlling terminal.
    assert_eq!(
        open_tree(&mut ctx, Tree::Dev, b"/tty", O_RDWR).map(|_| ()),
        Err(Errno::ENXIO)
    );
}

#[test]
fn a_process_directory_is_named_by_a_plain_decimal() {
    let (_world, ctx) = io_world();
    let pid = ctx.process.id();
    assert!(
        PseudoTrees
            .lookup(&ctx, Tree::Proc, pid.to_string().as_bytes())
            .is_ok()
    );
    assert_eq!(
        PseudoTrees
            .lookup(&ctx, Tree::Proc, format!("0{pid}").as_bytes())
            .map(|_| ()),
        Err(Errno::ENOENT)
    );
    assert_eq!(
        PseudoTrees.lookup(&ctx, Tree::Proc, b"/99999").map(|_| ()),
        Err(Errno::ENOENT)
    );
    assert_eq!(
        link(&ctx, Tree::Proc, format!("/{pid}/ns/net").as_bytes()),
        b"net:[4026531840]"
    );
    assert!(
        PseudoTrees
            .lookup(
                &ctx,
                Tree::Proc,
                format!("/{pid}/task/{pid}/status").as_bytes()
            )
            .is_ok()
    );
}

#[test]
fn maps_cmdline_environ_and_the_vm_lines_come_from_the_address_map() {
    use crate::mm::record::{Mapping, Named};
    let (_world, mut ctx) = io_world();
    {
        let map = ctx.process.mm.map.get();
        let mut m = map.lock();
        assert!(m.insert(Mapping::anon(0x10_0000, 0x10_3000, 3)));
        assert!(m.insert(Mapping::named(0x20_0000, 0x20_1000, 3, Named::Heap)));
        m.args = (0x30_0000, 0x30_0008);
        m.env = (0x30_0008, 0x30_000c);
    }
    poke(&ctx, 0x30_0000, b"sh\0-c\0x\0A=1\0");
    let maps = cat(&mut ctx, Tree::Proc, b"/self/maps");
    let lines: Vec<&str> = maps.lines().collect();
    assert_eq!(lines[0], "00100000-00103000 rw-p 00000000 00:00 0 ");
    assert!(lines[1].starts_with("00200000-00201000 rw-p 00000000 00:00 0 "));
    assert!(lines[1].ends_with(" [heap]"));
    assert_eq!(lines[1].find("[heap]"), Some(73));
    // smaps: each line of maps, then its counts and flags.
    let smaps = cat(&mut ctx, Tree::Proc, b"/self/smaps");
    let s: Vec<&str> = smaps.lines().collect();
    assert_eq!(s[0], lines[0]);
    assert_eq!(s[1], "Size:                 12 kB");
    assert!(s.contains(&"Anonymous:            12 kB"));
    assert!(s.contains(&"VmFlags: rd wr mr mw me ac "));
    let rollup = cat(&mut ctx, Tree::Proc, b"/self/smaps_rollup");
    assert!(rollup.lines().next().unwrap().ends_with("[rollup]"));
    assert!(rollup.contains("Rss:                  16 kB"));
    let fd = open_tree(&mut ctx, Tree::Proc, b"/self/cmdline", O_RDONLY).unwrap();
    let n = call(&mut ctx, nr::READ, &[fd as u64, BUF, 100]).unwrap();
    assert_eq!(peek(&ctx, BUF, n as usize), b"sh\0-c\0x\0");
    let fd = open_tree(&mut ctx, Tree::Proc, b"/self/environ", O_RDONLY).unwrap();
    let n = call(&mut ctx, nr::READ, &[fd as u64, BUF, 100]).unwrap();
    assert_eq!(peek(&ctx, BUF, n as usize), b"A=1\0");
    let status = cat(&mut ctx, Tree::Proc, b"/self/status");
    assert_eq!(field(&status, "VmSize").trim(), "16 kB");
    let statm = cat(&mut ctx, Tree::Proc, b"/self/statm");
    assert!(statm.starts_with("4 "));
}

/// A file backing for a test mapping, its descriptor a number of the context's host.
fn map_file(ctx: &ThreadContext, fd: i32, path: &[u8]) -> Arc<crate::mm::record::MapFile> {
    Arc::new(crate::mm::record::MapFile {
        fd: crate::platform::HostFd::new(fd, Arc::clone(ctx.kernel.host())),
        path: path.into(),
        dev: 8,
        ino: 1,
        sysv: None,
    })
}

fn bytes_of(ctx: &mut ThreadContext, inner: &[u8]) -> Vec<u8> {
    let fd = open_tree(ctx, Tree::Proc, inner, O_RDONLY).unwrap();
    let n = call(ctx, nr::READ, &[fd as u64, BUF, 65_536]).unwrap();
    peek(ctx, BUF, n as usize)
}

#[test]
fn maps_shows_a_files_path_in_its_own_bytes() {
    use crate::mm::record::{Backing, Mapping};
    let (_world, mut ctx) = io_world();
    {
        let map = ctx.process.mm.map.get();
        let mut m = map.lock();
        let odd = map_file(&ctx, 3001, b"/tmp/\xff\xfe/g\xc3");
        let newline = map_file(&ctx, 3002, b"/tmp/a\nb");
        assert!(m.insert(Mapping {
            backing: Backing::File(odd),
            ..Mapping::anon(0x10_0000, 0x10_1000, 1)
        }));
        assert!(m.insert(Mapping {
            backing: Backing::File(newline),
            ..Mapping::anon(0x20_0000, 0x20_1000, 1)
        }));
    }
    let maps = bytes_of(&mut ctx, b"/self/maps");
    let lines: Vec<&[u8]> = maps.split(|&b| b == b'\n').collect();
    assert!(lines[0].ends_with(b" /tmp/\xff\xfe/g\xc3"), "{maps:?}");
    assert!(lines[1].ends_with(b" /tmp/a\\012b"), "{maps:?}");
    assert_eq!(lines.len(), 3);
    let smaps = bytes_of(&mut ctx, b"/self/smaps");
    for line in &lines[..2] {
        assert!(
            smaps.split(|&b| b == b'\n').any(|l| l == *line),
            "{smaps:?}"
        );
    }
}

#[test]
fn maps_shows_a_mapping_split_and_made_whole_as_one() {
    use crate::mm::record::Mapping;
    let (_world, mut ctx) = io_world();
    {
        let map = ctx.process.mm.map.get();
        let mut m = map.lock();
        assert!(m.insert(Mapping::anon(0x10_0000, 0x10_1000, 3)));
        assert!(m.insert(Mapping::anon(0x10_1000, 0x10_3000, 1)));
        assert!(m.insert(Mapping::anon(0x10_3000, 0x10_4000, 3)));
    }
    assert_eq!(cat(&mut ctx, Tree::Proc, b"/self/maps").lines().count(), 3);
    {
        let map = ctx.process.mm.map.get();
        let mut m = map.lock();
        m.update(0x10_1000, 0x10_3000, |x| x.prot = 3);
        assert_eq!(m.count(), 3);
    }
    let maps = cat(&mut ctx, Tree::Proc, b"/self/maps");
    assert_eq!(
        maps.lines().collect::<Vec<_>>(),
        ["00100000-00104000 rw-p 00000000 00:00 0 "]
    );
    let smaps = cat(&mut ctx, Tree::Proc, b"/self/smaps");
    let s: Vec<&str> = smaps.lines().collect();
    assert_eq!(s[0], "00100000-00104000 rw-p 00000000 00:00 0 ");
    assert_eq!(s[1], "Size:                 16 kB");
}

#[test]
fn smaps_counts_dirty_clean_and_anonymous_pages_and_its_rollup_splits_pss() {
    use crate::mm::record::{Backing, Mapping, Named};
    let (_world, mut ctx) = io_world();
    {
        let map = ctx.process.mm.map.get();
        let mut m = map.lock();
        // A private file text (r-x, 8 KiB), a writable anonymous range (12 KiB), the heap
        // (4 KiB, rw) and a shared anonymous range (r--, 4 KiB).
        assert!(m.insert(Mapping {
            backing: Backing::File(map_file(&ctx, 3003, b"/bin/prog")),
            ..Mapping::anon(0x10_0000, 0x10_2000, 5)
        }));
        assert!(m.insert(Mapping::anon(0x20_0000, 0x20_3000, 3)));
        assert!(m.insert(Mapping::named(0x30_0000, 0x30_1000, 3, Named::Heap)));
        assert!(m.insert(Mapping {
            backing: Backing::Shared { object: 7 },
            shared: true,
            ..Mapping::anon(0x40_0000, 0x40_1000, 1)
        }));
    }
    let smaps = cat(&mut ctx, Tree::Proc, b"/self/smaps");
    let blocks: Vec<&str> = smaps.split("VmFlags").collect();
    let has = |b: &str, name: &str, kb: u64| {
        b.lines()
            .any(|l| l == format!("{:<16}{kb:>8} kB", format!("{name}:")))
    };
    // The text: clean, not anonymous.
    assert!(has(blocks[0], "Pss_Dirty", 0), "{}", blocks[0]);
    assert!(has(blocks[0], "Private_Clean", 8));
    assert!(has(blocks[0], "Private_Dirty", 0));
    assert!(has(blocks[0], "Anonymous", 0));
    // The writable range: dirty and anonymous.
    assert!(has(blocks[1], "Pss_Dirty", 12));
    assert!(has(blocks[1], "Private_Clean", 0));
    assert!(has(blocks[1], "Private_Dirty", 12));
    assert!(has(blocks[1], "Anonymous", 12));
    // The heap counts as anonymous.
    assert!(has(blocks[2], "Anonymous", 4));
    // The shared range is not anonymous, and clean.
    assert!(has(blocks[3], "Anonymous", 0));
    assert!(has(blocks[3], "Private_Clean", 4));
    assert!(!smaps.contains("Pss_Anon"));
    let rollup = cat(&mut ctx, Tree::Proc, b"/self/smaps_rollup");
    let r: Vec<&str> = rollup.lines().collect();
    let at = r.iter().position(|l| l.starts_with("Pss_Dirty:")).unwrap();
    assert_eq!(r[at], "Pss_Dirty:            16 kB");
    assert_eq!(r[at + 1], "Pss_Anon:             16 kB");
    assert_eq!(r[at + 2], "Pss_File:              8 kB");
    assert_eq!(r[at + 3], "Pss_Shmem:             4 kB");
    assert!(has(&rollup, "Anonymous", 16));
    assert!(has(&rollup, "Private_Clean", 12));
    // A read-only private anonymous range is clean yet anonymous, and the stack is dirty.
    let (_world, mut ctx) = io_world();
    {
        let map = ctx.process.mm.map.get();
        let mut m = map.lock();
        assert!(m.insert(Mapping::anon(0x10_0000, 0x10_2000, 1)));
        assert!(m.insert(Mapping::named(0x20_0000, 0x20_1000, 3, Named::Stack)));
    }
    let smaps = cat(&mut ctx, Tree::Proc, b"/self/smaps");
    let blocks: Vec<&str> = smaps.split("VmFlags").collect();
    assert!(has(blocks[0], "Pss_Dirty", 0), "{}", blocks[0]);
    assert!(has(blocks[0], "Private_Clean", 8), "{}", blocks[0]);
    assert!(has(blocks[0], "Private_Dirty", 0), "{}", blocks[0]);
    assert!(has(blocks[0], "Anonymous", 8), "{}", blocks[0]);
    assert!(has(blocks[1], "Private_Dirty", 4), "{}", blocks[1]);
    assert!(has(blocks[1], "Anonymous", 4), "{}", blocks[1]);
    assert!(!smaps.contains("Pss_Anon"), "{smaps}");
    let rollup = cat(&mut ctx, Tree::Proc, b"/self/smaps_rollup");
    let r: Vec<&str> = rollup.lines().collect();
    let at = r
        .iter()
        .position(|l| l.starts_with("Pss_Anon:"))
        .unwrap_or_else(|| panic!("no Pss_Anon in {rollup}"));
    assert!(at > 0, "{rollup}");
    assert_eq!(r[at - 1], format!("{:<16}{:>8} kB", "Pss_Dirty:", 4));
    for (name, kb) in [
        ("Rss", 12),
        ("Pss_Anon", 12),
        ("Pss_File", 0),
        ("Pss_Shmem", 0),
        ("Private_Clean", 8),
        ("Private_Dirty", 4),
        ("Anonymous", 12),
    ] {
        assert!(has(&rollup, name, kb), "{name} {kb}: {rollup}");
    }
}

#[test]
fn the_text_lines_of_status_count_whole_pages_and_the_vdso() {
    use crate::mm::record::{Backing, Mapping, Named};
    let (_world, mut ctx) = io_world();
    {
        let map = ctx.process.mm.map.get();
        let mut m = map.lock();
        m.code = (0x40_0100, 0x40_2010);
        assert!(m.insert(Mapping {
            backing: Backing::File(map_file(&ctx, 3004, b"/bin/prog")),
            ..Mapping::anon(0x40_0000, 0x40_3000, 5)
        }));
        assert!(m.insert(Mapping {
            backing: Backing::File(map_file(&ctx, 3005, b"/lib/libc.so")),
            ..Mapping::anon(0x50_0000, 0x50_4000, 5)
        }));
        // Writable and executable: not counted.
        assert!(m.insert(Mapping::anon(0x60_0000, 0x60_1000, 7)));
        assert!(m.insert(Mapping::named(0x70_0000, 0x70_2000, 5, Named::Vdso)));
    }
    let status = cat(&mut ctx, Tree::Proc, b"/self/status");
    assert_eq!(field(&status, "VmExe").trim(), "12 kB");
    assert_eq!(field(&status, "VmLib").trim(), "24 kB");
}

#[test]
fn mounts_and_mountinfo_show_the_view() {
    let (_world, mut ctx) = io_world();
    let view = Arc::clone(&ctx.thread.fs.context.get().state().view);
    view.add(crate::fs::view::Mount {
        id: crate::fs::view::new_mount_id(),
        parent: 0,
        path: Arc::from(&b"/proc"[..]),
        root_path: std::sync::Arc::from(&b"/"[..]),
        source: crate::fs::view::Source::Tree {
            tree: Tree::Proc,
            inner: Arc::from(&b"/"[..]),
        },
        flags: crate::fs::types::MNT_NOSUID | crate::fs::types::MNT_NODEV,
        locked: 0,
        fs_type: Arc::from(&b"proc"[..]),
        src: Arc::from(&b"proc"[..]),
        own: None,
        made: None,
        guest: crate::fs::view::GuestFlags::new(0),
        live: crate::fs::view::MountLive::new(0),
        held: false,
        holds: None,
        devpts: None,
    });
    let mounts = cat(&mut ctx, Tree::Proc, b"/self/mounts");
    assert!(
        mounts
            .lines()
            .any(|l| l == "proc /proc proc rw,nosuid,nodev 0 0")
    );
    let info = cat(&mut ctx, Tree::Proc, b"/self/mountinfo");
    let line = info
        .lines()
        .find(|l| l.contains(" /proc "))
        .unwrap_or_else(|| panic!("no /proc line in {info}"));
    assert!(line.contains(" 0:1048320 / /proc rw,nosuid,nodev - proc proc rw"));
}

#[test]
fn exe_is_a_magic_link_to_the_last_execs_path() {
    let (_world, ctx) = io_world();
    let pid = ctx.process.id();
    let exe = format!("/{pid}/exe");
    assert!(
        PseudoTrees
            .lookup(&ctx, Tree::Proc, exe.as_bytes())
            .is_err()
    );
    ctx.process.state.lock().exec.exe = b"/bin/true".to_vec();
    match PseudoTrees
        .lookup(&ctx, Tree::Proc, exe.as_bytes())
        .unwrap()
    {
        ViewNode::Magic(Some(p)) => assert_eq!(p, b"/bin/true"),
        other => panic!("not a magic link: {other:?}"),
    }
}

#[test]
fn getdents_lists_a_tree_directory_from_its_position() {
    let (_world, mut ctx) = io_world();
    let fd = open_tree(&mut ctx, Tree::Proc, b"/self/ns", O_RDONLY).unwrap();
    let n = call(&mut ctx, nr::GETDENTS64, &[fd as u64, BUF, 4096]).unwrap() as usize;
    let b = peek(&ctx, BUF, n);
    let mut names = Vec::new();
    let mut at = 0;
    while at < b.len() {
        let ino = u64::from_ne_bytes(b[at..at + 8].try_into().unwrap());
        let off = i64::from_ne_bytes(b[at + 8..at + 16].try_into().unwrap());
        let reclen = usize::from(u16::from_ne_bytes([b[at + 16], b[at + 17]]));
        let name = &b[at + 19..at + reclen];
        let end = name.iter().position(|&c| c == 0).unwrap();
        assert_eq!(ino, names.len() as u64 + 1000);
        assert_eq!(off, names.len() as i64 + 1);
        names.push(String::from_utf8(name[..end].to_vec()).unwrap());
        at += reclen;
    }
    assert_eq!(names[..2], [".", ".."]);
    assert!(names.iter().any(|n| n == "net"));
    // The position moved past every entry: the next read is empty.
    assert_eq!(
        call(&mut ctx, nr::GETDENTS64, &[fd as u64, BUF, 4096]),
        Ok(0)
    );
    // A buffer too small for one record.
    call(&mut ctx, nr::LSEEK, &[fd as u64, 0, 0]).unwrap();
    assert_eq!(
        call(&mut ctx, nr::GETDENTS64, &[fd as u64, BUF, 8]),
        Err(Errno::EINVAL)
    );
}

#[test]
fn dev_pts_is_the_first_devpts_instance() {
    let (_world, mut ctx) = io_world();
    let master = open_tree(&mut ctx, Tree::Dev, b"/ptmx", O_RDWR).unwrap();
    // The terminal's number, then its unlock.
    call(
        &mut ctx,
        nr::IOCTL,
        &[master as u64, u64::from(crate::pseudo::pty::TIOCGPTN), BUF],
    )
    .unwrap();
    let n = u32::from_ne_bytes(peek(&ctx, BUF, 4).try_into().unwrap());
    poke(&ctx, BUF, &0i32.to_ne_bytes());
    call(
        &mut ctx,
        nr::IOCTL,
        &[
            master as u64,
            u64::from(crate::pseudo::pty::TIOCSPTLCK),
            BUF,
        ],
    )
    .unwrap();
    // `/dev/pts` lists the terminal and opens it.
    let ViewNode::Plain(pts) = PseudoTrees.lookup(&ctx, Tree::Dev, b"/pts").unwrap() else {
        panic!("a directory");
    };
    assert_eq!(pts.mode, S_IFDIR | 0o755);
    assert_eq!(pts.dev, make_dev(0, DEVPTS_MINOR));
    let slave_path = format!("/pts/{n}");
    let ViewNode::Plain(slave) = PseudoTrees
        .lookup(&ctx, Tree::Dev, slave_path.as_bytes())
        .unwrap()
    else {
        panic!("a device");
    };
    assert_eq!(slave.mode & crate::fs::types::S_IFMT, S_IFCHR);
    assert_eq!(slave.rdev, crate::pseudo::pty::pts_dev(n));
    assert_eq!(slave.ino, u64::from(n) + 3);
    let slave = open_tree(&mut ctx, Tree::Dev, slave_path.as_bytes(), O_RDWR).unwrap();
    assert!(slave >= 0);
    let dir = open_tree(&mut ctx, Tree::Dev, b"/pts", O_RDONLY).unwrap();
    let n_read = call(&mut ctx, nr::GETDENTS64, &[dir as u64, BUF, 4096]).unwrap();
    let listing = peek(&ctx, BUF, n_read as usize);
    let has = |name: &[u8]| {
        listing
            .windows(name.len() + 1)
            .any(|w| &w[..name.len()] == name && w[name.len()] == 0)
    };
    assert!(has(b"ptmx"));
    assert!(has(n.to_string().as_bytes()));
    // A number with no terminal is no node.
    assert_eq!(
        PseudoTrees.lookup(&ctx, Tree::Dev, b"/pts/999").map(|_| ()),
        Err(Errno::ENOENT)
    );
}

#[test]
fn proc_files_open_for_writing_by_their_owner_or_the_override() {
    let (world, mut ctx) = io_world();
    let other = world.made();
    let adj = format!("/{}/oom_score_adj", other.process.id());
    // Root holds CAP_DAC_OVERRIDE: a file with no write mode opens, and its writes answer EIO.
    let v = open_tree(&mut ctx, Tree::Proc, b"/version", O_WRONLY).unwrap();
    poke(&ctx, BUF, b"x");
    assert_eq!(
        call(&mut ctx, nr::WRITE, &[v as u64, BUF, 1]),
        Err(Errno::EIO)
    );
    // No capability overrides a `/proc/sys` mode.
    assert_eq!(
        open_tree(&mut ctx, Tree::Proc, b"/sys/kernel/osrelease", O_WRONLY).map(|_| ()),
        Err(Errno::EACCES)
    );
    assert!(open_tree(&mut ctx, Tree::Proc, adj.as_bytes(), O_WRONLY).is_ok());
    // A user with no capability: its own process's file opens, another owner's does not.
    let creds =
        Arc::new(crate::task::Credentials::for_spawn(1000, 1000, &[], None, false, None).unwrap());
    drop(ctx.thread.creds.commit(Arc::clone(&creds)));
    drop(ctx.process.set_credentials(creds));
    assert!(open_tree(&mut ctx, Tree::Proc, b"/self/oom_score_adj", O_WRONLY).is_ok());
    assert_eq!(
        open_tree(&mut ctx, Tree::Proc, b"/self/status", O_WRONLY).map(|_| ()),
        Err(Errno::EACCES)
    );
    assert_eq!(
        open_tree(&mut ctx, Tree::Proc, adj.as_bytes(), O_WRONLY).map(|_| ()),
        Err(Errno::EACCES)
    );
    assert_eq!(
        open_tree(&mut ctx, Tree::Proc, b"/version", O_WRONLY).map(|_| ()),
        Err(Errno::EACCES)
    );
}

#[test]
fn the_resident_sizes_come_from_the_spaces_counts() {
    let (world, mut ctx) = io_world();
    world.host.set_cpu(4242, 0, 0);
    world.space_of(&ctx).set_resident(300);
    let status = cat(&mut ctx, Tree::Proc, b"/self/status");
    assert_eq!(field(&status, "VmRSS").trim(), "1200 kB");
    assert_eq!(field(&status, "RssAnon").trim(), "1200 kB");
    assert!(field(&status, "VmHWM").trim().starts_with("1200"));
    let statm = cat(&mut ctx, Tree::Proc, b"/self/statm");
    assert_eq!(statm.split(' ').nth(1), Some("300"));
    let stat = cat(&mut ctx, Tree::Proc, b"/self/stat");
    let (_, rest) = stat.split_once(") ").unwrap();
    let f: Vec<&str> = rest.split_whitespace().collect();
    // Field 24, the resident pages; field 3 is the first after the name.
    assert_eq!(f[24 - 3], "300");
    // The peak stays at the highest a read saw.
    world.space_of(&ctx).set_resident(10);
    let status = cat(&mut ctx, Tree::Proc, b"/self/status");
    assert_eq!(field(&status, "VmRSS").trim(), "40 kB");
    assert_eq!(field(&status, "VmHWM").trim(), "1200 kB");
}

#[test]
fn sys_shows_the_guests_cpus_and_the_sentrys_cgroup() {
    let (_world, mut ctx) = io_world();
    let names = |ctx: &ThreadContext, inner: &[u8]| -> Vec<String> {
        let Node::Dir(d) = resolve(ctx, Tree::Sys, inner).unwrap() else {
            panic!("not a directory");
        };
        let mut v: Vec<String> = list(ctx, &d)
            .unwrap()
            .into_iter()
            .map(|(n, _)| String::from_utf8(n).unwrap())
            .collect();
        v.sort();
        v
    };
    // `node` is absent: the guest has none.
    assert_eq!(names(&ctx, b"/devices/system"), ["cpu"]);
    assert_eq!(
        names(&ctx, b"/devices/system/cpu"),
        ["cpu0", "cpu1", "online"]
    );
    assert_eq!(
        cat(&mut ctx, Tree::Sys, b"/devices/system/cpu/online"),
        "0-1\n"
    );
    assert_eq!(
        cat(
            &mut ctx,
            Tree::Sys,
            b"/devices/system/cpu/cpu0/topology/core_id"
        ),
        "0\n"
    );
    assert!(resolve(&ctx, Tree::Sys, b"/devices/system/node").is_err());
    // The cgroup shows its listed files alone, no directory.
    assert_eq!(names(&ctx, b"/fs/cgroup"), ["cpu.max", "memory.max"]);
    assert_eq!(cat(&mut ctx, Tree::Sys, b"/fs/cgroup/memory.max"), "max\n");
    assert!(resolve(&ctx, Tree::Sys, b"/fs/cgroup/child").is_err());
    assert!(resolve(&ctx, Tree::Sys, b"/fs/cgroup/memory.min").is_err());
}

#[test]
fn mountinfo_follows_the_first_sysfs_with_the_guests_cgroup2_line() {
    let c = crate::testhost::fs::Caller::with_binds(|fs, dev| {
        let root = fs.mount(dev, b"", false, false);
        fs.bind(b"/", root, 0);
    });
    let mut ctx = c.ctx;
    let info = cat(&mut ctx, Tree::Proc, b"/self/mountinfo");
    let lines: Vec<&str> = info.lines().collect();
    let at = lines
        .iter()
        .position(|l| l.contains(" - sysfs "))
        .unwrap_or_else(|| panic!("no sysfs line in {info}"));
    let sys_id: u64 = lines[at].split(' ').next().unwrap().parse().unwrap();
    let cg = lines[at + 1];
    assert!(
        cg.starts_with(&format!(
            "{} {sys_id} 0:1048322 / /sys/fs/cgroup ",
            sys_id + 1
        )),
        "{cg}"
    );
    assert!(cg.ends_with(" - cgroup2 cgroup2 rw"), "{cg}");
    assert!(cg.contains("noexec"), "{cg}");
    let mounts = cat(&mut ctx, Tree::Proc, b"/self/mounts");
    assert!(
        mounts.contains("\ncgroup2 /sys/fs/cgroup cgroup2 "),
        "{mounts}"
    );
}

#[test]
fn names_below_thread_self_and_task_of_a_thread_resolve() {
    let (_world, mut ctx) = io_world();
    let status = cat(&mut ctx, Tree::Proc, b"/thread-self/status");
    assert_eq!(field(&status, "Pid"), ctx.thread.id().to_string());
    // `+1` and `01` name no descriptor.
    assert!(resolve(&ctx, Tree::Proc, b"/self/fd/+1").is_err());
    assert!(resolve(&ctx, Tree::Proc, b"/self/fd/01").is_err());
}

#[test]
fn a_nodev_mount_refuses_the_devices_it_holds() {
    for (tree, inner) in [
        (Tree::Dev, &b"/null"[..]),
        (Tree::Dev, b"/ptmx"),
        (Tree::Dev, b"/tty"),
        (Tree::Devpts(0), b"/0"),
        (Tree::Devpts(1), b"/ptmx"),
    ] {
        assert!(nodev_refuses(tree, inner), "{tree:?} {inner:?}");
    }
    for (tree, inner) in [
        (Tree::Dev, &b"/"[..]),
        (Tree::Dev, b""),
        (Tree::Dev, b"/pts"),
        (Tree::Dev, b"/pts/0"),
        (Tree::Dev, b"/shm"),
        (Tree::Dev, b"/shm/a"),
        (Tree::Dev, b"/fd"),
        (Tree::Dev, b"/fd/1"),
        (Tree::Devpts(0), b"/"),
        (Tree::Proc, b"/self/status"),
        (Tree::Sys, b"/kernel"),
    ] {
        assert!(!nodev_refuses(tree, inner), "{tree:?} {inner:?}");
    }
}

#[test]
fn the_places_of_a_process_are_shown_below_the_readers_root() {
    let (_world, ctx) = io_world();
    let pid = ctx.process.id();
    let root = format!("/{pid}/root");
    let cwd = format!("/{pid}/cwd");
    // What a reader reads: the magic link's place, below the reader's root.
    let shown = |ctx: &ThreadContext, inner: &str| {
        below_reader_root(ctx, link(ctx, Tree::Proc, inner.as_bytes()))
    };
    assert_eq!(shown(&ctx, &root), b"/");
    assert_eq!(shown(&ctx, &cwd), b"/");
    ctx.thread.fs.context.get().update(|s| {
        s.root = Some(Arc::from(&b"/a"[..]));
        s.cwd = Arc::from(&b"/a/b"[..]);
    });
    assert_eq!(shown(&ctx, &root), b"/");
    assert_eq!(shown(&ctx, &cwd), b"/b");
    // The links keep the whole place, which a walk goes on from.
    for (inner, place) in [(&root, &b"/a"[..]), (&cwd, &b"/a/b"[..])] {
        match PseudoTrees.lookup(&ctx, Tree::Proc, inner.as_bytes()) {
            Ok(ViewNode::Magic(Some(text))) => assert_eq!(text, place, "{inner}"),
            other => panic!("{inner}: not a magic link: {other:?}"),
        }
    }
    // A name past a place's link is left to the walk.
    for past in ["cwd/x", "root/x", "exe/x", "fd/0/x", "ns/net/x"] {
        let p = format!("/{pid}/{past}");
        assert_eq!(
            resolve(&ctx, Tree::Proc, p.as_bytes()).err(),
            Some(Errno::ELOOP),
            "{past}"
        );
    }
}

#[test]
fn the_cgroup_directory_with_no_cgroup2_is_empty() {
    let (world, ctx) = io_world();
    world
        .host
        .io
        .no_cgroup
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let node = resolve(&ctx, Tree::Sys, b"/fs/cgroup").unwrap();
    let Node::Dir(dir) = node else {
        panic!("not a directory: {node:?}");
    };
    let names = list(&ctx, &dir).unwrap();
    assert!(names.is_empty(), "{names:?}");
    assert!(resolve(&ctx, Tree::Sys, b"/fs/cgroup/memory.max").is_err());
}

#[test]
fn a_process_directory_shows_its_owner() {
    let (_world, ctx) = io_world();
    let pid = ctx.process.id();
    let owner = |inner: String| {
        let node = resolve(&ctx, Tree::Proc, inner.as_bytes()).unwrap();
        let st = stat_of(&ctx, Tree::Proc, inner.as_bytes(), &node).unwrap();
        (st.uid, st.gid)
    };
    let dirs = [
        format!("/{pid}"),
        format!("/{pid}/ns"),
        format!("/{pid}/fd"),
    ];
    for d in &dirs {
        assert_eq!(owner(d.clone()), (0, 0), "{d}");
    }
    let user = Arc::new(
        crate::task::cred::Credentials::for_spawn(1000, 1000, &[], None, false, None).unwrap(),
    );
    drop(ctx.thread.creds.commit(Arc::clone(&user)));
    drop(ctx.process.set_credentials(user));
    for d in &dirs {
        assert_eq!(owner(d.clone()), (1000, 1000), "{d}");
    }
    assert_eq!(owner(format!("/{pid}/status")), (1000, 1000));
    // An undumpable process keeps its directories' owner; its files show root.
    ctx.process.state.lock().dumpable = false;
    for d in &dirs {
        assert_eq!(owner(d.clone()), (1000, 1000), "{d}");
    }
    assert_eq!(owner(format!("/{pid}/status")), (0, 0));
}

#[test]
fn the_namespace_directory_is_its_owners_to_read() {
    let (_world, ctx) = io_world();
    let pid = ctx.process.id();
    let mode = |inner: String| {
        let node = resolve(&ctx, Tree::Proc, inner.as_bytes()).unwrap();
        stat_of(&ctx, Tree::Proc, inner.as_bytes(), &node)
            .unwrap()
            .mode
            & 0o7777
    };
    assert_eq!(mode(format!("/{pid}/ns")), 0o511);
    assert_eq!(mode(format!("/{pid}")), 0o555);
    assert_eq!(mode(format!("/{pid}/net")), 0o555);
    assert!(matches!(
        resolve(&ctx, Tree::Proc, b"/self/ns/net"),
        Ok(Node::Ns(_))
    ));
}
